use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::WalkDir;

use crate::error::{BackFoxError, Result};
use crate::model::{RepoProvider, Repository};

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".cargo",
    ".rustup",
    ".cache",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".m2",
    ".Trash",
    "Library",
    "Applications",
    "AppData",
    "Program Files",
    "Program Files (x86)",
    "Windows",
    "System Volume Information",
    "$RECYCLE.BIN",
    "proc",
    "sys",
    "dev",
    "vendor",
    "Pods",
    "DerivedData",
];

#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    pub max_depth: usize,
    pub include_hidden: bool,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            max_depth: 5,
            include_hidden: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveryProgress {
    pub scanned_dirs: usize,
    pub found_repos: usize,
}

/// Efficiently scan `roots` for Git repositories while pruning heavy build/system trees
/// and skipping traversal inside already-discovered repositories.
pub fn discover_repositories<F>(
    roots: &[PathBuf],
    options: &DiscoveryOptions,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<Vec<Repository>>
where
    F: FnMut(DiscoveryProgress),
{
    let mut found_paths: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut scanned_dirs: usize = 0;

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut iter = WalkDir::new(root)
            .follow_links(false)
            .max_depth(options.max_depth)
            .into_iter();

        while let Some(entry_res) = iter.next() {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(BackFoxError::Cancelled);
            }

            let Ok(entry) = entry_res else {
                continue;
            };

            if !entry.file_type().is_dir() {
                continue;
            }

            let path = entry.path();
            let depth = entry.depth();

            if depth > 0 {
                let name = entry.file_name().to_string_lossy();
                if SKIP_DIRS.iter().any(|skip| name.eq_ignore_ascii_case(skip)) {
                    iter.skip_current_dir();
                    continue;
                }
                if !options.include_hidden && name.starts_with('.') {
                    iter.skip_current_dir();
                    continue;
                }
            }

            scanned_dirs += 1;

            if is_git_repo_root(path) {
                let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if seen.insert(canonical.clone()) {
                    found_paths.push(canonical);
                }
                // Prune descending inside a discovered repository for fast low-CPU scans.
                iter.skip_current_dir();
            }

            if scanned_dirs.is_multiple_of(64) {
                on_progress(DiscoveryProgress {
                    scanned_dirs,
                    found_repos: found_paths.len(),
                });
            }
        }
    }

    on_progress(DiscoveryProgress {
        scanned_dirs,
        found_repos: found_paths.len(),
    });

    let mut repos = Vec::with_capacity(found_paths.len());
    for path in found_paths {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(BackFoxError::Cancelled);
        }
        if let Ok(repo) = inspect_local_repository(&path) {
            repos.push(repo);
        }
    }

    repos.sort_by_key(|a| a.name.to_lowercase());
    Ok(repos)
}

pub fn is_git_repo_root(path: &Path) -> bool {
    let dot_git = path.join(".git");
    if dot_git.is_dir() || dot_git.is_file() {
        return true;
    }
    // Also detect bare repositories directly added by the user.
    path.join("HEAD").is_file() && path.join("objects").is_dir() && path.join("refs").is_dir()
}

/// Inspect a local Git repository and populate its metadata cheaply.
pub fn inspect_local_repository(path: &Path) -> Result<Repository> {
    if !path.exists() {
        return Err(BackFoxError::Discovery(format!(
            "Path does not exist: {}",
            path.display()
        )));
    }
    if !is_git_repo_root(path) {
        return Err(BackFoxError::Discovery(format!(
            "Not a Git repository: {}",
            path.display()
        )));
    }

    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".git").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "repository".to_string());

    let remote_url = detect_primary_remote(&canonical);
    let mut repo = Repository::new(name, canonical.clone(), remote_url);
    refresh_repo_metadata(&mut repo);
    Ok(repo)
}

/// Create a managed Repository entry directly from a remote Git URL (GitHub, GitLab, third-party).
pub fn repository_from_remote_url(
    remote_url: &str,
    name_override: Option<String>,
) -> Result<Repository> {
    let trimmed = remote_url.trim();
    if trimmed.is_empty() {
        return Err(BackFoxError::InvalidInput(
            "Remote Git URL cannot be empty".to_string(),
        ));
    }

    let inferred_name = name_override
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| infer_name_from_remote(trimmed));

    let mut repo = Repository::new(inferred_name, PathBuf::new(), Some(trimmed.to_string()));
    repo.provider = RepoProvider::from_remote_url(trimmed);
    repo.local_backup_enabled = true;
    Ok(repo)
}

/// Refresh Git metadata (branches, tags, HEAD, dirty state, .git size) for an existing repo.
pub fn refresh_repo_metadata(repo: &mut Repository) {
    if repo.local_path.as_os_str().is_empty() || !repo.local_path.exists() {
        return;
    }

    if let Some(remote) = detect_primary_remote(&repo.local_path) {
        repo.provider = RepoProvider::from_remote_url(&remote);
        repo.source_remote_url = Some(remote);
    }

    repo.default_branch = run_git_capture(&repo.local_path, &["symbolic-ref", "--short", "HEAD"])
        .or_else(|| run_git_capture(&repo.local_path, &["rev-parse", "--abbrev-ref", "HEAD"]));
    repo.head_commit = run_git_capture(&repo.local_path, &["rev-parse", "--short=8", "HEAD"]);

    if let Some(branches) = run_git_capture(
        &repo.local_path,
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    ) {
        repo.branch_count = branches.lines().filter(|l| !l.trim().is_empty()).count();
    }

    if let Some(tags) = run_git_capture(
        &repo.local_path,
        &["for-each-ref", "--format=%(refname)", "refs/tags"],
    ) {
        repo.tag_count = tags.lines().filter(|l| !l.trim().is_empty()).count();
    }

    if let Some(status) = run_git_capture(
        &repo.local_path,
        &["status", "--porcelain", "--untracked-files=no"],
    ) {
        repo.is_dirty = !status.trim().is_empty();
    }

    repo.repo_size_bytes = estimate_git_objects_size(&repo.local_path);
}

fn detect_primary_remote(path: &Path) -> Option<String> {
    if let Some(origin) = run_git_capture(path, &["remote", "get-url", "origin"])
        && !origin.is_empty()
    {
        return Some(origin);
    }
    let remotes = run_git_capture(path, &["remote"])?;
    let first = remotes.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    run_git_capture(path, &["remote", "get-url", first]).filter(|s| !s.is_empty())
}

fn run_git_capture(path: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn estimate_git_objects_size(repo_path: &Path) -> u64 {
    let objects_dir = if repo_path.join(".git").is_dir() {
        repo_path.join(".git").join("objects")
    } else {
        repo_path.join("objects")
    };
    if !objects_dir.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut files_checked = 0usize;
    for entry in WalkDir::new(&objects_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(std::result::Result::ok)
    {
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
            files_checked += 1;
            if files_checked > 4096 {
                break;
            }
        }
    }
    total
}

fn infer_name_from_remote(remote: &str) -> String {
    let cleaned = remote.trim_end_matches('/').trim_end_matches(".git");
    cleaned
        .rsplit(['/', ':'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("remote-repo")
        .to_string()
}
