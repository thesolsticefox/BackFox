use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use chrono::Utc;
use ignore::WalkBuilder;
use serde::Deserialize;

use crate::config::{RateLimitConfig, SecurityConfig, is_rate_limit_message, sleep_cancellable};
use crate::error::{BackFoxError, Result, scrub_secrets};
use crate::model::{ScannerRunDetail, SecurityFinding, SecurityReport, SecuritySeverity};

#[derive(Debug, Clone)]
pub struct ScannerToolInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub available: bool,
    pub version: Option<String>,
    pub description: &'static str,
    pub privacy_note: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct ScannerOutput {
    pub findings: Vec<SecurityFinding>,
    pub network_used: bool,
    pub files_inspected: usize,
    pub status_note: Option<String>,
    pub reported_score: Option<u8>,
}

pub enum ScanOutcome {
    Completed(ScannerOutput),
    Skipped(String),
    RateLimited(String),
}

pub struct ScanContext<'a> {
    pub remote_url: Option<&'a str>,
    pub github_token: Option<&'a str>,
    pub rate_limit: &'a RateLimitConfig,
}

pub trait SecurityScanner: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn detect(&self) -> ScannerToolInfo;
    fn scan(
        &self,
        repo_path: &Path,
        ctx: &ScanContext<'_>,
        config: &SecurityConfig,
        cancel: Option<&AtomicBool>,
        on_status: &mut dyn FnMut(&str),
    ) -> Result<ScanOutcome>;
}

/// Modular security scanning coordinator.
///
/// Privacy guarantees:
/// - Never uploads local repository source code to any third-party service.
/// - Never performs outbound network lookups unless `config.allow_network_queries` is enabled.
/// - Combines Trivy, scanrepo.dev (public GitHub/Bitbucket malware scanner), and offline heuristics.
pub struct SecurityOrchestrator {
    scanners: Vec<Box<dyn SecurityScanner>>,
}

impl Default for SecurityOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl SecurityOrchestrator {
    pub fn new() -> Self {
        Self {
            scanners: vec![
                Box::new(TrivyScanner),
                Box::new(ScanRepoScanner),
                Box::new(LocalHeuristicScanner),
            ],
        }
    }

    pub fn detect_tools(&self) -> Vec<ScannerToolInfo> {
        self.scanners.iter().map(|s| s.detect()).collect()
    }

    pub fn scan_repository<F>(
        &self,
        repo_path: &Path,
        ctx: &ScanContext<'_>,
        config: &SecurityConfig,
        cancel: Option<&AtomicBool>,
        mut on_stage: F,
    ) -> Result<SecurityReport>
    where
        F: FnMut(&str, f32),
    {
        if !config.enabled {
            return Err(BackFoxError::Security(
                "Security scanning is disabled in Settings.".to_string(),
            ));
        }
        if !repo_path.is_dir() {
            return Err(BackFoxError::Security(format!(
                "Repository path '{}' is not available locally for scanning.",
                repo_path.display()
            )));
        }

        let scan_started = Instant::now();
        let mut scanners_used = Vec::new();
        let mut skipped_scanners = Vec::new();
        let mut scanner_details = Vec::new();
        let mut findings = Vec::new();
        let mut unscored_findings = Vec::new();
        let mut network_used = false;
        let mut files_scanned = 0usize;
        let mut reported_score_sum = 0u32;
        let mut fatal_errors: Vec<String> = Vec::new();

        let total = self.scanners.len().max(1);
        for (idx, scanner) in self.scanners.iter().enumerate() {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(BackFoxError::Cancelled);
            }

            let enabled = match scanner.id() {
                "trivy" => config.enable_trivy,
                "scanrepo" => config.enable_scanrepo,
                "local-heuristics" => config.enable_local_heuristics,
                _ => true,
            };

            if !enabled {
                skipped_scanners.push(format!("{} (disabled)", scanner.name()));
                scanner_details.push(ScannerRunDetail {
                    scanner: scanner.name().to_string(),
                    ran: false,
                    status_note: "disabled".to_string(),
                    findings_count: 0,
                    files_inspected: 0,
                    duration_ms: 0,
                });
                continue;
            }

            let progress = (idx as f32 + 0.2) / total as f32;
            on_stage(&format!("Running {}…", scanner.name()), progress);

            let t0 = Instant::now();
            let mut status_cb = |msg: &str| on_stage(msg, progress);
            match scanner.scan(repo_path, ctx, config, cancel, &mut status_cb) {
                Ok(ScanOutcome::Completed(output)) => {
                    let elapsed = t0.elapsed().as_millis() as u64;
                    let findings_count = output.findings.len();
                    let note = output.status_note.unwrap_or_else(|| {
                        if output.files_inspected > 0 {
                            format!(
                                "{} files · {} findings",
                                output.files_inspected, findings_count
                            )
                        } else {
                            format!("{} findings", findings_count)
                        }
                    });
                    scanners_used.push(scanner.name().to_string());
                    network_used |= output.network_used;
                    files_scanned = files_scanned.max(output.files_inspected);
                    if let Some(score) = output.reported_score {
                        // Trust the scanner's own calibrated score instead of re-summing its
                        // raw findings with flat severity weights.
                        reported_score_sum =
                            reported_score_sum.saturating_add(u32::from(score.min(100)));
                    } else {
                        unscored_findings.extend(output.findings.iter().cloned());
                    }
                    scanner_details.push(ScannerRunDetail {
                        scanner: scanner.name().to_string(),
                        ran: true,
                        status_note: note,
                        findings_count,
                        files_inspected: output.files_inspected,
                        duration_ms: elapsed,
                    });
                    findings.extend(output.findings);
                }
                Ok(ScanOutcome::Skipped(reason)) => {
                    skipped_scanners.push(format!("{} ({reason})", scanner.name()));
                    scanner_details.push(ScannerRunDetail {
                        scanner: scanner.name().to_string(),
                        ran: false,
                        status_note: reason,
                        findings_count: 0,
                        files_inspected: 0,
                        duration_ms: 0,
                    });
                }
                Ok(ScanOutcome::RateLimited(reason)) => {
                    let elapsed = t0.elapsed().as_millis() as u64;
                    skipped_scanners.push(format!("{} ({reason})", scanner.name()));
                    scanner_details.push(ScannerRunDetail {
                        scanner: scanner.name().to_string(),
                        ran: false,
                        status_note: reason.clone(),
                        findings_count: 0,
                        files_inspected: 0,
                        duration_ms: elapsed,
                    });
                    fatal_errors.push(format!("{}: {reason}", scanner.name()));
                }
                Err(BackFoxError::Cancelled) => return Err(BackFoxError::Cancelled),
                Err(err) => {
                    // Never discard healthy scanners' findings if one external tool errors.
                    let elapsed = t0.elapsed().as_millis() as u64;
                    let short_err = err
                        .to_string()
                        .lines()
                        .next()
                        .unwrap_or("scan error")
                        .chars()
                        .take(100)
                        .collect::<String>();
                    skipped_scanners.push(format!("{} ({short_err})", scanner.name()));
                    scanner_details.push(ScannerRunDetail {
                        scanner: scanner.name().to_string(),
                        ran: false,
                        status_note: short_err,
                        findings_count: 0,
                        files_inspected: 0,
                        duration_ms: elapsed,
                    });
                    fatal_errors.push(format!("{}: {err}", scanner.name()));
                }
            }
        }

        // Only fail the job if zero scanners produced a result and at least one errored.
        if scanners_used.is_empty() && !fatal_errors.is_empty() {
            return Err(BackFoxError::Security(fatal_errors.join(" | ")));
        }

        // Highest severity first.
        findings.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.id.cmp(&b.id)));
        let unscored_score = u32::from(SecurityReport::compute_risk_score(&unscored_findings));
        let risk_score = reported_score_sum.saturating_add(unscored_score).min(100) as u8;
        let duration_ms = scan_started.elapsed().as_millis() as u64;
        on_stage("Security scan complete", 1.0);

        Ok(SecurityReport {
            scanned_at: Utc::now(),
            scanners_used,
            skipped_scanners,
            findings,
            risk_score,
            network_used,
            source_uploaded: false,
            files_scanned,
            duration_ms,
            scanner_details,
        })
    }
}

// ---------------------------------------------------------------------------
// 1. Trivy CLI Scanner (vulnerabilities & secrets, local DB / offline-safe)
// ---------------------------------------------------------------------------

pub struct TrivyScanner;

#[derive(Debug, Deserialize)]
struct TrivyReport {
    #[serde(rename = "Results", default)]
    results: Vec<TrivyResult>,
}

#[derive(Debug, Deserialize)]
struct TrivyResult {
    #[serde(rename = "Target", default)]
    target: String,
    #[serde(rename = "Vulnerabilities", default)]
    vulnerabilities: Option<Vec<TrivyVuln>>,
    #[serde(rename = "Secrets", default)]
    secrets: Option<Vec<TrivySecret>>,
}

#[derive(Debug, Deserialize)]
struct TrivyVuln {
    #[serde(rename = "VulnerabilityID", default)]
    id: String,
    #[serde(rename = "PkgName", default)]
    pkg_name: String,
    #[serde(rename = "InstalledVersion", default)]
    installed_version: String,
    #[serde(rename = "FixedVersion", default)]
    fixed_version: Option<String>,
    #[serde(rename = "Severity", default)]
    severity: String,
    #[serde(rename = "Title", default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TrivySecret {
    #[serde(rename = "RuleID", default)]
    rule_id: String,
    #[serde(rename = "Title", default)]
    title: String,
    #[serde(rename = "Severity", default)]
    severity: String,
}

impl SecurityScanner for TrivyScanner {
    fn id(&self) -> &'static str {
        "trivy"
    }

    fn name(&self) -> &'static str {
        "Trivy"
    }

    fn detect(&self) -> ScannerToolInfo {
        let version = probe_cli_version("trivy", &["--version"]);
        ScannerToolInfo {
            id: self.id(),
            name: self.name(),
            available: version.is_some(),
            version,
            description: "Local dependency CVE and secret scanner.",
            privacy_note: "Runs locally with --offline-scan unless outbound lookups are enabled.",
        }
    }

    fn scan(
        &self,
        repo_path: &Path,
        _ctx: &ScanContext<'_>,
        config: &SecurityConfig,
        _cancel: Option<&AtomicBool>,
        _on_status: &mut dyn FnMut(&str),
    ) -> Result<ScanOutcome> {
        if !self.detect().available {
            return Ok(ScanOutcome::Skipped("not installed".to_string()));
        }

        let mut cmd = Command::new("trivy");
        cmd.args([
            "fs",
            "--format",
            "json",
            "--quiet",
            "--scanners",
            "vuln,secret",
        ]);
        if !config.allow_network_queries {
            cmd.args(["--offline-scan", "--skip-db-update"]);
        }
        cmd.arg(repo_path);
        hide_window_on_windows(&mut cmd);

        let output = cmd
            .output()
            .map_err(|e| BackFoxError::Security(format!("Failed to launch trivy: {e}")))?;

        if !output.status.success() && output.stdout.is_empty() {
            let err = String::from_utf8_lossy(&output.stderr);
            if !config.allow_network_queries && err.contains("offline") {
                return Ok(ScanOutcome::Skipped("no local DB cache".to_string()));
            }
            return Err(BackFoxError::Security(format!(
                "Trivy scan failed: {}",
                err.trim()
            )));
        }

        let parsed: TrivyReport = serde_json::from_slice(&output.stdout).map_err(|e| {
            BackFoxError::Security(format!("Failed to parse Trivy JSON output: {e}"))
        })?;

        let targets_count = parsed.results.len();
        let mut findings = Vec::new();
        for res in parsed.results {
            if let Some(vulns) = res.vulnerabilities {
                for v in vulns {
                    findings.push(SecurityFinding {
                        id: v.id,
                        scanner: "Trivy".to_string(),
                        severity: parse_severity(&v.severity),
                        title: v
                            .title
                            .unwrap_or_else(|| format!("Vulnerable package {}", v.pkg_name)),
                        target: format!("{} ({}@{})", res.target, v.pkg_name, v.installed_version),
                        description: format!(
                            "Detected in {} ({} {})",
                            res.target, v.pkg_name, v.installed_version
                        ),
                        remediation: v
                            .fixed_version
                            .filter(|s| !s.is_empty())
                            .map(|fix| format!("Upgrade {} to {}", v.pkg_name, fix)),
                    });
                }
            }
            if let Some(secrets) = res.secrets {
                for s in secrets {
                    findings.push(SecurityFinding {
                        id: s.rule_id,
                        scanner: "Trivy".to_string(),
                        severity: parse_severity(&s.severity),
                        title: s.title,
                        target: res.target.clone(),
                        description: "Potential hardcoded secret detected locally by Trivy."
                            .to_string(),
                        remediation: Some(
                            "Rotate the exposed credential and remove it from Git history."
                                .to_string(),
                        ),
                    });
                }
            }
        }

        let findings_len = findings.len();
        Ok(ScanOutcome::Completed(ScannerOutput {
            findings,
            network_used: config.allow_network_queries,
            files_inspected: targets_count,
            status_note: Some(format!(
                "{targets_count} target{} · {findings_len} finding{}",
                if targets_count == 1 { "" } else { "s" },
                if findings_len == 1 { "" } else { "s" }
            )),
            reported_score: None,
        }))
    }
}

// ---------------------------------------------------------------------------
// 2. scanrepo.dev CLI (public GitHub & Bitbucket malware/supply-chain scanner)
// ---------------------------------------------------------------------------

pub struct ScanRepoScanner;

#[derive(Debug, Deserialize)]
struct ScanRepoReport {
    #[serde(rename = "riskScore", default)]
    risk_score: Option<u8>,
    #[serde(rename = "riskLevel", default)]
    risk_level: Option<String>,
    #[serde(rename = "filesScanned", default)]
    files_scanned: Option<usize>,
    #[serde(default)]
    findings: Vec<ScanRepoFinding>,
}

#[derive(Debug, Deserialize)]
struct ScanRepoFinding {
    #[serde(rename = "ruleId", default)]
    rule_id: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(rename = "filePath", default)]
    file_path: String,
    #[serde(default)]
    line: Option<u32>,
}

/// Normalize a GitHub or Bitbucket remote URL into the `host/owner/repo` target accepted by
/// `scanrepo` (`https://`, `git@`, `ssh://`). Returns `None` for unsupported hosts/local paths.
pub fn normalize_scanrepo_target(remote_url: &str) -> Option<String> {
    let trimmed = remote_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }

    let host_and_path = if let Some(rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
    {
        rest.split_once('@').map(|(_, r)| r).unwrap_or(rest)
    } else if let Some(rest) = trimmed.strip_prefix("ssh://") {
        rest.split_once('@').map(|(_, r)| r).unwrap_or(rest)
    } else if let Some((left, path)) = trimmed.split_once(':') {
        let host = left.split_once('@').map(|(_, h)| h).unwrap_or(left);
        if host.contains('/') {
            return None;
        }
        return normalize_host_path(host, path);
    } else {
        trimmed
    };

    let (host, path) = host_and_path.split_once('/')?;
    normalize_host_path(host, path)
}

fn normalize_host_path(host: &str, path: &str) -> Option<String> {
    let host_lower = host.trim().to_lowercase();
    let canonical_host = match host_lower.as_str() {
        "github.com" | "www.github.com" => "github.com",
        "bitbucket.org" | "www.bitbucket.org" => "bitbucket.org",
        _ => return None,
    };

    let cleaned = path.trim_start_matches('/').trim_end_matches('/');
    let mut parts = cleaned.split('/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim().trim_end_matches(".git");
    if owner.is_empty() || repo.is_empty() {
        return None;
    }

    Some(format!("{canonical_host}/{owner}/{repo}"))
}

enum ScanRepoRunner {
    Direct(&'static str),
    Npx(&'static str),
}

fn detect_scanrepo_runner() -> Option<(ScanRepoRunner, String)> {
    #[cfg(target_os = "windows")]
    let direct_bins = ["scanrepo.cmd", "scanrepo.exe", "scanrepo"];
    #[cfg(not(target_os = "windows"))]
    let direct_bins = ["scanrepo"];

    for bin in direct_bins {
        if let Some(ver) = probe_cli_version(bin, &["--version"]) {
            return Some((ScanRepoRunner::Direct(bin), ver));
        }
    }

    #[cfg(target_os = "windows")]
    let npx_bins = ["npx.cmd", "npx.exe", "npx"];
    #[cfg(not(target_os = "windows"))]
    let npx_bins = ["npx"];

    for bin in npx_bins {
        if probe_cli_version(bin, &["--version"]).is_some() {
            return Some((ScanRepoRunner::Npx(bin), "via npx".to_string()));
        }
    }
    None
}

impl SecurityScanner for ScanRepoScanner {
    fn id(&self) -> &'static str {
        "scanrepo"
    }

    fn name(&self) -> &'static str {
        "ScanRepo"
    }

    fn detect(&self) -> ScannerToolInfo {
        let detected = detect_scanrepo_runner();
        ScannerToolInfo {
            id: self.id(),
            name: self.name(),
            available: detected.is_some(),
            version: detected.map(|(_, v)| v),
            description: "Malware, credential-stealer & supply-chain scanner for public GitHub/Bitbucket repos.",
            privacy_note: "Runs locally via scanrepo --no-publish (never uploads local files). Needs outbound consent.",
        }
    }

    fn scan(
        &self,
        _repo_path: &Path,
        ctx: &ScanContext<'_>,
        config: &SecurityConfig,
        cancel: Option<&AtomicBool>,
        on_status: &mut dyn FnMut(&str),
    ) -> Result<ScanOutcome> {
        let Some((runner, _)) = detect_scanrepo_runner() else {
            return Ok(ScanOutcome::Skipped(
                "install scanrepo or Node/npx".to_string(),
            ));
        };
        if !config.allow_network_queries {
            return Ok(ScanOutcome::Skipped(
                "requires outbound consent".to_string(),
            ));
        }
        let Some(target) = ctx.remote_url.and_then(normalize_scanrepo_target) else {
            return Ok(ScanOutcome::Skipped(
                "GitHub/Bitbucket URL only".to_string(),
            ));
        };

        let has_gh_token = ctx.github_token.is_some_and(|t| !t.trim().is_empty());
        let max_attempts = if ctx.rate_limit.retries_enabled() {
            ctx.rate_limit.max_retries + 1
        } else {
            1
        };
        let retry_delay = ctx.rate_limit.effective_retry_secs();

        let mut stdout_str = String::new();
        let mut stderr_str = String::new();
        let mut final_status = None;

        for attempt in 1..=max_attempts {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(BackFoxError::Cancelled);
            }

            // Node.js flushes `process.stdout.write` asynchronously on pipes, which causes `scanrepo`
            // (which calls `process.exit` immediately after writing large JSON) to truncate stdout at
            // ~64 KiB when piped. Redirecting stdout to a regular temp file forces synchronous writes
            // in Node.js so large JSON reports (400+ KiB) are always captured completely.
            let tmp_base = std::env::temp_dir();
            let run_uid = uuid::Uuid::new_v4();
            let stdout_path = tmp_base.join(format!("backfox-scanrepo-out-{run_uid}.json"));
            let stderr_path = tmp_base.join(format!("backfox-scanrepo-err-{run_uid}.log"));

            let stdout_file = File::create(&stdout_path)?;
            let stderr_file = File::create(&stderr_path)?;

            let mut cmd = match runner {
                ScanRepoRunner::Direct(bin) => {
                    let mut c = Command::new(bin);
                    c.args([&target, "--json", "--no-publish", "--no-color"]);
                    c
                }
                ScanRepoRunner::Npx(bin) => {
                    let mut c = Command::new(bin);
                    c.args([
                        "-y",
                        "scanrepo",
                        &target,
                        "--json",
                        "--no-publish",
                        "--no-color",
                    ]);
                    c
                }
            };
            // Pass GitHub PAT via env var (never argv) for 5,000 req/hr quota.
            if let Some(tok) = ctx.github_token.map(str::trim).filter(|t| !t.is_empty()) {
                cmd.env("GITHUB_TOKEN", tok);
            }
            cmd.stdout(Stdio::from(stdout_file))
                .stderr(Stdio::from(stderr_file));
            hide_window_on_windows(&mut cmd);

            let status_res = cmd.status();
            stdout_str = fs::read_to_string(&stdout_path).unwrap_or_default();
            stderr_str = fs::read_to_string(&stderr_path).unwrap_or_default();
            let _ = fs::remove_file(&stdout_path);
            let _ = fs::remove_file(&stderr_path);

            let status = status_res
                .map_err(|e| BackFoxError::Security(format!("Failed to launch scanrepo: {e}")))?;
            final_status = Some(status);

            if extract_json_object(&stdout_str).is_some() {
                break;
            }

            let combined = format!("{stderr_str}\n{stdout_str}");
            if is_rate_limit_message(&combined) {
                if attempt < max_attempts {
                    sleep_cancellable(retry_delay, cancel, |rem| {
                        on_status(&format!(
                            "ScanRepo rate-limited — retrying in {rem}s (attempt {}/{max_attempts})…",
                            attempt + 1
                        ));
                    })?;
                    on_status(&format!(
                        "Retrying ScanRepo (attempt {}/{max_attempts})…",
                        attempt + 1
                    ));
                    continue;
                }
                let hint = if has_gh_token {
                    "rate-limited (quota exhausted)".to_string()
                } else {
                    "rate-limited · add GitHub token in Settings".to_string()
                };
                return Ok(ScanOutcome::RateLimited(hint));
            }
            break;
        }

        let secrets: Vec<&str> = ctx
            .github_token
            .into_iter()
            .filter(|t| !t.trim().is_empty())
            .collect();

        // scanrepo exits 0 (safe), 1 (suspicious / error), 2 (dangerous), writing JSON to stdout.
        let json_slice = extract_json_object(&stdout_str).ok_or_else(|| {
            let stderr = scrub_secrets(stderr_str.trim(), &secrets);
            BackFoxError::Security(if stderr.is_empty() {
                format!("ScanRepo failed (exit {:?})", final_status)
            } else {
                format!("ScanRepo failed: {stderr}")
            })
        })?;

        let parsed: ScanRepoReport = serde_json::from_str(json_slice).map_err(|e| {
            BackFoxError::Security(format!("Failed to parse ScanRepo JSON output: {e}"))
        })?;

        let findings: Vec<SecurityFinding> = parsed
            .findings
            .into_iter()
            .map(|f| {
                let target_loc = match (f.file_path.is_empty(), f.line) {
                    (true, _) => target.clone(),
                    (false, Some(line)) => format!("{}:{line}", f.file_path),
                    (false, None) => f.file_path,
                };
                SecurityFinding {
                    id: if f.rule_id.is_empty() {
                        "SCANREPO".to_string()
                    } else {
                        f.rule_id
                    },
                    scanner: "ScanRepo".to_string(),
                    severity: parse_severity(&f.severity),
                    title: if f.title.is_empty() {
                        format!("Suspicious {} pattern", f.category)
                    } else {
                        f.title
                    },
                    target: target_loc,
                    description: f.description,
                    remediation: Some(format!(
                        "Inspect flagged file carefully. Full report: https://www.scanrepo.dev/?url=https://{target}"
                    )),
                }
            })
            .collect();

        let verdict = parsed.risk_level.unwrap_or_else(|| {
            if findings.is_empty() {
                "safe".into()
            } else {
                "flagged".into()
            }
        });
        let score_str = parsed
            .risk_score
            .map(|s| format!("score {s}/100 · "))
            .unwrap_or_default();
        let note = format!("{score_str}{verdict} · {} findings", findings.len());

        Ok(ScanOutcome::Completed(ScannerOutput {
            findings,
            network_used: true,
            files_inspected: parsed.files_scanned.unwrap_or(0),
            status_note: Some(note),
            reported_score: parsed.risk_score,
        }))
    }
}

fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    (end >= start).then_some(&s[start..=end])
}

// ---------------------------------------------------------------------------
// 3. Built-in Offline Local Heuristics (zero network, fast, lightweight)
// ---------------------------------------------------------------------------

pub struct LocalHeuristicScanner;

impl SecurityScanner for LocalHeuristicScanner {
    fn id(&self) -> &'static str {
        "local-heuristics"
    }

    fn name(&self) -> &'static str {
        "Local Heuristics"
    }

    fn detect(&self) -> ScannerToolInfo {
        ScannerToolInfo {
            id: self.id(),
            name: self.name(),
            available: true,
            version: Some("built-in".to_string()),
            description: "Fast offline scan for leaked private keys, tokens, and dropper scripts.",
            privacy_note: "100% offline. Never makes network requests.",
        }
    }

    fn scan(
        &self,
        repo_path: &Path,
        _ctx: &ScanContext<'_>,
        _config: &SecurityConfig,
        cancel: Option<&AtomicBool>,
        _on_status: &mut dyn FnMut(&str),
    ) -> Result<ScanOutcome> {
        let mut findings = Vec::new();
        let mut files_inspected = 0usize;
        let mut walker = WalkBuilder::new(repo_path);
        walker
            .hidden(false)
            .follow_links(false)
            .git_ignore(true)
            .max_depth(Some(8))
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !matches!(
                    name.as_ref(),
                    ".git" | "node_modules" | "target" | "dist" | "build" | ".venv" | "venv"
                )
            });

        for entry_res in walker.build() {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(BackFoxError::Cancelled);
            }
            let Ok(entry) = entry_res else {
                continue;
            };
            let path = entry.path();
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let Ok(meta) = fs::metadata(path) else {
                continue;
            };
            // Skip large/binary files to keep scan instantaneous and low-memory.
            if meta.len() == 0 || meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(bytes) = fs::read(path) else {
                continue;
            };
            // Quick binary check on first 512 bytes.
            if bytes.iter().take(512).any(|&b| b == 0) {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };

            let rel = path
                .strip_prefix(repo_path)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");

            files_inspected += 1;
            inspect_file_heuristics(&rel, text, &mut findings);
            if findings.len() >= 100 {
                break;
            }
        }

        let findings_len = findings.len();
        Ok(ScanOutcome::Completed(ScannerOutput {
            findings,
            network_used: false,
            files_inspected,
            status_note: Some(format!(
                "{files_inspected} file{} · {findings_len} finding{}",
                if files_inspected == 1 { "" } else { "s" },
                if findings_len == 1 { "" } else { "s" }
            )),
            reported_score: None,
        }))
    }
}

fn inspect_file_heuristics(rel_path: &str, text: &str, findings: &mut Vec<SecurityFinding>) {
    // 1. Private key headers
    if text.contains("-----BEGIN RSA PRIVATE KEY-----")
        || text.contains("-----BEGIN OPENSSH PRIVATE KEY-----")
        || text.contains("-----BEGIN EC PRIVATE KEY-----")
        || text.contains("-----BEGIN PRIVATE KEY-----")
    {
        findings.push(SecurityFinding {
            id: "BF-SEC-001".to_string(),
            scanner: "Local Heuristics".to_string(),
            severity: SecuritySeverity::Critical,
            title: "Private cryptographic key committed in repository".to_string(),
            target: rel_path.to_string(),
            description: "PEM private key header detected in repository file.".to_string(),
            remediation: Some(
                "Remove the private key, rewrite Git history if pushed, and rotate the key."
                    .to_string(),
            ),
        });
    }

    // 2. High-confidence token prefixes
    let token_rules = [
        ("ghp_", "GitHub Personal Access Token", 32),
        ("github_pat_", "GitHub Fine-Grained PAT", 20),
        ("glpat-", "GitLab Personal Access Token", 16),
        ("AKIA", "AWS Access Key ID", 16),
    ];
    for (prefix, label, min_tail) in token_rules {
        if contains_token_pattern(text, prefix, min_tail) {
            findings.push(SecurityFinding {
                id: "BF-SEC-002".to_string(),
                scanner: "Local Heuristics".to_string(),
                severity: SecuritySeverity::High,
                title: format!("Possible hardcoded {label}"),
                target: rel_path.to_string(),
                description: format!("Detected credential-like token starting with '{prefix}'."),
                remediation: Some(
                    "Move secrets to environment variables or OS keychain and revoke exposed tokens."
                        .to_string(),
                ),
            });
            break;
        }
    }

    // 3. Suspicious curl/wget piped straight to shell or obfuscated eval dropper patterns
    let lower = text.to_lowercase();
    let suspicious_pipe = (lower.contains("curl ") || lower.contains("wget "))
        && (lower.contains("| sh")
            || lower.contains("| bash")
            || lower.contains("|sh")
            || lower.contains("|bash"));
    if suspicious_pipe && is_script_or_manifest(rel_path) {
        findings.push(SecurityFinding {
            id: "BF-MAL-001".to_string(),
            scanner: "Local Heuristics".to_string(),
            severity: SecuritySeverity::High,
            title: "Remote script piped directly to shell".to_string(),
            target: rel_path.to_string(),
            description: "Found `curl`/`wget` piped into `sh`/`bash` inside a build/package script."
                .to_string(),
            remediation: Some(
                "Review the script URL and verify checksums instead of piping remote downloads to shell."
                    .to_string(),
            ),
        });
    }

    if lower.contains("base64 -d") && (lower.contains("| sh") || lower.contains("| bash")) {
        findings.push(SecurityFinding {
            id: "BF-MAL-002".to_string(),
            scanner: "Local Heuristics".to_string(),
            severity: SecuritySeverity::High,
            title: "Obfuscated base64 payload executed in shell".to_string(),
            target: rel_path.to_string(),
            description: "Detected base64-decoded content piped directly into a shell interpreter."
                .to_string(),
            remediation: Some(
                "Inspect the decoded payload immediately; this pattern is common in supply-chain malware."
                    .to_string(),
            ),
        });
    }
}

fn contains_token_pattern(text: &str, prefix: &str, min_tail_len: usize) -> bool {
    let mut start = 0;
    while let Some(pos) = text[start..].find(prefix) {
        let idx = start + pos + prefix.len();
        let after = &text[idx..];
        let token_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
            .count();
        if token_len >= min_tail_len {
            return true;
        }
        start = idx;
    }
    false
}

fn is_script_or_manifest(rel_path: &str) -> bool {
    let lower = rel_path.to_lowercase();
    lower.ends_with("package.json")
        || lower.ends_with(".sh")
        || lower.ends_with("makefile")
        || lower.ends_with("build.rs")
        || lower.ends_with("setup.py")
        || lower.ends_with("postinstall.js")
        || lower.ends_with("preinstall.js")
}

fn parse_severity(s: &str) -> SecuritySeverity {
    match s.trim().to_uppercase().as_str() {
        "CRITICAL" | "DANGEROUS" => SecuritySeverity::Critical,
        "HIGH" => SecuritySeverity::High,
        "MEDIUM" | "MODERATE" | "SUSPICIOUS" => SecuritySeverity::Medium,
        "LOW" => SecuritySeverity::Low,
        _ => SecuritySeverity::Info,
    }
}

fn probe_cli_version(binary: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.args(args);
    hide_window_on_windows(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .or_else(|| Some("installed".to_string()))
}

fn hide_window_on_windows(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

#[allow(dead_code)]
fn _keep_pathbuf(_: PathBuf) {}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingRateLimitScanner;

    impl SecurityScanner for FailingRateLimitScanner {
        fn id(&self) -> &'static str {
            "scanrepo"
        }
        fn name(&self) -> &'static str {
            "ScanRepo"
        }
        fn detect(&self) -> ScannerToolInfo {
            ScannerToolInfo {
                id: "scanrepo",
                name: "ScanRepo",
                available: true,
                version: Some("test".to_string()),
                description: "",
                privacy_note: "",
            }
        }
        fn scan(
            &self,
            _repo_path: &Path,
            _ctx: &ScanContext<'_>,
            _config: &SecurityConfig,
            _cancel: Option<&AtomicBool>,
            _on_status: &mut dyn FnMut(&str),
        ) -> Result<ScanOutcome> {
            Ok(ScanOutcome::RateLimited(
                "rate-limited · add GitHub token in Settings".to_string(),
            ))
        }
    }

    #[test]
    fn partial_report_preserves_healthy_scanners_when_one_is_rate_limited() {
        let tmp = std::env::temp_dir().join(format!("bf-partial-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("main.rs"), "fn main() {}\n").unwrap();

        let orch = SecurityOrchestrator {
            scanners: vec![
                Box::new(FailingRateLimitScanner),
                Box::new(LocalHeuristicScanner),
            ],
        };
        let cfg = SecurityConfig {
            enabled: true,
            enable_trivy: false,
            enable_scanrepo: true,
            enable_local_heuristics: true,
            allow_network_queries: true,
            allow_source_upload: false,
            scan_after_backup: false,
        };
        let rl = RateLimitConfig::default();
        let ctx = ScanContext {
            remote_url: Some("https://github.com/org/repo"),
            github_token: None,
            rate_limit: &rl,
        };

        let report = orch
            .scan_repository(&tmp, &ctx, &cfg, None, |_, _| {})
            .unwrap();
        let _ = fs::remove_dir_all(&tmp);

        assert_eq!(report.scanners_used, vec!["Local Heuristics".to_string()]);
        assert_eq!(report.files_scanned, 1);
        assert!(
            report
                .scanner_details
                .iter()
                .any(|d| d.scanner == "ScanRepo"
                    && !d.ran
                    && d.status_note.contains("rate-limited"))
        );
        assert!(
            report
                .scanner_details
                .iter()
                .any(|d| d.scanner == "Local Heuristics" && d.ran)
        );
    }
}
