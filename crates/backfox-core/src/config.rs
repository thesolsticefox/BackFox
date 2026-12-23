use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{BackFoxError, Result};
use crate::model::{BackupRun, Repository, ScheduleInterval};

pub const DEFAULT_LOCAL_EXCLUDES: &[&str] = &[
    ".git",
    ".git/**",
    "target",
    "target/**",
    "node_modules",
    "node_modules/**",
    "dist",
    "dist/**",
    "build",
    "build/**",
    ".next",
    ".next/**",
    ".nuxt",
    ".nuxt/**",
    "__pycache__",
    "__pycache__/**",
    ".venv",
    ".venv/**",
    "venv",
    "venv/**",
    ".cache",
    ".cache/**",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".gradle",
    ".idea",
    "bin",
    "obj",
    "*.o",
    "*.obj",
    "*.pyc",
    "*.pyo",
    "*.class",
    "*.log",
    ".DS_Store",
    "Thumbs.db",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitLabConfig {
    pub instance_url: String,
    pub namespace: String,
    pub visibility: String,
    pub verify_after_push: bool,
    pub auto_create_projects: bool,
    pub credential_account: String,
}

impl Default for GitLabConfig {
    fn default() -> Self {
        Self {
            instance_url: String::new(),
            namespace: "backups".to_string(),
            visibility: "private".to_string(),
            verify_after_push: true,
            auto_create_projects: true,
            credential_account: "gitlab-pat".to_string(),
        }
    }
}

impl GitLabConfig {
    pub fn normalized_base_url(&self) -> Option<String> {
        let trimmed = self.instance_url.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Some(trimmed.to_string())
        } else {
            Some(format!("https://{trimmed}"))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LocalBackupFormat {
    /// Compressed `.tar.gz` source archive (GitLab/GitHub tarball style, preserves permissions).
    #[default]
    TarGz,
    /// Compressed `.zip` source archive (GitHub "Download ZIP" style, universal).
    Zip,
    /// Uncompressed incremental directory copy.
    Directory,
}

impl LocalBackupFormat {
    pub const ALL: [LocalBackupFormat; 3] = [Self::TarGz, Self::Zip, Self::Directory];

    pub fn label(self) -> &'static str {
        match self {
            Self::TarGz => ".tar.gz",
            Self::Zip => ".zip",
            Self::Directory => "Directory",
        }
    }

    pub fn target_path(self, destination_root: &Path, slug: &str) -> PathBuf {
        match self {
            Self::TarGz => destination_root.join(format!("{slug}.tar.gz")),
            Self::Zip => destination_root.join(format!("{slug}.zip")),
            Self::Directory => destination_root.join(slug),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalBackupConfig {
    pub enabled: bool,
    pub destination_root: PathBuf,
    #[serde(default)]
    pub format: LocalBackupFormat,
    pub respect_gitignore: bool,
    pub verify_hashes: bool,
    pub prune_deleted: bool,
    pub exclude_patterns: Vec<String>,
}

impl Default for LocalBackupConfig {
    fn default() -> Self {
        let destination_root = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BackFoxBackups");
        Self {
            enabled: true,
            destination_root,
            format: LocalBackupFormat::TarGz,
            respect_gitignore: true,
            verify_hashes: true,
            prune_deleted: true,
            exclude_patterns: DEFAULT_LOCAL_EXCLUDES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    pub enabled: bool,
    pub enable_trivy: bool,
    #[serde(default = "default_true")]
    pub enable_scanrepo: bool,
    pub enable_local_heuristics: bool,
    /// Allow outbound lookups (Trivy DB updates & private `--no-publish` ScanRepo checks).
    #[serde(default = "default_true")]
    pub allow_network_queries: bool,
    /// BackFox never uploads local repository source code to third parties.
    pub allow_source_upload: bool,
    pub scan_after_backup: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            enable_trivy: true,
            enable_scanrepo: true,
            enable_local_heuristics: true,
            allow_network_queries: true,
            allow_source_upload: false,
            scan_after_backup: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleConfig {
    pub auto_backup_enabled: bool,
    pub default_interval: ScheduleInterval,
    pub max_concurrent_jobs: usize,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            auto_backup_enabled: false,
            default_interval: ScheduleInterval::Every6Hours,
            max_concurrent_jobs: 2,
        }
    }
}

fn default_retry_delay_secs() -> u64 {
    60
}

fn default_max_retries() -> u32 {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitConfig {
    /// Seconds to wait before retrying a rate-limited request (HTTP 429 / GitHub 403).
    /// Set to 0 to disable automatic retries.
    #[serde(default = "default_retry_delay_secs")]
    pub retry_delay_secs: u64,
    /// Maximum automatic retry attempts when rate-limited (0 disables retries).
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    /// Delay in seconds between repositories during batch/scheduled runs (0 = no delay).
    #[serde(default)]
    pub inter_repo_delay_secs: u64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            retry_delay_secs: default_retry_delay_secs(),
            max_retries: default_max_retries(),
            inter_repo_delay_secs: 0,
        }
    }
}

impl RateLimitConfig {
    /// Maximum safety cap for any single automatic retry sleep (5 minutes).
    pub const MAX_RETRY_SLEEP_SECS: u64 = 300;

    /// Effective bounded retry sleep in seconds (0 disables automatic retries).
    pub fn effective_retry_secs(&self) -> u64 {
        self.retry_delay_secs.min(Self::MAX_RETRY_SLEEP_SECS)
    }

    pub fn retries_enabled(&self) -> bool {
        self.retry_delay_secs > 0 && self.max_retries > 0
    }
}

/// Returns `true` when an error/stderr string indicates an upstream HTTP 429 / GitHub API rate limit.
pub fn is_rate_limit_message(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("rate limit exceeded")
        || lower.contains("secondary rate limit")
        || lower.contains("too many requests")
        || lower.contains("http 429")
        || lower.contains("returned error: 429")
        || lower.contains("status 429")
        || lower.contains("retry later")
}

/// Sleep for `secs` seconds in 1-second slices, invoking `on_tick(remaining_secs)` and aborting
/// immediately with `BackFoxError::Cancelled` if `cancel` is triggered.
pub fn sleep_cancellable<F>(
    secs: u64,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_tick: F,
) -> Result<()>
where
    F: FnMut(u64),
{
    for remaining in (1..=secs).rev() {
        if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(BackFoxError::Cancelled);
        }
        on_tick(remaining);
        // Sleep in 200ms ticks so cancellation feels instantaneous.
        for _ in 0..5 {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err(BackFoxError::Cancelled);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub glass_blur: bool,
    pub show_compact_rows: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            glass_blur: true,
            show_compact_rows: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub scan_roots: Vec<PathBuf>,
    pub gitlab: GitLabConfig,
    pub local_backup: LocalBackupConfig,
    pub security: SecurityConfig,
    pub schedule: ScheduleConfig,
    #[serde(default)]
    pub rate_limit: RateLimitConfig,
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut scan_roots = Vec::new();
        if let Some(home) = dirs::home_dir() {
            for candidate in ["Documents/Projects", "Projects", "Developer", "Code", "src"] {
                let p = home.join(candidate);
                if p.is_dir() {
                    scan_roots.push(p);
                }
            }
            if scan_roots.is_empty() {
                scan_roots.push(home);
            }
        }
        Self {
            scan_roots,
            gitlab: GitLabConfig::default(),
            local_backup: LocalBackupConfig::default(),
            security: SecurityConfig::default(),
            schedule: ScheduleConfig::default(),
            rate_limit: RateLimitConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedState {
    pub repositories: Vec<Repository>,
    pub run_history: Vec<BackupRun>,
}

#[derive(Debug, Clone)]
pub struct StoragePaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub mirror_cache_dir: PathBuf,
}

impl StoragePaths {
    pub fn default_os() -> Self {
        let config_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BackFox");
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("BackFox");
        let mirror_cache_dir = dirs::cache_dir()
            .unwrap_or_else(|| data_dir.clone())
            .join("BackFox")
            .join("mirrors");
        Self {
            config_dir,
            data_dir,
            mirror_cache_dir,
        }
    }

    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            config_dir: root.join("config"),
            data_dir: root.join("data"),
            mirror_cache_dir: root.join("mirrors"),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.config_dir)?;
        fs::create_dir_all(&self.data_dir)?;
        fs::create_dir_all(&self.mirror_cache_dir)?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let path = self.config_file();
        if !path.exists() {
            return Ok(AppConfig::default());
        }
        let raw = fs::read_to_string(&path)?;
        toml::from_str(&raw)
            .map_err(|e| BackFoxError::Config(format!("Failed to parse {}: {e}", path.display())))
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<()> {
        self.ensure_dirs()?;
        let serialized = toml::to_string_pretty(config)
            .map_err(|e| BackFoxError::Config(format!("Failed to serialize config: {e}")))?;
        atomic_write(&self.config_file(), serialized.as_bytes())
    }

    pub fn load_state(&self) -> Result<PersistedState> {
        let path = self.state_file();
        if !path.exists() {
            return Ok(PersistedState::default());
        }
        let raw = fs::read_to_string(&path)?;
        serde_json::from_str(&raw)
            .map_err(|e| BackFoxError::Config(format!("Failed to parse {}: {e}", path.display())))
    }

    pub fn save_state(&self, state: &PersistedState) -> Result<()> {
        self.ensure_dirs()?;
        let serialized = serde_json::to_vec_pretty(state)
            .map_err(|e| BackFoxError::Config(format!("Failed to serialize state: {e}")))?;
        atomic_write(&self.state_file(), &serialized)
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| BackFoxError::Config(format!("Invalid path: {}", path.display())))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.tmp.{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        uuid::Uuid::new_v4()
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}
