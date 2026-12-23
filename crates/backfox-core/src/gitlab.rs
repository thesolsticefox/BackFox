use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{BackFoxError, Result, scrub_secrets};
use crate::model::Repository;

#[derive(Debug, Clone, Deserialize)]
pub struct GitLabUser {
    pub id: u64,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct GitHubUserInfo {
    pub login: String,
    pub name: Option<String>,
    pub rate_limit_remaining: Option<u32>,
    pub rate_limit_total: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct GitHubUserPayload {
    login: String,
    #[serde(default)]
    name: Option<String>,
}

/// Verify a GitHub Personal Access Token and read its API rate limit quota.
pub fn test_github_token(token: &str) -> Result<GitHubUserInfo> {
    let token = token.trim();
    if token.is_empty() {
        return Err(BackFoxError::Credential(
            "GitHub Personal Access Token is missing. Save it in Settings.".to_string(),
        ));
    }

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let mut resp = agent
        .get("https://api.github.com/user")
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "BackFox")
        .call()
        .map_err(|e| {
            BackFoxError::gitlab(
                0,
                scrub_secrets(&format!("Failed to reach GitHub API: {e}"), &[token]),
                Some("Check your network connection."),
            )
        })?;

    let status = resp.status().as_u16();
    let remaining = resp
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u32>().ok());
    let total = resp
        .headers()
        .get("x-ratelimit-limit")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u32>().ok());

    if status != 200 {
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        let hint = match status {
            401 => Some("Verify that the GitHub PAT is valid and has not expired."),
            403 => Some("Token lacks required permissions or is currently rate-limited."),
            _ => None,
        };
        return Err(BackFoxError::gitlab(
            status,
            scrub_secrets(
                &format!(
                    "GitHub API HTTP {status}: {}",
                    body.chars().take(240).collect::<String>()
                ),
                &[token],
            ),
            hint,
        ));
    }

    let user = resp
        .body_mut()
        .read_json::<GitHubUserPayload>()
        .map_err(|e| {
            BackFoxError::gitlab(
                200,
                format!("Unexpected GitHub user response: {e}"),
                None::<String>,
            )
        })?;

    Ok(GitHubUserInfo {
        login: user.login,
        name: user.name,
        rate_limit_remaining: remaining,
        rate_limit_total: total,
    })
}

/// Verify a GitLab.com source Personal Access Token (`read_repository` / `read_api`).
pub fn test_gitlab_source_token(token: &str) -> Result<GitLabUser> {
    GitLabClient::new("https://gitlab.com", token)?.test_connection()
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitLabNamespace {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub full_path: String,
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitLabProject {
    pub id: u64,
    pub name: String,
    pub path_with_namespace: String,
    pub http_url_to_repo: String,
    pub web_url: String,
}

#[derive(Debug, Serialize)]
struct CreateProjectPayload<'a> {
    name: &'a str,
    path: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    namespace_id: Option<u64>,
    visibility: &'a str,
    description: &'a str,
    initialize_with_readme: bool,
}

/// Lightweight REST API v4 client for a configurable self-hosted GitLab instance.
#[derive(Debug, Clone)]
pub struct GitLabClient {
    base_url: String,
    token: String,
    agent: ureq::Agent,
}

impl GitLabClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err(BackFoxError::InvalidInput(
                "Self-hosted GitLab URL is not configured".to_string(),
            ));
        }
        let parsed = url::Url::parse(&base_url).map_err(|e| {
            BackFoxError::InvalidInput(format!("Invalid GitLab instance URL '{base_url}': {e}"))
        })?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(BackFoxError::InvalidInput(
                "GitLab URL must start with http:// or https://".to_string(),
            ));
        }
        let token = token.into().trim().to_string();
        if token.is_empty() {
            return Err(BackFoxError::Credential(
                "GitLab Personal Access Token is missing. Save it in Settings.".to_string(),
            ));
        }

        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build();

        Ok(Self {
            base_url,
            token,
            agent: ureq::Agent::new_with_config(config),
        })
    }

    pub fn test_connection(&self) -> Result<GitLabUser> {
        let url = format!("{}/api/v4/user", self.base_url);
        let mut resp = self
            .agent
            .get(&url)
            .header("PRIVATE-TOKEN", &self.token)
            .call()
            .map_err(|e| self.map_transport_error(e))?;

        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(self.map_http_error(status, &body));
        }

        resp.body_mut().read_json::<GitLabUser>().map_err(|e| {
            BackFoxError::gitlab(
                200,
                format!("Unexpected user response: {e}"),
                None::<String>,
            )
        })
    }

    pub fn resolve_namespace(&self, namespace_path: &str) -> Result<Option<GitLabNamespace>> {
        let trimmed = namespace_path.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(None);
        }
        let encoded = percent_encode_segment(trimmed);
        let url = format!("{}/api/v4/namespaces/{encoded}", self.base_url);
        let mut resp = self
            .agent
            .get(&url)
            .header("PRIVATE-TOKEN", &self.token)
            .call()
            .map_err(|e| self.map_transport_error(e))?;

        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status != 200 {
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(self.map_http_error(status, &body));
        }
        let ns = resp
            .body_mut()
            .read_json::<GitLabNamespace>()
            .map_err(|e| {
                BackFoxError::gitlab(200, format!("Invalid namespace JSON: {e}"), None::<String>)
            })?;
        Ok(Some(ns))
    }

    /// Look up an existing GitLab project or create it automatically under the configured namespace.
    pub fn ensure_project(
        &self,
        repo: &Repository,
        namespace: &str,
        visibility: &str,
        auto_create: bool,
    ) -> Result<GitLabProject> {
        let slug = repo.gitlab_slug();
        let target_path = if let Some(explicit) = repo.gitlab_project_path.as_deref() {
            if !explicit.trim().is_empty() {
                explicit.trim().trim_matches('/').to_string()
            } else {
                compose_project_path(namespace, &slug)
            }
        } else {
            compose_project_path(namespace, &slug)
        };

        if let Some(existing) = self.get_project(&target_path)? {
            return Ok(existing);
        }

        if !auto_create {
            return Err(BackFoxError::gitlab(
                404,
                format!(
                    "GitLab project '{target_path}' does not exist and auto-creation is disabled"
                ),
                Some(
                    "Enable 'Auto-create projects' in Settings or create the repository on GitLab.",
                ),
            ));
        }

        let ns_id = if !namespace.trim().is_empty() {
            self.resolve_namespace(namespace)?.map(|n| n.id)
        } else {
            None
        };

        let url = format!("{}/api/v4/projects", self.base_url);
        let payload = CreateProjectPayload {
            name: &repo.name,
            path: &slug,
            namespace_id: ns_id,
            visibility: if visibility.is_empty() {
                "private"
            } else {
                visibility
            },
            description: "Automated Git repository backup managed by BackFox",
            initialize_with_readme: false,
        };

        let mut resp = self
            .agent
            .post(&url)
            .header("PRIVATE-TOKEN", &self.token)
            .send_json(&payload)
            .map_err(|e| self.map_transport_error(e))?;

        let status = resp.status().as_u16();
        if status != 200 && status != 201 {
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(self.map_http_error(status, &body));
        }

        resp.body_mut().read_json::<GitLabProject>().map_err(|e| {
            BackFoxError::gitlab(
                status,
                format!("Invalid created project JSON: {e}"),
                None::<String>,
            )
        })
    }

    pub fn get_project(&self, path_with_namespace: &str) -> Result<Option<GitLabProject>> {
        let encoded = percent_encode_segment(path_with_namespace);
        let url = format!("{}/api/v4/projects/{encoded}", self.base_url);
        let mut resp = self
            .agent
            .get(&url)
            .header("PRIVATE-TOKEN", &self.token)
            .call()
            .map_err(|e| self.map_transport_error(e))?;

        let status = resp.status().as_u16();
        if status == 404 {
            return Ok(None);
        }
        if status != 200 {
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(self.map_http_error(status, &body));
        }

        let project = resp.body_mut().read_json::<GitLabProject>().map_err(|e| {
            BackFoxError::gitlab(200, format!("Invalid project JSON: {e}"), None::<String>)
        })?;
        Ok(Some(project))
    }

    fn map_transport_error(&self, err: ureq::Error) -> BackFoxError {
        let msg = scrub_secrets(&err.to_string(), &[&self.token]);
        BackFoxError::gitlab(
            0,
            format!("Unable to reach GitLab at {}: {msg}", self.base_url),
            Some("Verify the self-hosted GitLab URL, TLS certificate, and network reachability."),
        )
    }

    fn map_http_error(&self, status: u16, body: &str) -> BackFoxError {
        let clean_body = scrub_secrets(body.trim(), &[&self.token]);
        let snippet: String = clean_body.chars().take(240).collect();
        let hint = match status {
            401 => Some("Token rejected. Check your GitLab Personal Access Token in Settings."),
            403 => Some("Token lacks permission. Grant `api` and `write_repository` scopes."),
            404 => Some("Verify the GitLab instance URL and target namespace/group path."),
            _ => None,
        };
        BackFoxError::gitlab(
            status,
            if snippet.is_empty() {
                format!("HTTP {status}")
            } else {
                snippet
            },
            hint,
        )
    }
}

fn compose_project_path(namespace: &str, slug: &str) -> String {
    let ns = namespace.trim().trim_matches('/');
    if ns.is_empty() {
        slug.to_string()
    } else {
        format!("{ns}/{slug}")
    }
}

fn percent_encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "%{b:02X}");
            }
        }
    }
    out
}
