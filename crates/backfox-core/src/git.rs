use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use chrono::Utc;

use crate::config::{RateLimitConfig, is_rate_limit_message, sleep_cancellable};
use crate::error::{BackFoxError, Result, scrub_secrets};
use crate::model::{Repository, VerificationResult};

/// Optional upstream source credentials fetched from native OS credential storage.
#[derive(Debug, Clone, Default)]
pub struct SourceAuth {
    pub github_token: Option<String>,
    pub gitlab_source_token: Option<String>,
}

impl SourceAuth {
    /// Choose the matching `(http_username, token)` for an HTTPS source URL, if configured.
    pub fn credentials_for_url(&self, source_url: &str) -> Option<(&'static str, &str)> {
        let parsed = url::Url::parse(source_url).ok()?;
        let host = parsed.host_str()?.to_ascii_lowercase();
        if host == "github.com" || host.ends_with(".github.com") {
            let tok = self.github_token.as_deref()?.trim();
            if !tok.is_empty() {
                return Some(("x-access-token", tok));
            }
        } else if host == "gitlab.com" || host.ends_with(".gitlab.com") {
            let tok = self.gitlab_source_token.as_deref()?.trim();
            if !tok.is_empty() {
                return Some(("oauth2", tok));
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct MirrorBackupOutcome {
    pub mirror_path: PathBuf,
    pub incremental: bool,
    pub up_to_date: bool,
    pub branches_mirrored: usize,
    pub tags_mirrored: usize,
    pub mirror_size_bytes: u64,
    pub verification: Option<VerificationResult>,
}

/// Manages incremental bare Git mirrors and verified pushes to a target GitLab (or any Git) remote.
#[derive(Debug, Clone)]
pub struct GitMirrorEngine {
    mirror_cache_dir: PathBuf,
}

impl GitMirrorEngine {
    pub fn new(mirror_cache_dir: PathBuf) -> Self {
        Self { mirror_cache_dir }
    }

    pub fn mirror_path_for(&self, repo: &Repository) -> PathBuf {
        self.mirror_cache_dir.join(format!("{}.git", repo.id))
    }

    /// Ensure the local bare mirror cache for `repo` exists and is incrementally synced with its source.
    /// Returns `(mirror_path, was_incremental)`.
    pub fn ensure_mirror_synced<F>(
        &self,
        repo: &Repository,
        source_auth: &SourceAuth,
        rate_limit: &RateLimitConfig,
        cancel: Option<&AtomicBool>,
        mut on_stage: F,
    ) -> Result<(PathBuf, bool)>
    where
        F: FnMut(&str, f32),
    {
        fs::create_dir_all(&self.mirror_cache_dir)?;

        let source = resolve_backup_source(repo)?;
        let (src_auth_env, src_raw_token) = match source_auth.credentials_for_url(&source) {
            Some((user, tok)) => (
                build_http_auth_env_with_user(&source, user, Some(tok)),
                Some(tok),
            ),
            None => (None, None),
        };
        let mirror_path = self.mirror_path_for(repo);
        let is_existing_mirror =
            mirror_path.join("HEAD").is_file() && mirror_path.join("objects").is_dir();

        check_cancelled(cancel)?;

        if !is_existing_mirror {
            if mirror_path.exists() {
                let _ = fs::remove_dir_all(&mirror_path);
            }
            on_stage("Creating initial bare mirror…", 0.15);
            let mirror_str = mirror_path.to_string_lossy().to_string();
            run_git_with_retry(
                None,
                &["clone", "--mirror", "--quiet", &source, &mirror_str],
                src_auth_env.as_ref(),
                src_raw_token,
                rate_limit,
                cancel,
                |msg| on_stage(msg, 0.15),
            )?;
        } else {
            on_stage("Fetching incremental commits, branches & tags…", 0.25);
            run_git_with_retry(
                Some(&mirror_path),
                &[
                    "fetch",
                    "--prune",
                    "--quiet",
                    &source,
                    "+refs/heads/*:refs/heads/*",
                    "+refs/tags/*:refs/tags/*",
                ],
                src_auth_env.as_ref(),
                src_raw_token,
                rate_limit,
                cancel,
                |msg| on_stage(msg, 0.25),
            )?;
        }

        check_cancelled(cancel)?;
        Ok((mirror_path, is_existing_mirror))
    }

    /// Read `(default_branch, short_head_sha)` from a bare mirror cache.
    pub fn mirror_head_info(&self, mirror_path: &Path) -> (Option<String>, Option<String>) {
        if !mirror_path.join("HEAD").is_file() {
            return (None, None);
        }
        let branch = run_git(
            Some(mirror_path),
            &["symbolic-ref", "--short", "HEAD"],
            None,
            None,
        )
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
        let head = run_git(
            Some(mirror_path),
            &["rev-parse", "--short=8", "HEAD"],
            None,
            None,
        )
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
        (branch, head)
    }

    /// Export the HEAD (or first branch) source files from a bare mirror into `staging_dir`
    /// without placing any `.git` metadata inside `staging_dir`.
    pub fn export_head_to_dir(&self, mirror_path: &Path, staging_dir: &Path) -> Result<()> {
        fs::create_dir_all(staging_dir)?;

        // Determine a valid commit-ish to export (prefer HEAD, fall back to first branch).
        let target_ref = if run_git(
            Some(mirror_path),
            &["rev-parse", "--verify", "HEAD^{commit}"],
            None,
            None,
        )
        .is_ok()
        {
            "HEAD".to_string()
        } else {
            let local_refs = collect_local_refs(mirror_path)?;
            match local_refs.keys().find(|r| r.starts_with("refs/heads/")) {
                Some(first_branch) => first_branch.clone(),
                None => return Ok(()), // Empty repository with no commits yet.
            }
        };

        let temp_index = staging_dir
            .parent()
            .unwrap_or(staging_dir)
            .join(format!(".backfox-index-{}", uuid::Uuid::new_v4()));

        let mut cmd = Command::new("git");
        cmd.arg("--git-dir")
            .arg(mirror_path)
            .arg("--work-tree")
            .arg(staging_dir)
            .args(["checkout", "--force", &target_ref, "--", "."])
            .env("GIT_INDEX_FILE", &temp_index)
            .env("GIT_TERMINAL_PROMPT", "0");

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }

        let output = cmd.output().map_err(|e| {
            BackFoxError::git(
                format!("Unable to execute `git checkout` for source export: {e}"),
                Some("Ensure Git is installed and accessible on PATH."),
            )
        });
        let _ = fs::remove_file(&temp_index);

        let output = output?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(BackFoxError::git(
                if stderr.is_empty() {
                    format!(
                        "Failed to export source tree from mirror (exit {})",
                        output.status
                    )
                } else {
                    stderr
                },
                None::<String>,
            ));
        }
        Ok(())
    }

    /// Perform an incremental mirror backup of `repo` into the local bare mirror cache,
    /// push all branches (`refs/heads/*`) and tags (`refs/tags/*`) to `target_url`,
    /// and optionally verify every ref SHA against `git ls-remote`.
    #[allow(clippy::too_many_arguments)]
    pub fn backup_to_remote<F>(
        &self,
        repo: &Repository,
        target_url: &str,
        gitlab_token: Option<&str>,
        source_auth: &SourceAuth,
        rate_limit: &RateLimitConfig,
        verify_after_push: bool,
        cancel: Option<&AtomicBool>,
        mut on_stage: F,
    ) -> Result<MirrorBackupOutcome>
    where
        F: FnMut(&str, f32),
    {
        let (mirror_path, is_existing_mirror) =
            self.ensure_mirror_synced(repo, source_auth, rate_limit, cancel, |s, p| {
                on_stage(s, p)
            })?;

        let local_refs = collect_local_refs(&mirror_path)?;
        let branches_mirrored = local_refs
            .keys()
            .filter(|r| r.starts_with("refs/heads/"))
            .count();
        let tags_mirrored = local_refs
            .keys()
            .filter(|r| r.starts_with("refs/tags/"))
            .count();

        let target_url = normalize_git_endpoint(target_url);
        let target_url = target_url.as_str();
        let auth = build_http_auth_env(target_url, gitlab_token);

        // Pre-check remote refs via `git ls-remote`: if every branch & tag SHA matches exactly
        // (and there are no extra stale refs on remote needing `--prune`), skip `git push` and
        // reuse this check as the verification result.
        on_stage("Checking if remote mirror is up to date…", 0.48);
        if let Ok(remote_output) = run_git_with_retry(
            None,
            &["ls-remote", "--heads", "--tags", target_url],
            auth.as_ref(),
            gitlab_token,
            rate_limit,
            cancel,
            |msg| on_stage(msg, 0.48),
        ) {
            let remote_refs = parse_ls_remote(&remote_output);
            if local_refs == remote_refs {
                let verification = VerificationResult {
                    verified_at: Utc::now(),
                    verified: true,
                    local_refs: local_refs.len(),
                    remote_refs: remote_refs.len(),
                    matched_refs: local_refs.len(),
                    mismatched_refs: Vec::new(),
                    missing_remote_refs: Vec::new(),
                };
                let mirror_size_bytes = dir_size_bytes(&mirror_path);
                on_stage("Remote mirror already up to date", 1.0);
                return Ok(MirrorBackupOutcome {
                    mirror_path,
                    incremental: is_existing_mirror,
                    up_to_date: true,
                    branches_mirrored,
                    tags_mirrored,
                    mirror_size_bytes,
                    verification: Some(verification),
                });
            }
        }

        check_cancelled(cancel)?;

        on_stage(
            &format!(
                "Pushing {} branch(es) and {} tag(s) to target…",
                branches_mirrored, tags_mirrored
            ),
            0.58,
        );

        if !local_refs.is_empty() {
            // Explicitly push heads & tags rather than raw `--mirror` because GitLab rejects
            // read-only internal refs such as `refs/pull/*` or `refs/merge-requests/*`.
            run_git_with_retry(
                Some(&mirror_path),
                &[
                    "push",
                    "--prune",
                    "--quiet",
                    target_url,
                    "+refs/heads/*:refs/heads/*",
                    "+refs/tags/*:refs/tags/*",
                ],
                auth.as_ref(),
                gitlab_token,
                rate_limit,
                cancel,
                |msg| on_stage(msg, 0.58),
            )?;
        }

        check_cancelled(cancel)?;

        let verification = if verify_after_push {
            on_stage("Verifying remote branch & tag checksums…", 0.85);
            let res = self.verify_mirror_path(&mirror_path, target_url, gitlab_token)?;
            if !res.verified {
                return Err(BackFoxError::VerificationFailed(format!(
                    "{} mismatched ref(s), {} missing ref(s) on remote",
                    res.mismatched_refs.len(),
                    res.missing_remote_refs.len()
                )));
            }
            Some(res)
        } else {
            None
        };

        let mirror_size_bytes = dir_size_bytes(&mirror_path);
        on_stage("Mirror backup complete", 1.0);

        Ok(MirrorBackupOutcome {
            mirror_path,
            incremental: is_existing_mirror,
            up_to_date: false,
            branches_mirrored,
            tags_mirrored,
            mirror_size_bytes,
            verification,
        })
    }

    /// Verify that all local branches & tags in the mirror (or source repo) match `target_url` SHA-for-SHA.
    pub fn verify_repository(
        &self,
        repo: &Repository,
        target_url: &str,
        gitlab_token: Option<&str>,
    ) -> Result<VerificationResult> {
        let mirror_path = self.mirror_path_for(repo);
        let ref_source = if mirror_path.join("HEAD").is_file() {
            mirror_path
        } else if !repo.local_path.as_os_str().is_empty() && repo.local_path.exists() {
            repo.local_path.clone()
        } else {
            return Err(BackFoxError::VerificationFailed(
                "No local repository or mirror cache exists to verify against".to_string(),
            ));
        };

        self.verify_mirror_path(&ref_source, target_url, gitlab_token)
    }

    fn verify_mirror_path(
        &self,
        local_repo: &Path,
        target_url: &str,
        gitlab_token: Option<&str>,
    ) -> Result<VerificationResult> {
        let target_url = normalize_git_endpoint(target_url);
        let target_url = target_url.as_str();
        let local_refs = collect_local_refs(local_repo)?;
        let auth = build_http_auth_env(target_url, gitlab_token);
        let remote_output = run_git(
            None,
            &["ls-remote", "--heads", "--tags", target_url],
            auth.as_ref(),
            gitlab_token,
        )?;
        let remote_refs = parse_ls_remote(&remote_output);

        let mut matched_refs = 0usize;
        let mut mismatched_refs = Vec::new();
        let mut missing_remote_refs = Vec::new();

        for (ref_name, local_sha) in &local_refs {
            match remote_refs.get(ref_name) {
                Some(remote_sha) if remote_sha == local_sha => matched_refs += 1,
                Some(_) => mismatched_refs.push(ref_name.clone()),
                None => missing_remote_refs.push(ref_name.clone()),
            }
        }

        let verified = mismatched_refs.is_empty() && missing_remote_refs.is_empty();
        Ok(VerificationResult {
            verified_at: Utc::now(),
            verified,
            local_refs: local_refs.len(),
            remote_refs: remote_refs.len(),
            matched_refs,
            mismatched_refs,
            missing_remote_refs,
        })
    }
}

/// Convert an absolute filesystem path (including Windows `\\?\C:\...` verbatim paths)
/// into a `file://` URL so Git never misinterprets drive letters or UNC prefixes as SSH hosts.
fn local_path_to_git_url(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let cleaned = if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{stripped}")
    } else if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        raw.into_owned()
    };
    url::Url::from_file_path(&cleaned)
        .map(|u| u.to_string())
        .unwrap_or(cleaned)
}

fn normalize_git_endpoint(endpoint: &str) -> String {
    if endpoint.contains("://") {
        return endpoint.to_string();
    }
    let path = Path::new(endpoint);
    if path.is_absolute() || endpoint.starts_with(r"\\?\") {
        return local_path_to_git_url(path);
    }
    endpoint.to_string()
}

fn resolve_backup_source(repo: &Repository) -> Result<String> {
    if !repo.local_path.as_os_str().is_empty() && repo.local_path.exists() {
        return Ok(local_path_to_git_url(&repo.local_path));
    }
    if let Some(remote) = repo.source_remote_url.as_deref()
        && !remote.trim().is_empty()
    {
        return Ok(remote.to_string());
    }
    Err(BackFoxError::git(
        format!(
            "Repository '{}' has neither an accessible local path nor a source remote URL",
            repo.name
        ),
        Some("Verify the repository path on disk or configure a valid source remote URL."),
    ))
}

fn collect_local_refs(repo_path: &Path) -> Result<BTreeMap<String, String>> {
    let output = run_git(
        Some(repo_path),
        &[
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ],
        None,
        None,
    )?;

    let mut refs = BTreeMap::new();
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some(ref_name)) = (parts.next(), parts.next()) {
            refs.insert(ref_name.to_string(), sha.to_string());
        }
    }
    Ok(refs)
}

fn parse_ls_remote(output: &str) -> BTreeMap<String, String> {
    let mut refs = BTreeMap::new();
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(sha), Some(ref_name)) = (parts.next(), parts.next()) {
            // Skip peeled annotated tag entries (`^{}`); we compare the tag ref itself.
            if ref_name.ends_with("^{}") {
                continue;
            }
            if ref_name.starts_with("refs/heads/") || ref_name.starts_with("refs/tags/") {
                refs.insert(ref_name.to_string(), sha.to_string());
            }
        }
    }
    refs
}

struct GitAuthEnv {
    config_key: String,
    config_value: String,
    encoded_secret: String,
}

/// Build scoped `GIT_CONFIG_COUNT` HTTP Basic Auth env vars for GitLab PAT without
/// ever exposing the token in command-line arguments or `.git/config`.
fn build_http_auth_env(target_url: &str, token: Option<&str>) -> Option<GitAuthEnv> {
    build_http_auth_env_with_user(target_url, "oauth2", token)
}

fn build_http_auth_env_with_user(
    target_url: &str,
    username: &str,
    token: Option<&str>,
) -> Option<GitAuthEnv> {
    let token = token?.trim();
    if token.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(target_url).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    let origin = match parsed.port() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };

    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{token}"));
    Some(GitAuthEnv {
        config_key: format!("http.{origin}.extraHeader"),
        config_value: format!("Authorization: Basic {encoded}"),
        encoded_secret: encoded,
    })
}

fn run_git_with_retry<F>(
    cwd: Option<&Path>,
    args: &[&str],
    auth: Option<&GitAuthEnv>,
    raw_token: Option<&str>,
    rate_limit: &RateLimitConfig,
    cancel: Option<&AtomicBool>,
    mut on_wait: F,
) -> Result<String>
where
    F: FnMut(&str),
{
    let max_attempts = if rate_limit.retries_enabled() {
        rate_limit.max_retries + 1
    } else {
        1
    };
    let delay = rate_limit.effective_retry_secs();

    for attempt in 1..=max_attempts {
        match run_git(cwd, args, auth, raw_token) {
            Ok(out) => return Ok(out),
            Err(err) => {
                if attempt < max_attempts && is_rate_limit_message(&err.to_string()) {
                    sleep_cancellable(delay, cancel, |rem| {
                        on_wait(&format!(
                            "Rate-limited — retrying in {rem}s (attempt {}/{max_attempts})…",
                            attempt + 1
                        ));
                    })?;
                    continue;
                }
                return Err(err);
            }
        }
    }
    unreachable!()
}

fn run_git(
    cwd: Option<&Path>,
    args: &[&str],
    auth: Option<&GitAuthEnv>,
    raw_token: Option<&str>,
) -> Result<String> {
    let mut cmd = Command::new("git");
    if let Some(dir) = cwd {
        cmd.arg("-C").arg(dir);
    }
    cmd.args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");

    if let Some(auth_env) = auth {
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", &auth_env.config_key)
            .env("GIT_CONFIG_VALUE_0", &auth_env.config_value);
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    let output = cmd.output().map_err(|e| {
        BackFoxError::git(
            format!("Unable to execute `git`: {e}"),
            Some("Ensure Git (>= 2.31) is installed and available on PATH."),
        )
    })?;

    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    let stderr_raw = String::from_utf8_lossy(&output.stderr);
    let mut secrets: Vec<&str> = Vec::new();
    if let Some(t) = raw_token {
        secrets.push(t);
    }
    if let Some(a) = auth {
        secrets.push(&a.encoded_secret);
    }
    let clean_err = scrub_secrets(stderr_raw.trim(), &secrets);

    let hint = if clean_err.contains("Authentication failed") || clean_err.contains("403") {
        Some(
            "Check that your GitLab Personal Access Token has `api` and `write_repository` scopes.",
        )
    } else if clean_err.contains("pre-receive hook declined")
        || clean_err.contains("protected branch")
    {
        Some("Your GitLab target project has a protected branch blocking force mirror updates.")
    } else if clean_err.contains("Could not resolve host") {
        Some("Check network connectivity and the self-hosted GitLab URL in Settings.")
    } else {
        None
    };

    Err(BackFoxError::git(
        if clean_err.is_empty() {
            format!(
                "git {} exited with status {}",
                args.first().copied().unwrap_or(""),
                output.status
            )
        } else {
            clean_err
        },
        hint,
    ))
}

fn dir_size_bytes(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn check_cancelled(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        Err(BackFoxError::Cancelled)
    } else {
        Ok(())
    }
}
