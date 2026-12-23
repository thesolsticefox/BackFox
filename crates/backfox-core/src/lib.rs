pub mod config;
pub mod credentials;
pub mod discovery;
pub mod engine;
pub mod error;
pub mod git;
pub mod gitlab;
pub mod local_backup;
pub mod model;
pub mod scheduler;
pub mod security;

pub use config::{
    AppConfig, GitLabConfig, LocalBackupConfig, LocalBackupFormat, RateLimitConfig, ScheduleConfig,
    SecurityConfig, StoragePaths,
};
pub use credentials::{
    CredentialStore, GITHUB_CREDENTIAL_ACCOUNT, GITLAB_SOURCE_CREDENTIAL_ACCOUNT,
    MemoryCredentialStore, OsKeyringStore,
};
pub use engine::BackupEngine;
pub use error::{BackFoxError, Result};
pub use gitlab::{GitHubUserInfo, GitLabUser};
pub use model::{
    BackupRun, BackupRunKind, BackupStatus, EventKind, LocalBackupSummary, ProgressEvent, RepoId,
    RepoProvider, Repository, RunStatus, ScannerRunDetail, ScheduleInterval, SecurityFinding,
    SecurityReport, SecuritySeverity, TimelineEvent, VerificationResult, format_bytes,
    format_relative_time,
};
pub use security::{ScannerToolInfo, SecurityOrchestrator};
