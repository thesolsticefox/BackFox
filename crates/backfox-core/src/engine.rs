use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use chrono::Utc;
use smol::channel::{self, Receiver, Sender};
use uuid::Uuid;

use crate::config::{
    AppConfig, PersistedState, StoragePaths, is_rate_limit_message, sleep_cancellable,
};
use crate::credentials::{
    CredentialStore, GITHUB_CREDENTIAL_ACCOUNT, GITLAB_SOURCE_CREDENTIAL_ACCOUNT, OsKeyringStore,
};
use crate::discovery::{
    DiscoveryOptions, discover_repositories, inspect_local_repository, refresh_repo_metadata,
    repository_from_remote_url,
};
use crate::error::{BackFoxError, Result};
use crate::git::{GitMirrorEngine, SourceAuth};
use crate::gitlab::{
    GitHubUserInfo, GitLabClient, GitLabUser, test_github_token, test_gitlab_source_token,
};
use crate::local_backup::run_local_source_backup_from_dir;
use crate::model::{
    BackupRun, BackupRunKind, BackupStatus, EventKind, ProgressEvent, RepoId, Repository,
    RunStatus, ScheduleInterval, TimelineEvent, format_bytes,
};
use crate::scheduler::{due_repositories, next_wake_time};
use crate::security::{ScanContext, ScannerToolInfo, SecurityOrchestrator};

struct EngineData {
    config: AppConfig,
    repositories: Vec<Repository>,
    run_history: Vec<BackupRun>,
}

/// Async orchestrator coordinating discovery, incremental GitLab mirror backups,
/// independent local source backups, optional security scans, scheduling, and live UI events.
pub struct BackupEngine {
    paths: StoragePaths,
    credentials: Arc<dyn CredentialStore>,
    git_engine: GitMirrorEngine,
    security: Arc<SecurityOrchestrator>,
    data: Arc<RwLock<EngineData>>,
    subscribers: Arc<Mutex<Vec<Sender<ProgressEvent>>>>,
    active_cancels: Arc<Mutex<HashMap<Uuid, Arc<AtomicBool>>>>,
    active_repos: Arc<Mutex<HashSet<RepoId>>>,
    queued_jobs: AtomicUsize,
    scheduler_wake: Sender<()>,
    scheduler_wake_rx: Receiver<()>,
}

struct ActiveRepoGuard {
    active_repos: Arc<Mutex<HashSet<RepoId>>>,
    repo_id: RepoId,
}

impl Drop for ActiveRepoGuard {
    fn drop(&mut self) {
        if let Ok(mut set) = self.active_repos.lock() {
            set.remove(&self.repo_id);
        }
    }
}

impl BackupEngine {
    pub fn open_default() -> Result<Arc<Self>> {
        Self::open(StoragePaths::default_os(), Arc::new(OsKeyringStore::new()))
    }

    pub fn open(paths: StoragePaths, credentials: Arc<dyn CredentialStore>) -> Result<Arc<Self>> {
        paths.ensure_dirs()?;
        let config = paths.load_config()?;
        let mut persisted = paths.load_state()?;

        // Reset any stale `Syncing` status left from an unclean exit.
        for repo in &mut persisted.repositories {
            if repo.status == BackupStatus::Syncing {
                repo.status =
                    if repo.last_backup_at.is_some() || repo.last_local_backup_at.is_some() {
                        BackupStatus::Protected
                    } else {
                        BackupStatus::Pending
                    };
            }
        }
        for run in &mut persisted.run_history {
            if run.status == RunStatus::Running {
                run.status = RunStatus::Cancelled;
                run.finished_at = Some(Utc::now());
                if run.summary.is_empty() {
                    run.summary = "Interrupted by restart".to_string();
                }
            }
        }

        let git_engine = GitMirrorEngine::new(paths.mirror_cache_dir.clone());
        let (scheduler_wake, scheduler_wake_rx) = channel::bounded(4);

        Ok(Arc::new(Self {
            paths,
            credentials,
            git_engine,
            security: Arc::new(SecurityOrchestrator::new()),
            data: Arc::new(RwLock::new(EngineData {
                config,
                repositories: persisted.repositories,
                run_history: persisted.run_history,
            })),
            subscribers: Arc::new(Mutex::new(Vec::new())),
            active_cancels: Arc::new(Mutex::new(HashMap::new())),
            active_repos: Arc::new(Mutex::new(HashSet::new())),
            queued_jobs: AtomicUsize::new(0),
            scheduler_wake,
            scheduler_wake_rx,
        }))
    }

    pub fn queued_jobs_count(&self) -> usize {
        self.queued_jobs.load(Ordering::Relaxed)
    }

    fn dec_queued(&self) {
        let _ = self
            .queued_jobs
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(1));
        self.emit(ProgressEvent::StateUpdated);
    }

    pub fn subscribe(&self) -> Receiver<ProgressEvent> {
        let (tx, rx) = channel::bounded(256);
        if let Ok(mut subs) = self.subscribers.lock() {
            subs.push(tx);
        }
        rx
    }

    fn emit(&self, event: ProgressEvent) {
        if let Ok(mut subs) = self.subscribers.lock() {
            subs.retain(|tx| !tx.is_closed());
            for tx in subs.iter() {
                let _ = tx.try_send(event.clone());
            }
        }
    }

    pub fn config(&self) -> AppConfig {
        self.data
            .read()
            .map(|d| d.config.clone())
            .unwrap_or_default()
    }

    pub fn repositories(&self) -> Vec<Repository> {
        self.data
            .read()
            .map(|d| d.repositories.clone())
            .unwrap_or_default()
    }

    pub fn run_history(&self) -> Vec<BackupRun> {
        self.data
            .read()
            .map(|d| d.run_history.clone())
            .unwrap_or_default()
    }

    pub fn credential_backend_name(&self) -> &'static str {
        self.credentials.backend_name()
    }

    pub fn has_gitlab_token(&self) -> bool {
        let account = self.config().gitlab.credential_account;
        self.credentials.has_secret(&account)
    }

    pub fn save_gitlab_token(&self, token: &str) -> Result<()> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(BackFoxError::InvalidInput(
                "Token cannot be empty".to_string(),
            ));
        }
        let account = self.config().gitlab.credential_account;
        self.credentials.set_secret(&account, trimmed)
    }

    pub fn clear_gitlab_token(&self) -> Result<()> {
        let account = self.config().gitlab.credential_account;
        self.credentials.delete_secret(&account)
    }

    pub fn has_github_token(&self) -> bool {
        self.credentials.has_secret(GITHUB_CREDENTIAL_ACCOUNT)
    }

    pub fn save_github_token(&self, token: &str) -> Result<()> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(BackFoxError::InvalidInput(
                "GitHub token cannot be empty".to_string(),
            ));
        }
        self.credentials
            .set_secret(GITHUB_CREDENTIAL_ACCOUNT, trimmed)
    }

    pub fn clear_github_token(&self) -> Result<()> {
        self.credentials.delete_secret(GITHUB_CREDENTIAL_ACCOUNT)
    }

    pub async fn test_github_connection(self: &Arc<Self>) -> Result<GitHubUserInfo> {
        let engine = Arc::clone(self);
        smol::unblock(move || {
            let token = engine
                .credentials
                .get_secret(GITHUB_CREDENTIAL_ACCOUNT)?
                .ok_or_else(|| {
                    BackFoxError::Credential(
                        "No GitHub token stored. Paste a token and click Save first.".to_string(),
                    )
                })?;
            test_github_token(&token)
        })
        .await
    }

    pub fn has_source_gitlab_token(&self) -> bool {
        self.credentials
            .has_secret(GITLAB_SOURCE_CREDENTIAL_ACCOUNT)
    }

    pub fn save_source_gitlab_token(&self, token: &str) -> Result<()> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(BackFoxError::InvalidInput(
                "GitLab.com token cannot be empty".to_string(),
            ));
        }
        self.credentials
            .set_secret(GITLAB_SOURCE_CREDENTIAL_ACCOUNT, trimmed)
    }

    pub fn clear_source_gitlab_token(&self) -> Result<()> {
        self.credentials
            .delete_secret(GITLAB_SOURCE_CREDENTIAL_ACCOUNT)
    }

    pub async fn test_source_gitlab_connection(self: &Arc<Self>) -> Result<GitLabUser> {
        let engine = Arc::clone(self);
        smol::unblock(move || {
            let token = engine
                .credentials
                .get_secret(GITLAB_SOURCE_CREDENTIAL_ACCOUNT)?
                .ok_or_else(|| {
                    BackFoxError::Credential(
                        "No GitLab.com source token stored. Paste a token and click Save first."
                            .to_string(),
                    )
                })?;
            test_gitlab_source_token(&token)
        })
        .await
    }

    fn source_auth(&self) -> SourceAuth {
        SourceAuth {
            github_token: self
                .credentials
                .get_secret(GITHUB_CREDENTIAL_ACCOUNT)
                .ok()
                .flatten(),
            gitlab_source_token: self
                .credentials
                .get_secret(GITLAB_SOURCE_CREDENTIAL_ACCOUNT)
                .ok()
                .flatten(),
        }
    }

    pub fn detect_security_tools(&self) -> Vec<ScannerToolInfo> {
        self.security.detect_tools()
    }

    pub fn update_config(&self, new_config: AppConfig) -> Result<()> {
        self.paths.save_config(&new_config)?;
        if let Ok(mut d) = self.data.write() {
            d.config = new_config;
        }
        let _ = self.scheduler_wake.try_send(());
        Ok(())
    }

    fn persist_state(&self) {
        let snapshot = if let Ok(d) = self.data.read() {
            PersistedState {
                repositories: d.repositories.clone(),
                run_history: d.run_history.iter().take(120).cloned().collect(),
            }
        } else {
            return;
        };
        if let Err(err) = self.paths.save_state(&snapshot) {
            tracing::warn!("Failed to persist BackFox state: {err}");
        }
    }

    pub fn add_local_repository(&self, path: PathBuf) -> Result<Repository> {
        let repo = inspect_local_repository(&path)?;
        let mut d = self
            .data
            .write()
            .map_err(|_| BackFoxError::Config("State lock poisoned".to_string()))?;

        if let Some(existing) = d
            .repositories
            .iter()
            .find(|r| r.local_path == repo.local_path)
        {
            return Ok(existing.clone());
        }
        d.repositories.push(repo.clone());
        d.repositories.sort_by_key(|a| a.name.to_lowercase());
        drop(d);

        self.persist_state();
        self.emit(ProgressEvent::RepoUpdated(Box::new(repo.clone())));
        let _ = self.scheduler_wake.try_send(());
        Ok(repo)
    }

    pub fn add_remote_repository(
        &self,
        remote_url: &str,
        name: Option<String>,
    ) -> Result<Repository> {
        let repo = repository_from_remote_url(remote_url, name)?;
        let mut d = self
            .data
            .write()
            .map_err(|_| BackFoxError::Config("State lock poisoned".to_string()))?;

        if let Some(existing) = d
            .repositories
            .iter()
            .find(|r| r.source_remote_url.as_deref() == repo.source_remote_url.as_deref())
        {
            return Ok(existing.clone());
        }
        d.repositories.push(repo.clone());
        d.repositories.sort_by_key(|a| a.name.to_lowercase());
        drop(d);

        self.persist_state();
        self.emit(ProgressEvent::RepoUpdated(Box::new(repo.clone())));
        let _ = self.scheduler_wake.try_send(());
        Ok(repo)
    }

    pub fn remove_repository(&self, repo_id: RepoId) -> Result<()> {
        if self
            .active_repos
            .lock()
            .is_ok_and(|set| set.contains(&repo_id))
        {
            return Err(BackFoxError::InvalidInput(
                "Cancel the running job before removing this repository".to_string(),
            ));
        }
        let removed_mirror = self.paths.mirror_cache_dir.join(format!("{repo_id}.git"));
        if let Ok(mut d) = self.data.write() {
            d.repositories.retain(|r| r.id != repo_id);
        }
        if removed_mirror.exists() {
            let _ = std::fs::remove_dir_all(&removed_mirror);
        }
        self.persist_state();
        self.emit(ProgressEvent::StateUpdated);
        let _ = self.scheduler_wake.try_send(());
        Ok(())
    }

    pub fn set_repository_enabled(&self, repo_id: RepoId, enabled: bool) {
        self.mutate_repo(repo_id, |r| r.enabled = enabled);
        let _ = self.scheduler_wake.try_send(());
    }

    pub fn set_repository_local_backup(&self, repo_id: RepoId, enabled: bool) {
        self.mutate_repo(repo_id, |r| r.local_backup_enabled = enabled);
    }

    pub fn set_repository_schedule(&self, repo_id: RepoId, schedule: Option<ScheduleInterval>) {
        self.mutate_repo(repo_id, |r| r.schedule_override = schedule);
        let _ = self.scheduler_wake.try_send(());
    }

    pub fn set_repository_gitlab_path(&self, repo_id: RepoId, path: Option<String>) {
        self.mutate_repo(repo_id, |r| {
            r.gitlab_project_path = path.filter(|s| !s.trim().is_empty())
        });
    }

    /// Discover Git repositories across configured `scan_roots` asynchronously.
    pub async fn discover_repositories(self: &Arc<Self>) -> Result<(usize, usize)> {
        let engine = Arc::clone(self);
        let roots = engine.config().scan_roots;
        engine.emit(ProgressEvent::DiscoveryStarted);

        let discovered = smol::unblock(move || {
            discover_repositories(&roots, &DiscoveryOptions::default(), None, |prog| {
                engine.emit(ProgressEvent::DiscoveryProgress {
                    scanned_dirs: prog.scanned_dirs,
                    found_repos: prog.found_repos,
                });
            })
        })
        .await?;

        let found = discovered.len();
        let mut added = 0usize;
        {
            let mut d = self
                .data
                .write()
                .map_err(|_| BackFoxError::Config("State lock poisoned".to_string()))?;
            for mut repo in discovered {
                if let Some(existing) = d.repositories.iter_mut().find(|r| {
                    !r.local_path.as_os_str().is_empty() && r.local_path == repo.local_path
                }) {
                    existing.default_branch = repo.default_branch;
                    existing.head_commit = repo.head_commit;
                    existing.branch_count = repo.branch_count;
                    existing.tag_count = repo.tag_count;
                    existing.is_dirty = repo.is_dirty;
                    existing.repo_size_bytes = repo.repo_size_bytes;
                    if existing.source_remote_url.is_none() {
                        existing.source_remote_url = repo.source_remote_url;
                        existing.provider = repo.provider;
                    }
                } else {
                    repo.push_event(TimelineEvent::new(
                        EventKind::Info,
                        "Discovered local Git repository",
                        Some(repo.local_path.display().to_string()),
                    ));
                    d.repositories.push(repo);
                    added += 1;
                }
            }
            d.repositories.sort_by_key(|a| a.name.to_lowercase());
        }

        self.persist_state();
        self.emit(ProgressEvent::DiscoveryFinished { found, added });
        let _ = self.scheduler_wake.try_send(());
        Ok((found, added))
    }

    pub async fn test_gitlab_connection(self: &Arc<Self>) -> Result<GitLabUser> {
        let cfg = self.config().gitlab;
        let base_url = cfg.normalized_base_url().ok_or_else(|| {
            BackFoxError::InvalidInput("Enter your self-hosted GitLab URL first.".to_string())
        })?;
        let token = self
            .credentials
            .get_secret(&cfg.credential_account)?
            .ok_or_else(|| {
                BackFoxError::Credential(
                    "No GitLab token saved in OS credential storage.".to_string(),
                )
            })?;

        smol::unblock(move || {
            let client = GitLabClient::new(base_url, token)?;
            client.test_connection()
        })
        .await
    }

    pub fn cancel_run(&self, run_id: Uuid) {
        if let Ok(map) = self.active_cancels.lock()
            && let Some(flag) = map.get(&run_id)
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Clear all completed (non-running) entries from the global activity log.
    pub fn clear_activity_history(&self) -> usize {
        let removed = if let Ok(mut d) = self.data.write() {
            let before = d.run_history.len();
            d.run_history.retain(|r| r.status == RunStatus::Running);
            before.saturating_sub(d.run_history.len())
        } else {
            0
        };
        if removed > 0 {
            self.persist_state();
            self.emit(ProgressEvent::StateUpdated);
        }
        removed
    }

    /// Clear recorded timeline events for a single repository.
    pub fn clear_repository_timeline(&self, repo_id: Uuid) -> bool {
        let cleared = if let Ok(mut d) = self.data.write()
            && let Some(repo) = d.repositories.iter_mut().find(|r| r.id == repo_id)
            && !repo.recent_events.is_empty()
        {
            repo.recent_events.clear();
            true
        } else {
            false
        };
        if cleared {
            self.persist_state();
            self.emit(ProgressEvent::StateUpdated);
        }
        cleared
    }

    /// Clear recorded timeline events across all tracked repositories.
    pub fn clear_all_timelines(&self) -> usize {
        let cleared = if let Ok(mut d) = self.data.write() {
            let mut count = 0usize;
            for repo in &mut d.repositories {
                if !repo.recent_events.is_empty() {
                    repo.recent_events.clear();
                    count += 1;
                }
            }
            count
        } else {
            0
        };
        if cleared > 0 {
            self.persist_state();
            self.emit(ProgressEvent::StateUpdated);
        }
        cleared
    }

    /// Run a backup/verify/security operation for one repository asynchronously.
    pub async fn run_job(
        self: &Arc<Self>,
        repo_id: RepoId,
        kind: BackupRunKind,
    ) -> Result<BackupRun> {
        let repo = self
            .get_repo(repo_id)
            .ok_or_else(|| BackFoxError::InvalidInput(format!("Repository {repo_id} not found")))?;

        // Prevent concurrent jobs from racing on the same repository's bare mirror cache.
        {
            let mut active = self
                .active_repos
                .lock()
                .map_err(|_| BackFoxError::Config("Job lock poisoned".to_string()))?;
            if !active.insert(repo_id) {
                return Err(BackFoxError::InvalidInput(format!(
                    "A job is already running for '{}'",
                    repo.name
                )));
            }
        }
        let _repo_guard = ActiveRepoGuard {
            active_repos: Arc::clone(&self.active_repos),
            repo_id,
        };

        let mut run = BackupRun::start(&repo, kind);
        let run_id = run.id;
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut cancels) = self.active_cancels.lock() {
            cancels.insert(run_id, Arc::clone(&cancel));
        }

        self.mutate_repo(repo_id, |r| {
            r.status = BackupStatus::Syncing;
            r.last_error = None;
        });
        self.record_run(run.clone());
        self.emit(ProgressEvent::RunStarted(run.clone()));

        let engine = Arc::clone(self);
        let mut repo_work = repo;
        let result = smol::unblock(move || {
            engine.execute_job_blocking(&mut repo_work, &mut run, &cancel)?;
            Ok::<(Repository, BackupRun), BackFoxError>((repo_work, run))
        })
        .await;

        if let Ok(mut cancels) = self.active_cancels.lock() {
            cancels.remove(&run_id);
        }

        match result {
            Ok((updated_repo, finished_run)) => {
                self.replace_repo(updated_repo.clone());
                self.update_run(finished_run.clone());
                self.persist_state();
                self.emit(ProgressEvent::RepoUpdated(Box::new(updated_repo)));
                self.emit(ProgressEvent::RunFinished(finished_run.clone()));
                let _ = self.scheduler_wake.try_send(());
                Ok(finished_run)
            }
            Err(err) => {
                let is_cancel = matches!(err, BackFoxError::Cancelled);
                let err_msg = match err.user_hint() {
                    Some(hint) => format!("{err} — {hint}"),
                    None => err.to_string(),
                };
                self.mutate_repo(repo_id, |r| {
                    r.status = if is_cancel {
                        if r.last_backup_at.is_some() || r.last_local_backup_at.is_some() {
                            BackupStatus::Protected
                        } else {
                            BackupStatus::Pending
                        }
                    } else if kind == BackupRunKind::SecurityScan
                        && (r.last_backup_at.is_some() || r.last_local_backup_at.is_some())
                    {
                        BackupStatus::Warning
                    } else {
                        BackupStatus::Failed
                    };
                    if !is_cancel {
                        r.last_error = Some(err_msg.clone());
                        r.push_event(TimelineEvent::new(
                            EventKind::Error,
                            format!("{} failed", kind.label()),
                            Some(err_msg.clone()),
                        ));
                    }
                });

                let mut failed_run = self.get_run(run_id).unwrap_or_else(|| {
                    BackupRun::start(
                        &self.get_repo(repo_id).unwrap_or_else(|| {
                            Repository::new("unknown".into(), PathBuf::new(), None)
                        }),
                        kind,
                    )
                });
                failed_run.finished_at = Some(Utc::now());
                failed_run.status = if is_cancel {
                    RunStatus::Cancelled
                } else {
                    RunStatus::Failed
                };
                failed_run.stage = if is_cancel {
                    "Cancelled".to_string()
                } else {
                    "Failed".to_string()
                };
                failed_run.error = if is_cancel { None } else { Some(err_msg) };
                self.update_run(failed_run.clone());
                self.persist_state();
                self.emit(ProgressEvent::RunFinished(failed_run.clone()));
                Err(err)
            }
        }
    }

    /// Back up all enabled repositories with bounded concurrency and optional inter-repo pacing.
    pub async fn backup_all_enabled(self: &Arc<Self>, kind: BackupRunKind) {
        let mut repos: Vec<RepoId> = self
            .repositories()
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| r.id)
            .collect();
        repos.reverse(); // pop() processes in original display order
        let cfg = self.config();
        let inter_delay = Duration::from_secs(cfg.rate_limit.inter_repo_delay_secs);
        // When inter-repo delay is active, pace dispatch sequentially across workers so
        // requests are spaced cleanly instead of firing in a simultaneous burst.
        let concurrency = if inter_delay.is_zero() {
            cfg.schedule.max_concurrent_jobs.clamp(1, 8)
        } else {
            1
        };
        let batch_len = repos.len();
        if batch_len == 0 {
            return;
        }
        self.queued_jobs.fetch_add(batch_len, Ordering::Relaxed);
        self.emit(ProgressEvent::StateUpdated);

        let queue = Arc::new(Mutex::new(repos));

        let mut tasks = Vec::with_capacity(concurrency);
        for _ in 0..concurrency {
            let engine = Arc::clone(self);
            let queue = Arc::clone(&queue);
            tasks.push(smol::spawn(async move {
                let mut first = true;
                loop {
                    let next = queue.lock().ok().and_then(|mut q| q.pop());
                    let Some(repo_id) = next else {
                        break;
                    };
                    if !first && !inter_delay.is_zero() {
                        smol::Timer::after(inter_delay).await;
                    }
                    first = false;
                    engine.dec_queued();
                    let _ = engine.run_job(repo_id, kind).await;
                }
            }));
        }

        for task in tasks {
            task.await;
        }
    }

    /// Start the low-CPU deadline-driven background scheduler task.
    pub fn spawn_scheduler(self: &Arc<Self>) -> smol::Task<()> {
        let engine = Arc::clone(self);
        smol::spawn(async move {
            loop {
                let now = Utc::now();
                let full_cfg = engine.config();
                let cfg = full_cfg.schedule;
                let inter_delay = Duration::from_secs(full_cfg.rate_limit.inter_repo_delay_secs);
                let repos = engine.repositories();
                let due = due_repositories(&repos, &cfg, now);

                if !due.is_empty() {
                    let kind = BackupRunKind::FullBackup;
                    engine.queued_jobs.fetch_add(due.len(), Ordering::Relaxed);
                    engine.emit(ProgressEvent::StateUpdated);
                    for (idx, repo_id) in due.into_iter().enumerate() {
                        if idx > 0 && !inter_delay.is_zero() {
                            smol::Timer::after(inter_delay).await;
                        }
                        engine.dec_queued();
                        let _ = engine.run_job(repo_id, kind).await;
                    }
                    continue;
                }

                let next_due = next_wake_time(&repos, &cfg, Utc::now());
                engine.emit(ProgressEvent::SchedulerUpdated { next_due });

                let sleep_dur = match next_due {
                    Some(ts) => {
                        let secs = (ts - Utc::now()).num_seconds().clamp(5, 3600) as u64;
                        Duration::from_secs(secs)
                    }
                    None => Duration::from_secs(3600),
                };

                futures::select_biased! {
                    _ = futures::FutureExt::fuse(engine.scheduler_wake_rx.recv()) => {}
                    _ = futures::FutureExt::fuse(smol::Timer::after(sleep_dur)) => {}
                }
            }
        })
    }

    fn execute_job_blocking(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        cancel: &Arc<AtomicBool>,
    ) -> Result<()> {
        let config = self.config();
        refresh_repo_metadata(repo);

        let mut summary_parts: Vec<String> = Vec::new();
        let mut had_warning = false;

        match run.kind {
            BackupRunKind::GitLabMirror => {
                let outcome = self.run_gitlab_mirror_stage(repo, run, &config, cancel, 0.0, 1.0)?;
                summary_parts.push(outcome);
            }
            BackupRunKind::LocalSource => {
                let outcome = self.run_local_stage(repo, run, &config, cancel, 0.0, 1.0)?;
                summary_parts.push(outcome);
            }
            BackupRunKind::VerifyOnly => {
                let outcome = self.run_verify_stage(repo, run, &config)?;
                summary_parts.push(outcome);
            }
            BackupRunKind::SecurityScan => {
                let (outcome, warn) =
                    self.run_security_stage(repo, run, &config, cancel, 0.0, 1.0)?;
                summary_parts.push(outcome);
                had_warning |= warn;
            }
            BackupRunKind::FullBackup => {
                let gitlab_configured =
                    config.gitlab.normalized_base_url().is_some() && self.has_gitlab_token();
                let do_local = config.local_backup.enabled && repo.local_backup_enabled;
                let do_sec = config.security.enabled
                    && config.security.scan_after_backup
                    && repo.security_scan_enabled;

                if !gitlab_configured && !do_local {
                    return Err(BackFoxError::Config(
                        "Neither self-hosted GitLab nor local source backup is configured. Configure GitLab in Settings or enable Local Backups.".to_string(),
                    ));
                }

                if gitlab_configured {
                    let end = if do_local || do_sec { 0.60 } else { 1.0 };
                    let s = self.run_gitlab_mirror_stage(repo, run, &config, cancel, 0.0, end)?;
                    summary_parts.push(s);
                }
                if do_local {
                    let start = if gitlab_configured { 0.60 } else { 0.0 };
                    let end = if do_sec { 0.85 } else { 1.0 };
                    let s = self.run_local_stage(repo, run, &config, cancel, start, end)?;
                    summary_parts.push(s);
                }
                if do_sec {
                    let (s, warn) =
                        self.run_security_stage(repo, run, &config, cancel, 0.85, 1.0)?;
                    summary_parts.push(s);
                    had_warning |= warn;
                }
            }
        }

        repo.status = if run.kind == BackupRunKind::SecurityScan {
            // Standalone security scans report their own verdict on the repo; don't demote a
            // verified backup from Protected (or falsely mark an unbacked repo as Protected).
            if repo.last_backup_at.is_some() || repo.last_local_backup_at.is_some() {
                BackupStatus::Protected
            } else {
                BackupStatus::Pending
            }
        } else if had_warning {
            BackupStatus::Warning
        } else {
            BackupStatus::Protected
        };
        repo.last_error = None;

        run.finished_at = Some(Utc::now());
        run.progress = 1.0;
        run.status = if had_warning {
            RunStatus::Warning
        } else {
            RunStatus::Succeeded
        };
        run.stage = "Completed".to_string();
        run.summary = summary_parts.join(" · ");
        Ok(())
    }

    fn run_gitlab_mirror_stage(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        config: &AppConfig,
        cancel: &Arc<AtomicBool>,
        prog_start: f32,
        prog_end: f32,
    ) -> Result<String> {
        let base_url = config.gitlab.normalized_base_url().ok_or_else(|| {
            BackFoxError::Config(
                "Self-hosted GitLab URL is not configured in Settings.".to_string(),
            )
        })?;
        let token = self
            .credentials
            .get_secret(&config.gitlab.credential_account)?
            .ok_or_else(|| {
                BackFoxError::Credential(
                    "GitLab Personal Access Token not found in OS keyring.".to_string(),
                )
            })?;

        self.emit_run_progress(run, "Ensuring GitLab target project…", prog_start + 0.05);
        let client = GitLabClient::new(&base_url, &token)?;
        let project = {
            let max_attempts = if config.rate_limit.retries_enabled() {
                config.rate_limit.max_retries + 1
            } else {
                1
            };
            let retry_delay = config.rate_limit.effective_retry_secs();
            let mut attempt = 1;
            loop {
                match client.ensure_project(
                    repo,
                    &config.gitlab.namespace,
                    &config.gitlab.visibility,
                    config.gitlab.auto_create_projects,
                ) {
                    Ok(p) => break p,
                    Err(err)
                        if attempt < max_attempts && is_rate_limit_message(&err.to_string()) =>
                    {
                        sleep_cancellable(retry_delay, Some(cancel), |rem| {
                            self.emit_run_progress(
                                run,
                                &format!(
                                    "GitLab rate-limited — retrying in {rem}s (attempt {}/{max_attempts})…",
                                    attempt + 1
                                ),
                                prog_start + 0.05,
                            );
                        })?;
                        attempt += 1;
                    }
                    Err(err) => return Err(err),
                }
            }
        };

        let source_auth = self.source_auth();
        let outcome = self.git_engine.backup_to_remote(
            repo,
            &project.http_url_to_repo,
            Some(&token),
            &source_auth,
            &config.rate_limit,
            config.gitlab.verify_after_push,
            Some(cancel),
            |stage, frac| {
                let p = prog_start + (prog_end - prog_start) * frac;
                self.emit_run_progress(run, stage, p);
            },
        )?;

        let now = Utc::now();
        repo.gitlab_project_id = Some(project.id);
        repo.gitlab_project_path = Some(project.path_with_namespace.clone());
        repo.last_gitlab_backup_at = Some(now);

        let (mirror_branch, mirror_head) = self.git_engine.mirror_head_info(&outcome.mirror_path);
        if repo.default_branch.is_none() {
            repo.default_branch = mirror_branch;
        }
        if mirror_head.is_some() {
            repo.head_commit = mirror_head;
        }
        repo.last_backup_at = Some(now);
        repo.branch_count = outcome.branches_mirrored;
        repo.tag_count = outcome.tags_mirrored;
        repo.repo_size_bytes = outcome.mirror_size_bytes.max(repo.repo_size_bytes);
        run.bytes_processed = run
            .bytes_processed
            .saturating_add(outcome.mirror_size_bytes);

        if outcome.up_to_date {
            if let Some(verif) = outcome.verification {
                repo.last_verified_at = Some(verif.verified_at);
                repo.push_event(TimelineEvent::new(
                    EventKind::Success,
                    format!(
                        "Mirror up to date ({}/{} refs) — skipped push",
                        verif.matched_refs, verif.local_refs
                    ),
                    Some(project.path_with_namespace.clone()),
                ));
                repo.last_verification = Some(verif);
            } else {
                repo.push_event(TimelineEvent::new(
                    EventKind::Success,
                    format!(
                        "Mirror up to date ({} branches, {} tags) — skipped push",
                        outcome.branches_mirrored, outcome.tags_mirrored
                    ),
                    Some(project.path_with_namespace.clone()),
                ));
            }
            return Ok(format!(
                "GitLab: up to date ({}b/{}t)",
                outcome.branches_mirrored, outcome.tags_mirrored
            ));
        }

        let mode = if outcome.incremental {
            "Incremental mirror"
        } else {
            "Initial mirror"
        };
        repo.push_event(TimelineEvent::new(
            EventKind::Success,
            format!(
                "{mode} pushed ({} branches, {} tags)",
                outcome.branches_mirrored, outcome.tags_mirrored
            ),
            Some(project.path_with_namespace.clone()),
        ));

        if let Some(verif) = outcome.verification {
            repo.last_verified_at = Some(verif.verified_at);
            repo.push_event(TimelineEvent::new(
                EventKind::Success,
                format!(
                    "Verified {}/{} refs match on GitLab",
                    verif.matched_refs, verif.local_refs
                ),
                None,
            ));
            repo.last_verification = Some(verif);
        }

        Ok(format!(
            "GitLab: {}b/{}t ({})",
            outcome.branches_mirrored,
            outcome.tags_mirrored,
            format_bytes(outcome.mirror_size_bytes)
        ))
    }

    fn run_local_stage(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        config: &AppConfig,
        cancel: &Arc<AtomicBool>,
        prog_start: f32,
        prog_end: f32,
    ) -> Result<String> {
        let (source_dir, staging_guard) = self.prepare_source_tree(
            repo,
            run,
            cancel,
            prog_start,
            prog_start + (prog_end - prog_start) * 0.35,
        )?;
        let from_staged = staging_guard.is_some();
        let copy_start = if from_staged {
            prog_start + (prog_end - prog_start) * 0.35
        } else {
            prog_start
        };

        let summary = run_local_source_backup_from_dir(
            repo,
            &source_dir,
            &config.local_backup,
            from_staged,
            Some(cancel),
            |stage, frac| {
                let p = copy_start + (prog_end - copy_start) * frac;
                self.emit_run_progress(run, stage, p);
            },
        )?;
        drop(staging_guard);

        repo.last_local_backup_at = Some(summary.completed_at);
        if repo.last_backup_at.is_none() {
            repo.last_backup_at = Some(summary.completed_at);
        }
        run.bytes_processed = run.bytes_processed.saturating_add(summary.total_bytes);

        repo.push_event(TimelineEvent::new(
            EventKind::Success,
            format!(
                "Local snapshot: {} copied, {} unchanged ({})",
                summary.files_copied,
                summary.files_unchanged,
                format_bytes(summary.total_bytes)
            ),
            Some(summary.destination.display().to_string()),
        ));

        let label = format!(
            "Local: +{} / {} kept ({})",
            summary.files_copied,
            summary.files_unchanged,
            format_bytes(summary.total_bytes)
        );
        repo.last_local_summary = Some(summary);
        Ok(label)
    }

    fn run_verify_stage(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        config: &AppConfig,
    ) -> Result<String> {
        let base_url = config.gitlab.normalized_base_url().ok_or_else(|| {
            BackFoxError::Config("Self-hosted GitLab URL is not configured.".to_string())
        })?;
        let token = self
            .credentials
            .get_secret(&config.gitlab.credential_account)?
            .ok_or_else(|| BackFoxError::Credential("GitLab token missing.".to_string()))?;

        self.emit_run_progress(run, "Fetching remote project info…", 0.25);
        let client = GitLabClient::new(&base_url, &token)?;
        let path = repo.gitlab_project_path.clone().unwrap_or_else(|| {
            format!(
                "{}/{}",
                config.gitlab.namespace.trim_matches('/'),
                repo.gitlab_slug()
            )
        });
        let project = client.get_project(&path)?.ok_or_else(|| {
            BackFoxError::VerificationFailed(format!("GitLab project '{path}' does not exist yet"))
        })?;

        self.emit_run_progress(run, "Comparing every branch and tag SHA…", 0.65);
        let verif =
            self.git_engine
                .verify_repository(repo, &project.http_url_to_repo, Some(&token))?;

        repo.last_verified_at = Some(verif.verified_at);
        let ok = verif.verified;
        let matched = verif.matched_refs;
        let total = verif.local_refs;
        repo.last_verification = Some(verif);

        if ok {
            repo.push_event(TimelineEvent::new(
                EventKind::Success,
                format!("Integrity verified: {matched}/{total} refs match"),
                None,
            ));
            Ok(format!("Verified {matched}/{total} refs"))
        } else {
            Err(BackFoxError::VerificationFailed(format!(
                "Only {matched}/{total} refs matched on GitLab"
            )))
        }
    }

    fn run_security_stage(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        config: &AppConfig,
        cancel: &Arc<AtomicBool>,
        prog_start: f32,
        prog_end: f32,
    ) -> Result<(String, bool)> {
        let (source_dir, staging_guard) = self.prepare_source_tree(
            repo,
            run,
            cancel,
            prog_start,
            prog_start + (prog_end - prog_start) * 0.30,
        )?;
        let scan_start = if staging_guard.is_some() {
            prog_start + (prog_end - prog_start) * 0.30
        } else {
            prog_start
        };

        let source_auth = self.source_auth();
        let scan_ctx = ScanContext {
            remote_url: repo.source_remote_url.as_deref(),
            github_token: source_auth.github_token.as_deref(),
            rate_limit: &config.rate_limit,
        };
        let report = self.security.scan_repository(
            &source_dir,
            &scan_ctx,
            &config.security,
            Some(cancel),
            |stage, frac| {
                let p = scan_start + (prog_end - scan_start) * frac;
                self.emit_run_progress(run, stage, p);
            },
        )?;
        drop(staging_guard);

        let count = report.findings.len();
        let score = report.risk_score;
        let files = report.files_scanned;
        let dur_ms = report.duration_ms;
        let scanners_str = if report.scanners_used.is_empty() {
            "no scanners".to_string()
        } else {
            report.scanners_used.join(", ")
        };
        let skipped_note = if report.skipped_scanners.is_empty() {
            String::new()
        } else {
            format!(" · Skipped: {}", report.skipped_scanners.join(", "))
        };
        let verdict = report.verdict_label();
        let warn = score > 30;
        let summary = if count == 0 {
            format!("{verdict} ({score}/100) · {files} files · {dur_ms}ms via {scanners_str}")
        } else {
            format!(
                "{verdict} ({score}/100) · {count} finding(s) · {files} files · {dur_ms}ms via {scanners_str}"
            )
        };
        repo.last_security_scan_at = Some(report.scanned_at);
        repo.push_event(TimelineEvent::new(
            if warn {
                EventKind::Warning
            } else {
                EventKind::Success
            },
            format!("Security: {summary}"),
            if skipped_note.is_empty() {
                None
            } else {
                Some(skipped_note.trim_start_matches(" · ").to_string())
            },
        ));
        repo.last_security_report = Some(report);

        Ok((summary, warn))
    }

    /// Return a usable working tree directory for `repo`.
    /// For local working-tree repos, returns `repo.local_path` directly.
    /// For remote-only or bare repos, syncs the bare mirror cache and exports HEAD cleanly
    /// into a temporary staging directory that is automatically deleted when dropped.
    fn prepare_source_tree(
        &self,
        repo: &mut Repository,
        run: &mut BackupRun,
        cancel: &Arc<AtomicBool>,
        prog_start: f32,
        prog_end: f32,
    ) -> Result<(PathBuf, Option<TempDirGuard>)> {
        let has_working_tree = !repo.local_path.as_os_str().is_empty()
            && repo.local_path.is_dir()
            && (repo.local_path.join(".git").exists()
                || !(repo.local_path.join("HEAD").is_file()
                    && repo.local_path.join("objects").is_dir()));

        if has_working_tree {
            return Ok((repo.local_path.clone(), None));
        }

        let cfg = self.config();
        let source_auth = self.source_auth();
        let (mirror_path, _) = self.git_engine.ensure_mirror_synced(
            repo,
            &source_auth,
            &cfg.rate_limit,
            Some(cancel),
            |stage, frac| {
                let p = prog_start + (prog_end - prog_start) * (frac * 0.7);
                self.emit_run_progress(run, stage, p);
            },
        )?;

        let (mirror_branch, mirror_head) = self.git_engine.mirror_head_info(&mirror_path);
        if repo.default_branch.is_none() {
            repo.default_branch = mirror_branch;
        }
        if mirror_head.is_some() {
            repo.head_commit = mirror_head;
        }

        let staging_dir = self
            .paths
            .mirror_cache_dir
            .join(format!("staging-{}", uuid::Uuid::new_v4()));
        self.emit_run_progress(
            run,
            "Exporting clean source tree from mirror…",
            prog_start + (prog_end - prog_start) * 0.85,
        );
        let guard = TempDirGuard(staging_dir.clone());
        self.git_engine
            .export_head_to_dir(&mirror_path, &staging_dir)?;
        Ok((staging_dir, Some(guard)))
    }

    fn emit_run_progress(&self, run: &mut BackupRun, stage: &str, progress: f32) {
        run.stage = stage.to_string();
        run.progress = progress.clamp(0.0, 1.0);
        self.update_run(run.clone());
        self.emit(ProgressEvent::RunUpdated(run.clone()));
    }

    fn get_repo(&self, repo_id: RepoId) -> Option<Repository> {
        self.data
            .read()
            .ok()?
            .repositories
            .iter()
            .find(|r| r.id == repo_id)
            .cloned()
    }

    fn replace_repo(&self, mut repo: Repository) {
        if let Ok(mut d) = self.data.write()
            && let Some(slot) = d.repositories.iter_mut().find(|r| r.id == repo.id)
        {
            // Preserve user-mutable settings changed while the job was executing.
            repo.enabled = slot.enabled;
            repo.local_backup_enabled = slot.local_backup_enabled;
            repo.schedule_override = slot.schedule_override;
            *slot = repo;
        }
    }

    fn mutate_repo<F>(&self, repo_id: RepoId, f: F)
    where
        F: FnOnce(&mut Repository),
    {
        let updated = if let Ok(mut d) = self.data.write() {
            if let Some(repo) = d.repositories.iter_mut().find(|r| r.id == repo_id) {
                f(repo);
                Some(repo.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(repo) = updated {
            self.persist_state();
            self.emit(ProgressEvent::RepoUpdated(Box::new(repo)));
        }
    }

    fn record_run(&self, run: BackupRun) {
        if let Ok(mut d) = self.data.write() {
            d.run_history.insert(0, run);
            d.run_history.truncate(120);
        }
    }

    fn update_run(&self, run: BackupRun) {
        if let Ok(mut d) = self.data.write()
            && let Some(slot) = d.run_history.iter_mut().find(|r| r.id == run.id)
        {
            *slot = run;
        }
    }

    fn get_run(&self, run_id: Uuid) -> Option<BackupRun> {
        self.data
            .read()
            .ok()?
            .run_history
            .iter()
            .find(|r| r.id == run_id)
            .cloned()
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
