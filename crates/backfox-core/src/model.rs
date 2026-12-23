use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type RepoId = Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepoProvider {
    GitHub,
    GitLab,
    Bitbucket,
    SelfHosted,
    LocalOnly,
    ThirdParty(String),
}

impl RepoProvider {
    pub fn label(&self) -> &str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Bitbucket => "Bitbucket",
            Self::SelfHosted => "Self-Hosted",
            Self::LocalOnly => "Local",
            Self::ThirdParty(host) => host.as_str(),
        }
    }

    pub fn short_badge(&self) -> &str {
        match self {
            Self::GitHub => "GH",
            Self::GitLab => "GL",
            Self::Bitbucket => "BB",
            Self::SelfHosted => "SH",
            Self::LocalOnly => "LC",
            Self::ThirdParty(_) => "3P",
        }
    }

    pub fn from_remote_url(url: &str) -> Self {
        let lower = url.to_ascii_lowercase();
        if lower.contains("github.com") {
            Self::GitHub
        } else if lower.contains("gitlab.com") {
            Self::GitLab
        } else if lower.contains("bitbucket.org") {
            Self::Bitbucket
        } else if let Some(host) = extract_host(url) {
            if host.contains("gitlab")
                || host.contains("git.")
                || host.ends_with(".local")
                || host.ends_with(".lan")
            {
                Self::SelfHosted
            } else {
                Self::ThirdParty(host)
            }
        } else {
            Self::LocalOnly
        }
    }
}

fn extract_host(remote: &str) -> Option<String> {
    if let Ok(parsed) = url::Url::parse(remote) {
        return parsed.host_str().map(ToOwned::to_owned);
    }
    // SCP-like SSH format: git@host:org/repo.git
    let after_at = remote.split('@').nth(1)?;
    let host = after_at.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupStatus {
    Pending,
    Syncing,
    Protected,
    Warning,
    Failed,
}

impl BackupStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Syncing => "Syncing",
            Self::Protected => "Backed Up",
            Self::Warning => "Warning",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScheduleInterval {
    Manual,
    Every15Min,
    Hourly,
    #[default]
    Every6Hours,
    Daily,
    Weekly,
}

impl ScheduleInterval {
    pub const ALL: [ScheduleInterval; 6] = [
        Self::Manual,
        Self::Every15Min,
        Self::Hourly,
        Self::Every6Hours,
        Self::Daily,
        Self::Weekly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Every15Min => "Every 15m",
            Self::Hourly => "Hourly",
            Self::Every6Hours => "Every 6h",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
        }
    }

    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Manual => None,
            Self::Every15Min => Some(Duration::from_secs(15 * 60)),
            Self::Hourly => Some(Duration::from_secs(60 * 60)),
            Self::Every6Hours => Some(Duration::from_secs(6 * 60 * 60)),
            Self::Daily => Some(Duration::from_secs(24 * 60 * 60)),
            Self::Weekly => Some(Duration::from_secs(7 * 24 * 60 * 60)),
        }
    }

    pub fn next_run_after(
        self,
        last: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Option<DateTime<Utc>> {
        let dur = self.duration()?;
        let chrono_dur = chrono::Duration::from_std(dur).ok()?;
        match last {
            Some(ts) => Some(ts + chrono_dur),
            None => Some(now),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Success,
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineEvent {
    pub timestamp: DateTime<Utc>,
    pub kind: EventKind,
    pub message: String,
    pub detail: Option<String>,
}

impl TimelineEvent {
    pub fn new(kind: EventKind, message: impl Into<String>, detail: Option<String>) -> Self {
        Self {
            timestamp: Utc::now(),
            kind,
            message: message.into(),
            detail,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationResult {
    pub verified_at: DateTime<Utc>,
    pub verified: bool,
    pub local_refs: usize,
    pub remote_refs: usize,
    pub matched_refs: usize,
    pub mismatched_refs: Vec<String>,
    pub missing_remote_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBackupSummary {
    pub completed_at: DateTime<Utc>,
    pub destination: PathBuf,
    pub files_copied: usize,
    pub files_unchanged: usize,
    pub files_removed: usize,
    pub files_excluded: usize,
    pub total_bytes: u64,
    pub verified: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SecuritySeverity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl SecuritySeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "Critical",
            Self::High => "High",
            Self::Medium => "Medium",
            Self::Low => "Low",
            Self::Info => "Info",
        }
    }

    pub fn risk_weight(self) -> u8 {
        match self {
            Self::Critical => 30,
            Self::High => 18,
            Self::Medium => 8,
            Self::Low => 3,
            Self::Info => 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityFinding {
    pub id: String,
    pub scanner: String,
    pub severity: SecuritySeverity,
    pub title: String,
    pub target: String,
    pub description: String,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannerRunDetail {
    pub scanner: String,
    pub ran: bool,
    pub status_note: String,
    pub findings_count: usize,
    pub files_inspected: usize,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityReport {
    pub scanned_at: DateTime<Utc>,
    pub scanners_used: Vec<String>,
    pub skipped_scanners: Vec<String>,
    pub findings: Vec<SecurityFinding>,
    pub risk_score: u8,
    pub network_used: bool,
    pub source_uploaded: bool,
    #[serde(default)]
    pub files_scanned: usize,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub scanner_details: Vec<ScannerRunDetail>,
}

impl SecurityReport {
    pub fn compute_risk_score(findings: &[SecurityFinding]) -> u8 {
        let sum: u32 = findings
            .iter()
            .map(|f| f.severity.risk_weight() as u32)
            .sum();
        sum.min(100) as u8
    }

    pub fn risk_label(&self) -> &'static str {
        match self.risk_score {
            0 => "Clean",
            1..=30 => "Low",
            31..=60 => "Moderate",
            61..=80 => "Elevated",
            _ => "Critical",
        }
    }

    pub fn verdict_label(&self) -> &'static str {
        match self.risk_score {
            0 => "Safe",
            1..=30 => "Low Risk",
            31..=60 => "Suspicious",
            _ => "Unsafe",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repository {
    pub id: RepoId,
    pub name: String,
    pub local_path: PathBuf,
    pub source_remote_url: Option<String>,
    pub provider: RepoProvider,
    pub gitlab_project_path: Option<String>,
    pub gitlab_project_id: Option<u64>,
    pub default_branch: Option<String>,
    pub head_commit: Option<String>,
    pub branch_count: usize,
    pub tag_count: usize,
    pub is_dirty: bool,
    pub repo_size_bytes: u64,
    pub enabled: bool,
    pub local_backup_enabled: bool,
    pub security_scan_enabled: bool,
    pub schedule_override: Option<ScheduleInterval>,
    pub status: BackupStatus,
    pub last_backup_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_gitlab_backup_at: Option<DateTime<Utc>>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub last_local_backup_at: Option<DateTime<Utc>>,
    pub last_security_scan_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub recent_events: Vec<TimelineEvent>,
    pub last_verification: Option<VerificationResult>,
    pub last_local_summary: Option<LocalBackupSummary>,
    pub last_security_report: Option<SecurityReport>,
}

impl Repository {
    pub fn new(name: String, local_path: PathBuf, source_remote_url: Option<String>) -> Self {
        let provider = source_remote_url
            .as_deref()
            .map(RepoProvider::from_remote_url)
            .unwrap_or(RepoProvider::LocalOnly);

        Self {
            id: Uuid::new_v4(),
            name,
            local_path,
            source_remote_url,
            provider,
            gitlab_project_path: None,
            gitlab_project_id: None,
            default_branch: None,
            head_commit: None,
            branch_count: 0,
            tag_count: 0,
            is_dirty: false,
            repo_size_bytes: 0,
            enabled: true,
            local_backup_enabled: true,
            security_scan_enabled: true,
            schedule_override: None,
            status: BackupStatus::Pending,
            last_backup_at: None,
            last_gitlab_backup_at: None,
            last_verified_at: None,
            last_local_backup_at: None,
            last_security_scan_at: None,
            last_error: None,
            recent_events: Vec::new(),
            last_verification: None,
            last_local_summary: None,
            last_security_report: None,
        }
    }

    /// Timestamp of the last completed GitLab mirror backup for this repository.
    /// Falls back to `last_backup_at` only when `gitlab_project_path` is already recorded
    /// (preserving compatibility with state files written before `last_gitlab_backup_at`).
    pub fn gitlab_mirror_timestamp(&self) -> Option<DateTime<Utc>> {
        self.last_gitlab_backup_at.or_else(|| {
            if self.gitlab_project_path.is_some() {
                self.last_backup_at
            } else {
                None
            }
        })
    }

    pub fn is_mirrored_to_gitlab(&self) -> bool {
        self.gitlab_mirror_timestamp().is_some()
    }

    pub fn push_event(&mut self, event: TimelineEvent) {
        self.recent_events.insert(0, event);
        self.recent_events.truncate(25);
    }

    pub fn effective_schedule(&self, default_interval: ScheduleInterval) -> ScheduleInterval {
        self.schedule_override.unwrap_or(default_interval)
    }

    pub fn gitlab_slug(&self) -> String {
        let mut slug = String::with_capacity(self.name.len());
        let mut last_dash = false;
        for ch in self.name.chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                slug.push(ch.to_ascii_lowercase());
                last_dash = false;
            } else if !last_dash && !slug.is_empty() {
                slug.push('-');
                last_dash = true;
            }
        }
        let trimmed = slug.trim_matches(['-', '.']).to_string();
        if trimmed.is_empty() {
            format!("repo-{}", &self.id.to_string()[..8])
        } else {
            trimmed
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupRunKind {
    GitLabMirror,
    LocalSource,
    FullBackup,
    VerifyOnly,
    SecurityScan,
}

impl BackupRunKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::GitLabMirror => "GitLab Mirror",
            Self::LocalSource => "Local Source",
            Self::FullBackup => "Full Backup",
            Self::VerifyOnly => "Verify Refs",
            Self::SecurityScan => "Security Scan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunStatus {
    Running,
    Succeeded,
    Warning,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Succeeded => "Succeeded",
            Self::Warning => "Warning",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRun {
    pub id: Uuid,
    pub repo_id: RepoId,
    pub repo_name: String,
    pub kind: BackupRunKind,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: RunStatus,
    pub stage: String,
    pub progress: f32,
    pub bytes_processed: u64,
    pub summary: String,
    pub error: Option<String>,
}

impl BackupRun {
    pub fn start(repo: &Repository, kind: BackupRunKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            repo_id: repo.id,
            repo_name: repo.name.clone(),
            kind,
            started_at: Utc::now(),
            finished_at: None,
            status: RunStatus::Running,
            stage: "Initializing…".to_string(),
            progress: 0.05,
            bytes_processed: 0,
            summary: String::new(),
            error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProgressEvent {
    DiscoveryStarted,
    DiscoveryProgress {
        scanned_dirs: usize,
        found_repos: usize,
    },
    DiscoveryFinished {
        found: usize,
        added: usize,
    },
    RunStarted(BackupRun),
    RunUpdated(BackupRun),
    RunFinished(BackupRun),
    RepoUpdated(Box<Repository>),
    SchedulerUpdated {
        next_due: Option<DateTime<Utc>>,
    },
    StateUpdated,
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

pub fn format_relative_time(ts: Option<DateTime<Utc>>) -> String {
    let Some(ts) = ts else {
        return "Never".to_string();
    };
    let delta = Utc::now().signed_duration_since(ts);
    let secs = delta.num_seconds();
    if secs < 0 {
        let future = -secs;
        if future < 60 {
            format!("in {future}s")
        } else if future < 3600 {
            format!("in {}m", future / 60)
        } else if future < 86_400 {
            format!("in {}h", future / 3600)
        } else {
            format!("in {}d", future / 86_400)
        }
    } else if secs < 45 {
        "Just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}
