use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackFoxError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Credential storage error: {0}")]
    Credential(String),

    #[error("Repository discovery error: {0}")]
    Discovery(String),

    #[error("Git operation failed: {message}")]
    Git {
        message: String,
        hint: Option<String>,
    },

    #[error("GitLab API error ({status}): {message}")]
    GitLab {
        status: u16,
        message: String,
        hint: Option<String>,
    },

    #[error("Backup verification failed: {0}")]
    VerificationFailed(String),

    #[error("Local backup error: {0}")]
    LocalBackup(String),

    #[error("Security scan error: {0}")]
    Security(String),

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("Operation cancelled")]
    Cancelled,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl BackFoxError {
    pub fn git(message: impl Into<String>, hint: Option<impl Into<String>>) -> Self {
        Self::Git {
            message: message.into(),
            hint: hint.map(Into::into),
        }
    }

    pub fn gitlab(
        status: u16,
        message: impl Into<String>,
        hint: Option<impl Into<String>>,
    ) -> Self {
        Self::GitLab {
            status,
            message: message.into(),
            hint: hint.map(Into::into),
        }
    }

    pub fn user_hint(&self) -> Option<&str> {
        match self {
            Self::Git { hint, .. } | Self::GitLab { hint, .. } => hint.as_deref(),
            Self::Credential(_) => {
                Some("Verify OS keychain access and save your GitLab token in Settings.")
            }
            Self::VerificationFailed(_) => {
                Some("Run backup again or inspect protected branch rules on your GitLab target.")
            }
            _ => None,
        }
    }
}

pub type Result<T, E = BackFoxError> = std::result::Result<T, E>;

/// Scrub sensitive strings (tokens, encoded basic auth headers) from any log or UI error output.
pub fn scrub_secrets(input: &str, secrets: &[&str]) -> String {
    let mut output = input.to_string();
    for secret in secrets {
        if !secret.is_empty() && secret.len() >= 4 {
            output = output.replace(secret, "[REDACTED]");
        }
    }
    output
}
