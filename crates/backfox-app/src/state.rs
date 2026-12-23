use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use backfox_core::{
    AppConfig, BackupEngine, BackupRun, BackupRunKind, ProgressEvent, RepoId, Repository,
    RunStatus, ScannerToolInfo, ScheduleInterval,
};
use chrono::{DateTime, Utc};
use gpui::{AppContext, Context, Entity, Subscription};

use crate::text_field::{TextField, TextFieldEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Repositories,
    Activity,
    Schedules,
    LocalBackups,
    Security,
    Settings,
}

impl NavSection {
    pub fn title(self) -> &'static str {
        match self {
            Self::Repositories => "Repositories",
            Self::Activity => "Activity",
            Self::Schedules => "Schedules",
            Self::LocalBackups => "Local Backups",
            Self::Security => "Security",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub kind: ToastKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddRepoMode {
    LocalPath,
    RemoteUrl,
}

pub struct BackFoxApp {
    pub engine: Arc<BackupEngine>,
    pub active_section: NavSection,
    pub repositories: Vec<Repository>,
    pub run_history: Vec<BackupRun>,
    pub config: AppConfig,
    pub selected_repo: Option<RepoId>,
    pub security_tools: Vec<ScannerToolInfo>,
    pub has_gitlab_token: bool,
    pub gitlab_connected_user: Option<String>,
    pub has_github_token: bool,
    pub github_connected_user: Option<String>,
    pub has_source_gitlab_token: bool,
    pub source_gitlab_connected_user: Option<String>,
    pub next_scheduled_due: Option<DateTime<Utc>>,
    pub discovering: bool,
    pub discovery_status: Option<String>,
    pub queued_jobs: usize,
    pub security_results_expanded: bool,
    pub security_findings_expanded: bool,
    pub collapsed_finding_repos: HashSet<RepoId>,
    pub toast: Option<ToastMessage>,

    // Add Repository modal state
    pub show_add_modal: bool,
    pub add_repo_mode: AddRepoMode,

    // Interactive TextField entities
    pub search_field: Entity<TextField>,
    pub add_repo_input: Entity<TextField>,
    pub add_repo_name_input: Entity<TextField>,
    pub gitlab_url_field: Entity<TextField>,
    pub gitlab_namespace_field: Entity<TextField>,
    pub gitlab_token_field: Entity<TextField>,
    pub github_token_field: Entity<TextField>,
    pub source_gitlab_token_field: Entity<TextField>,
    pub retry_delay_field: Entity<TextField>,
    pub inter_repo_delay_field: Entity<TextField>,
    pub local_dest_field: Entity<TextField>,
    pub exclude_pattern_field: Entity<TextField>,
    pub scan_root_field: Entity<TextField>,

    pub search_query: String,
    pub _subscriptions: Vec<Subscription>,
    pub _scheduler_task: smol::Task<()>,
}

impl BackFoxApp {
    pub fn new(engine: Arc<BackupEngine>, cx: &mut Context<Self>) -> Self {
        let config = engine.config();
        let repositories = engine.repositories();
        let run_history = engine.run_history();
        let selected_repo = repositories.first().map(|r| r.id);
        let security_tools = engine.detect_security_tools();
        let has_gitlab_token = engine.has_gitlab_token();
        let has_github_token = engine.has_github_token();
        let has_source_gitlab_token = engine.has_source_gitlab_token();

        let search_field = cx.new(|cx| TextField::new("Search repositories…", cx).compact(true));
        let add_repo_input =
            cx.new(|cx| TextField::new("https://github.com/org/repo.git or /path/to/repo", cx));
        let add_repo_name_input = cx.new(|cx| TextField::new("Optional display name", cx));

        let gitlab_url_field = cx.new(|cx| {
            TextField::new("https://gitlab.example.com", cx)
                .with_value(config.gitlab.instance_url.clone())
        });
        let gitlab_namespace_field =
            cx.new(|cx| TextField::new("backups", cx).with_value(config.gitlab.namespace.clone()));
        let gitlab_token_field =
            cx.new(|cx| TextField::new("glpat-… (api, write_repository)", cx).masked(true));
        let github_token_field =
            cx.new(|cx| TextField::new("ghp_… or github_pat_…", cx).masked(true));
        let source_gitlab_token_field =
            cx.new(|cx| TextField::new("glpat-… (read_repository, read_api)", cx).masked(true));
        let retry_delay_field = cx.new(|cx| {
            TextField::new("60", cx)
                .compact(true)
                .with_value(config.rate_limit.retry_delay_secs.to_string())
        });
        let inter_repo_delay_field = cx.new(|cx| {
            TextField::new("0", cx)
                .compact(true)
                .with_value(config.rate_limit.inter_repo_delay_secs.to_string())
        });
        let local_dest_field = cx.new(|cx| {
            TextField::new("/Users/you/BackFoxBackups", cx)
                .with_value(config.local_backup.destination_root.display().to_string())
        });
        let exclude_pattern_field = cx.new(|cx| {
            TextField::new("Add glob pattern (e.g. *.sqlite, .terraform)", cx).compact(true)
        });
        let scan_root_field = cx
            .new(|cx| TextField::new("Add directory to scan (e.g. ~/Projects)", cx).compact(true));

        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe(&search_field, |this, _, event: &TextFieldEvent, cx| {
                if let TextFieldEvent::Changed(text) = event {
                    this.search_query = text.clone();
                    cx.notify();
                }
            }),
        );
        subscriptions.push(cx.subscribe(
            &exclude_pattern_field,
            |this, _, event: &TextFieldEvent, cx| {
                if let TextFieldEvent::Submitted = event {
                    this.add_exclude_pattern(cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe(
            &scan_root_field,
            |this, _, event: &TextFieldEvent, cx| {
                if let TextFieldEvent::Submitted = event {
                    this.add_scan_root(cx);
                }
            },
        ));
        subscriptions.push(
            cx.subscribe(&add_repo_input, |this, _, event: &TextFieldEvent, cx| {
                if let TextFieldEvent::Submitted = event {
                    this.submit_add_repo(cx);
                }
            }),
        );

        // Start low-CPU background scheduler.
        let scheduler_task = engine.spawn_scheduler();

        // Subscribe to push ProgressEvents from BackupEngine (zero polling!).
        let rx = engine.subscribe();
        cx.spawn(async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                let updated = weak.update(cx, |this, cx| {
                    this.handle_engine_event(event, cx);
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let app = Self {
            engine,
            active_section: NavSection::Repositories,
            repositories,
            run_history,
            config,
            selected_repo,
            security_tools,
            has_gitlab_token,
            gitlab_connected_user: None,
            has_github_token,
            github_connected_user: None,
            has_source_gitlab_token,
            source_gitlab_connected_user: None,
            next_scheduled_due: None,
            discovering: false,
            discovery_status: None,
            queued_jobs: 0,
            security_results_expanded: true,
            security_findings_expanded: true,
            collapsed_finding_repos: HashSet::new(),
            toast: None,
            show_add_modal: false,
            add_repo_mode: AddRepoMode::RemoteUrl,
            search_field,
            add_repo_input,
            add_repo_name_input,
            gitlab_url_field,
            gitlab_namespace_field,
            gitlab_token_field,
            github_token_field,
            source_gitlab_token_field,
            retry_delay_field,
            inter_repo_delay_field,
            local_dest_field,
            exclude_pattern_field,
            scan_root_field,
            search_query: String::new(),
            _subscriptions: subscriptions,
            _scheduler_task: scheduler_task,
        };

        // On first launch with no tracked repos yet, kick off automatic discovery silently.
        if app.repositories.is_empty() && !app.config.scan_roots.is_empty() {
            let engine_clone = Arc::clone(&app.engine);
            cx.spawn(async move |weak, cx| {
                let res = engine_clone.discover_repositories().await;
                let _ = weak.update(cx, |this, cx| {
                    this.sync_from_engine();
                    if let Ok((found, added)) = res
                        && found > 0
                    {
                        this.show_toast(
                            ToastKind::Info,
                            format!("Discovered {found} Git repositories ({added} new)"),
                            cx,
                        );
                    }
                    cx.notify();
                });
            })
            .detach();
        }

        app
    }

    pub fn sync_from_engine(&mut self) {
        self.repositories = self.engine.repositories();
        self.run_history = self.engine.run_history();
        self.config = self.engine.config();
        self.has_gitlab_token = self.engine.has_gitlab_token();
        self.has_github_token = self.engine.has_github_token();
        self.has_source_gitlab_token = self.engine.has_source_gitlab_token();
        self.queued_jobs = self.engine.queued_jobs_count();
        if self.selected_repo.is_none()
            || !self
                .repositories
                .iter()
                .any(|r| Some(r.id) == self.selected_repo)
        {
            self.selected_repo = self.repositories.first().map(|r| r.id);
        }
    }

    fn handle_engine_event(&mut self, event: ProgressEvent, cx: &mut Context<Self>) {
        match event {
            ProgressEvent::DiscoveryStarted => {
                self.discovering = true;
                self.discovery_status = Some("Scanning directories…".to_string());
            }
            ProgressEvent::DiscoveryProgress {
                scanned_dirs,
                found_repos,
            } => {
                self.discovering = true;
                self.discovery_status = Some(format!(
                    "Scanned {scanned_dirs} dirs · {found_repos} repos found"
                ));
            }
            ProgressEvent::DiscoveryFinished { found, added } => {
                self.discovering = false;
                self.discovery_status = None;
                self.sync_from_engine();
                self.show_toast(
                    ToastKind::Success,
                    format!("Discovery complete: {found} repositories ({added} added)"),
                    cx,
                );
            }
            ProgressEvent::RunStarted(run)
            | ProgressEvent::RunUpdated(run)
            | ProgressEvent::RunFinished(run) => {
                if let Some(slot) = self.run_history.iter_mut().find(|r| r.id == run.id) {
                    *slot = run.clone();
                } else {
                    self.run_history.insert(0, run.clone());
                    self.run_history.truncate(120);
                }
                if run.status == RunStatus::Failed
                    && let Some(err) = &run.error
                {
                    self.show_toast(ToastKind::Error, format!("{}: {err}", run.repo_name), cx);
                }
            }
            ProgressEvent::RepoUpdated(repo) => {
                if let Some(slot) = self.repositories.iter_mut().find(|r| r.id == repo.id) {
                    *slot = *repo;
                } else {
                    let id = repo.id;
                    self.repositories.push(*repo);
                    self.repositories.sort_by_key(|a| a.name.to_lowercase());
                    if self.selected_repo.is_none() {
                        self.selected_repo = Some(id);
                    }
                }
            }
            ProgressEvent::SchedulerUpdated { next_due } => {
                self.next_scheduled_due = next_due;
            }
            ProgressEvent::StateUpdated => {
                self.sync_from_engine();
            }
        }
        cx.notify();
    }

    pub fn clear_activity_log(&mut self, cx: &mut Context<Self>) {
        let removed = self.engine.clear_activity_history();
        self.sync_from_engine();
        if removed > 0 {
            self.show_toast(
                ToastKind::Info,
                format!(
                    "Cleared {removed} activity log entr{}",
                    if removed == 1 { "y" } else { "ies" }
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn clear_repo_timeline(&mut self, repo_id: RepoId, cx: &mut Context<Self>) {
        if self.engine.clear_repository_timeline(repo_id) {
            self.sync_from_engine();
            self.show_toast(ToastKind::Info, "Repository timeline cleared", cx);
            cx.notify();
        }
    }

    pub fn clear_all_timelines(&mut self, cx: &mut Context<Self>) {
        let cleared = self.engine.clear_all_timelines();
        self.sync_from_engine();
        if cleared > 0 {
            self.show_toast(
                ToastKind::Info,
                format!(
                    "Cleared timelines for {cleared} repositor{}",
                    if cleared == 1 { "y" } else { "ies" }
                ),
                cx,
            );
        }
        cx.notify();
    }

    pub fn has_any_timeline_events(&self) -> bool {
        self.repositories
            .iter()
            .any(|r| !r.recent_events.is_empty())
    }

    pub fn show_toast(&mut self, kind: ToastKind, text: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(ToastMessage {
            kind,
            text: text.into(),
        });
        cx.notify();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast = None;
        cx.notify();
    }

    pub fn active_runs_count(&self) -> usize {
        self.run_history
            .iter()
            .filter(|r| r.status == RunStatus::Running)
            .count()
    }

    pub fn total_security_findings(&self) -> usize {
        self.repositories
            .iter()
            .filter_map(|r| r.last_security_report.as_ref())
            .map(|rep| rep.findings.len())
            .sum()
    }

    pub fn filtered_repositories(&self) -> Vec<&Repository> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.repositories
            .iter()
            .filter(|r| {
                if q.is_empty() {
                    return true;
                }
                r.name.to_ascii_lowercase().contains(&q)
                    || r.provider.label().to_ascii_lowercase().contains(&q)
                    || r.local_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || r.source_remote_url
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&q)
            })
            .collect()
    }

    pub fn selected_repository(&self) -> Option<&Repository> {
        let id = self.selected_repo?;
        self.repositories.iter().find(|r| r.id == id)
    }

    pub fn trigger_discovery(&mut self, cx: &mut Context<Self>) {
        if self.discovering {
            return;
        }
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |weak, cx| {
            let res = engine.discover_repositories().await;
            let _ = weak.update(cx, |this, cx| {
                if let Err(err) = res {
                    this.show_toast(ToastKind::Error, format!("Discovery failed: {err}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn trigger_repo_job(
        &mut self,
        repo_id: RepoId,
        kind: BackupRunKind,
        cx: &mut Context<Self>,
    ) {
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |weak, cx| {
            let res = engine.run_job(repo_id, kind).await;
            let _ = weak.update(cx, |this, cx| {
                this.sync_from_engine();
                if let Ok(run) = res {
                    this.show_toast(
                        ToastKind::Success,
                        format!("{} — {}", run.repo_name, run.summary),
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn trigger_backup_all(&mut self, kind: BackupRunKind, cx: &mut Context<Self>) {
        let engine = Arc::clone(&self.engine);
        let (start_msg, done_msg) = match kind {
            BackupRunKind::SecurityScan => (
                "Scanning all enabled repositories…",
                "Security scan completed",
            ),
            BackupRunKind::LocalSource => (
                "Archiving all enabled repositories…",
                "Local archives completed",
            ),
            BackupRunKind::GitLabMirror => (
                "Mirroring all enabled repositories to GitLab…",
                "GitLab mirrors completed",
            ),
            BackupRunKind::VerifyOnly => (
                "Verifying refs for all enabled repositories…",
                "Ref verification completed",
            ),
            BackupRunKind::FullBackup => (
                "Starting backup for all enabled repositories…",
                "Backups completed",
            ),
        };
        self.show_toast(ToastKind::Info, start_msg, cx);
        cx.spawn(async move |weak, cx| {
            engine.backup_all_enabled(kind).await;
            let _ = weak.update(cx, |this, cx| {
                this.sync_from_engine();
                this.show_toast(ToastKind::Success, done_msg, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn submit_add_repo(&mut self, cx: &mut Context<Self>) {
        let input = self.add_repo_input.read(cx).value().trim().to_string();
        let name = self.add_repo_name_input.read(cx).value().trim().to_string();
        if input.is_empty() {
            self.show_toast(
                ToastKind::Error,
                "Enter a local directory path or Git URL.",
                cx,
            );
            return;
        }

        let is_url = input.starts_with("http://")
            || input.starts_with("https://")
            || input.starts_with("ssh://")
            || input.starts_with("git@");

        let res = if self.add_repo_mode == AddRepoMode::RemoteUrl || is_url {
            let opt_name = if name.is_empty() { None } else { Some(name) };
            self.engine.add_remote_repository(&input, opt_name)
        } else {
            let expanded = expand_tilde(&input);
            self.engine.add_local_repository(expanded)
        };

        match res {
            Ok(repo) => {
                self.selected_repo = Some(repo.id);
                self.show_add_modal = false;
                self.add_repo_input.update(cx, |f, cx| f.clear(cx));
                self.add_repo_name_input.update(cx, |f, cx| f.clear(cx));
                self.sync_from_engine();
                self.show_toast(
                    ToastKind::Success,
                    format!("Added repository '{}'", repo.name),
                    cx,
                );
            }
            Err(err) => {
                self.show_toast(ToastKind::Error, err.to_string(), cx);
            }
        }
    }

    pub fn save_gitlab_settings(&mut self, cx: &mut Context<Self>) {
        let url = self.gitlab_url_field.read(cx).value().trim().to_string();
        let ns = self
            .gitlab_namespace_field
            .read(cx)
            .value()
            .trim()
            .to_string();
        let mut cfg = self.config.clone();
        cfg.gitlab.instance_url = url;
        cfg.gitlab.namespace = if ns.is_empty() {
            "backups".to_string()
        } else {
            ns
        };
        if let Err(err) = self.engine.update_config(cfg) {
            self.show_toast(
                ToastKind::Error,
                format!("Failed to save config: {err}"),
                cx,
            );
            return;
        }
        self.sync_from_engine();
        self.show_toast(ToastKind::Success, "GitLab settings saved", cx);
    }

    pub fn save_gitlab_token(&mut self, cx: &mut Context<Self>) {
        let token = self.gitlab_token_field.read(cx).value().trim().to_string();
        match self.engine.save_gitlab_token(&token) {
            Ok(()) => {
                self.gitlab_token_field.update(cx, |f, cx| f.clear(cx));
                self.has_gitlab_token = true;
                self.show_toast(
                    ToastKind::Success,
                    format!(
                        "Token saved securely to {}",
                        self.engine.credential_backend_name()
                    ),
                    cx,
                );
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn clear_gitlab_token(&mut self, cx: &mut Context<Self>) {
        match self.engine.clear_gitlab_token() {
            Ok(()) => {
                self.has_gitlab_token = false;
                self.gitlab_connected_user = None;
                self.show_toast(
                    ToastKind::Info,
                    "Token removed from OS credential storage",
                    cx,
                );
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn save_github_token(&mut self, cx: &mut Context<Self>) {
        let token = self.github_token_field.read(cx).value().trim().to_string();
        match self.engine.save_github_token(&token) {
            Ok(()) => {
                self.github_token_field.update(cx, |f, cx| f.clear(cx));
                self.has_github_token = true;
                self.github_connected_user = None;
                self.show_toast(
                    ToastKind::Success,
                    format!(
                        "GitHub token saved to {}",
                        self.engine.credential_backend_name()
                    ),
                    cx,
                );
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn clear_github_token(&mut self, cx: &mut Context<Self>) {
        match self.engine.clear_github_token() {
            Ok(()) => {
                self.has_github_token = false;
                self.github_connected_user = None;
                self.show_toast(ToastKind::Info, "GitHub token removed", cx);
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn test_github_connection(&mut self, cx: &mut Context<Self>) {
        let typed = self.github_token_field.read(cx).value().trim().to_string();
        if !typed.is_empty() {
            self.save_github_token(cx);
        }
        let engine = Arc::clone(&self.engine);
        self.show_toast(ToastKind::Info, "Testing GitHub token…", cx);
        cx.spawn(async move |weak, cx| {
            let res = engine.test_github_connection().await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(info) => {
                        let quota = match (info.rate_limit_remaining, info.rate_limit_total) {
                            (Some(rem), Some(tot)) => format!(" · {rem}/{tot} req/hr"),
                            _ => String::new(),
                        };
                        this.github_connected_user = Some(format!("@{}{quota}", info.login));
                        this.show_toast(
                            ToastKind::Success,
                            format!("GitHub connected as @{}{quota}", info.login),
                            cx,
                        );
                    }
                    Err(err) => {
                        this.github_connected_user = None;
                        this.show_toast(ToastKind::Error, err.to_string(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_source_gitlab_token(&mut self, cx: &mut Context<Self>) {
        let token = self
            .source_gitlab_token_field
            .read(cx)
            .value()
            .trim()
            .to_string();
        match self.engine.save_source_gitlab_token(&token) {
            Ok(()) => {
                self.source_gitlab_token_field
                    .update(cx, |f, cx| f.clear(cx));
                self.has_source_gitlab_token = true;
                self.source_gitlab_connected_user = None;
                self.show_toast(
                    ToastKind::Success,
                    format!(
                        "GitLab.com source token saved to {}",
                        self.engine.credential_backend_name()
                    ),
                    cx,
                );
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn clear_source_gitlab_token(&mut self, cx: &mut Context<Self>) {
        match self.engine.clear_source_gitlab_token() {
            Ok(()) => {
                self.has_source_gitlab_token = false;
                self.source_gitlab_connected_user = None;
                self.show_toast(ToastKind::Info, "GitLab.com source token removed", cx);
            }
            Err(err) => self.show_toast(ToastKind::Error, err.to_string(), cx),
        }
    }

    pub fn test_source_gitlab_connection(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .source_gitlab_token_field
            .read(cx)
            .value()
            .trim()
            .to_string();
        if !typed.is_empty() {
            self.save_source_gitlab_token(cx);
        }
        let engine = Arc::clone(&self.engine);
        self.show_toast(ToastKind::Info, "Testing GitLab.com source token…", cx);
        cx.spawn(async move |weak, cx| {
            let res = engine.test_source_gitlab_connection().await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(user) => {
                        this.source_gitlab_connected_user = Some(format!("@{}", user.username));
                        this.show_toast(
                            ToastKind::Success,
                            format!("GitLab.com connected as @{}", user.username),
                            cx,
                        );
                    }
                    Err(err) => {
                        this.source_gitlab_connected_user = None;
                        this.show_toast(ToastKind::Error, err.to_string(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_retry_delay_secs(&mut self, secs: u64, cx: &mut Context<Self>) {
        let clamped = secs.min(backfox_core::RateLimitConfig::MAX_RETRY_SLEEP_SECS);
        self.retry_delay_field
            .update(cx, |f, cx| f.set_value(clamped.to_string(), cx));
        self.mutate_config(cx, |c| c.rate_limit.retry_delay_secs = clamped);
    }

    pub fn apply_retry_delay_field(&mut self, cx: &mut Context<Self>) {
        let raw = self.retry_delay_field.read(cx).value().trim().to_string();
        match raw.parse::<u64>() {
            Ok(secs) => {
                self.set_retry_delay_secs(secs, cx);
                self.show_toast(
                    ToastKind::Success,
                    format!(
                        "Rate-limit retry delay set to {}s",
                        self.config.rate_limit.retry_delay_secs
                    ),
                    cx,
                );
            }
            Err(_) => self.show_toast(
                ToastKind::Error,
                "Enter a whole number of seconds (0–300).",
                cx,
            ),
        }
    }

    pub fn set_inter_repo_delay_secs(&mut self, secs: u64, cx: &mut Context<Self>) {
        let clamped = secs.min(3600);
        self.inter_repo_delay_field
            .update(cx, |f, cx| f.set_value(clamped.to_string(), cx));
        self.mutate_config(cx, |c| c.rate_limit.inter_repo_delay_secs = clamped);
    }

    pub fn apply_inter_repo_delay_field(&mut self, cx: &mut Context<Self>) {
        let raw = self
            .inter_repo_delay_field
            .read(cx)
            .value()
            .trim()
            .to_string();
        match raw.parse::<u64>() {
            Ok(secs) => {
                self.set_inter_repo_delay_secs(secs, cx);
                self.show_toast(
                    ToastKind::Success,
                    format!(
                        "Inter-repository delay set to {}s",
                        self.config.rate_limit.inter_repo_delay_secs
                    ),
                    cx,
                );
            }
            Err(_) => self.show_toast(
                ToastKind::Error,
                "Enter a whole number of seconds (0–3600).",
                cx,
            ),
        }
    }

    pub fn test_gitlab_connection(&mut self, cx: &mut Context<Self>) {
        // Persist any typed URL/namespace first before testing.
        self.save_gitlab_settings(cx);
        let engine = Arc::clone(&self.engine);
        self.show_toast(
            ToastKind::Info,
            "Testing self-hosted GitLab connection…",
            cx,
        );
        cx.spawn(async move |weak, cx| {
            let res = engine.test_gitlab_connection().await;
            let _ = weak.update(cx, |this, cx| {
                match res {
                    Ok(user) => {
                        this.gitlab_connected_user =
                            Some(format!("@{} ({})", user.username, user.name));
                        this.show_toast(
                            ToastKind::Success,
                            format!("Connected to GitLab as @{}", user.username),
                            cx,
                        );
                    }
                    Err(err) => {
                        this.gitlab_connected_user = None;
                        this.show_toast(ToastKind::Error, err.to_string(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn save_local_destination(&mut self, cx: &mut Context<Self>) {
        let raw = self.local_dest_field.read(cx).value().trim().to_string();
        if raw.is_empty() {
            self.show_toast(ToastKind::Error, "Destination path cannot be empty.", cx);
            return;
        }
        let mut cfg = self.config.clone();
        cfg.local_backup.destination_root = expand_tilde(&raw);
        if let Err(err) = self.engine.update_config(cfg) {
            self.show_toast(ToastKind::Error, err.to_string(), cx);
            return;
        }
        self.sync_from_engine();
        self.show_toast(ToastKind::Success, "Local backup destination updated", cx);
    }

    pub fn open_local_backup_folder(&mut self, cx: &mut Context<Self>) {
        let raw = self.local_dest_field.read(cx).value().trim().to_string();
        let target = if raw.is_empty() {
            self.config.local_backup.destination_root.clone()
        } else {
            expand_tilde(&raw)
        };
        self.open_folder(&target, true, cx);
    }

    pub fn open_folder(
        &mut self,
        path: &std::path::Path,
        create_if_missing: bool,
        cx: &mut Context<Self>,
    ) {
        if !path.exists() {
            if create_if_missing {
                if let Err(err) = std::fs::create_dir_all(path) {
                    self.show_toast(
                        ToastKind::Error,
                        format!("Could not create folder {}: {err}", path.display()),
                        cx,
                    );
                    return;
                }
            } else {
                self.show_toast(
                    ToastKind::Error,
                    format!("Path does not exist: {}", path.display()),
                    cx,
                );
                return;
            }
        }

        if let Err(err) = open_in_file_manager(path) {
            self.show_toast(ToastKind::Error, err, cx);
        }
    }

    pub fn add_exclude_pattern(&mut self, cx: &mut Context<Self>) {
        let pat = self
            .exclude_pattern_field
            .read(cx)
            .value()
            .trim()
            .to_string();
        if pat.is_empty() {
            return;
        }
        let mut cfg = self.config.clone();
        if !cfg.local_backup.exclude_patterns.contains(&pat) {
            cfg.local_backup.exclude_patterns.push(pat.clone());
            if let Err(err) = self.engine.update_config(cfg) {
                self.show_toast(ToastKind::Error, err.to_string(), cx);
                return;
            }
            self.sync_from_engine();
        }
        self.exclude_pattern_field.update(cx, |f, cx| f.clear(cx));
        cx.notify();
    }

    pub fn remove_exclude_pattern(&mut self, pattern: &str, cx: &mut Context<Self>) {
        if pattern == ".git" || pattern == ".git/**" {
            self.show_toast(
                ToastKind::Info,
                ".git is always excluded from source-only local backups",
                cx,
            );
            return;
        }
        let mut cfg = self.config.clone();
        cfg.local_backup.exclude_patterns.retain(|p| p != pattern);
        if let Err(err) = self.engine.update_config(cfg) {
            self.show_toast(ToastKind::Error, err.to_string(), cx);
            return;
        }
        self.sync_from_engine();
        cx.notify();
    }

    pub fn add_scan_root(&mut self, cx: &mut Context<Self>) {
        let raw = self.scan_root_field.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        let path = expand_tilde(&raw);
        let mut cfg = self.config.clone();
        if !cfg.scan_roots.contains(&path) {
            cfg.scan_roots.push(path);
            if let Err(err) = self.engine.update_config(cfg) {
                self.show_toast(ToastKind::Error, err.to_string(), cx);
                return;
            }
            self.sync_from_engine();
        }
        self.scan_root_field.update(cx, |f, cx| f.clear(cx));
        cx.notify();
    }

    pub fn remove_scan_root(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        let mut cfg = self.config.clone();
        cfg.scan_roots.retain(|p| p != path);
        if let Err(err) = self.engine.update_config(cfg) {
            self.show_toast(ToastKind::Error, err.to_string(), cx);
            return;
        }
        self.sync_from_engine();
        cx.notify();
    }

    pub fn mutate_config<F>(&mut self, cx: &mut Context<Self>, f: F)
    where
        F: FnOnce(&mut AppConfig),
    {
        let mut cfg = self.config.clone();
        f(&mut cfg);
        if let Err(err) = self.engine.update_config(cfg) {
            self.show_toast(ToastKind::Error, err.to_string(), cx);
            return;
        }
        self.sync_from_engine();
        cx.notify();
    }

    pub fn cycle_repo_schedule(&mut self, repo_id: RepoId, cx: &mut Context<Self>) {
        let current = self
            .repositories
            .iter()
            .find(|r| r.id == repo_id)
            .and_then(|r| r.schedule_override);
        let next = match current {
            None => Some(ScheduleInterval::Manual),
            Some(ScheduleInterval::Manual) => Some(ScheduleInterval::Every15Min),
            Some(ScheduleInterval::Every15Min) => Some(ScheduleInterval::Hourly),
            Some(ScheduleInterval::Hourly) => Some(ScheduleInterval::Every6Hours),
            Some(ScheduleInterval::Every6Hours) => Some(ScheduleInterval::Daily),
            Some(ScheduleInterval::Daily) => Some(ScheduleInterval::Weekly),
            Some(ScheduleInterval::Weekly) => None, // inherit global default
        };
        self.engine.set_repository_schedule(repo_id, next);
        self.sync_from_engine();
        cx.notify();
    }
}

fn open_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = std::process::Command::new("explorer");
        c.arg(path);
        c
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open {}: {e}", path.display()))
}

fn expand_tilde(input: &str) -> PathBuf {
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if input == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    PathBuf::from(input)
}
