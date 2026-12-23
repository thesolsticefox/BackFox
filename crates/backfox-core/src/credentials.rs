use std::collections::HashMap;
use std::sync::RwLock;

use crate::error::{BackFoxError, Result};

const SERVICE_NAME: &str = "dev.backfox.app";

/// Native OS keychain account for optional GitHub PAT (ScanRepo + private/higher-limit GitHub fetches).
pub const GITHUB_CREDENTIAL_ACCOUNT: &str = "github-source-pat";
/// Native OS keychain account for optional GitLab.com PAT (private/higher-limit GitLab.com fetches).
pub const GITLAB_SOURCE_CREDENTIAL_ACCOUNT: &str = "gitlab-source-pat";

pub trait CredentialStore: Send + Sync {
    fn set_secret(&self, account: &str, secret: &str) -> Result<()>;
    fn get_secret(&self, account: &str) -> Result<Option<String>>;
    fn delete_secret(&self, account: &str) -> Result<()>;
    fn has_secret(&self, account: &str) -> bool {
        matches!(self.get_secret(account), Ok(Some(s)) if !s.is_empty())
    }
    fn backend_name(&self) -> &'static str;
}

/// Cross-platform native OS credential storage:
/// - macOS: Keychain Services
/// - Windows: Windows Credential Manager
/// - Linux: Secret Service (D-Bus)
#[derive(Debug, Default)]
pub struct OsKeyringStore;

impl OsKeyringStore {
    pub fn new() -> Self {
        Self
    }

    fn entry(account: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE_NAME, account)
            .map_err(|e| BackFoxError::Credential(format!("Failed to access OS keyring: {e}")))
    }
}

impl CredentialStore for OsKeyringStore {
    fn set_secret(&self, account: &str, secret: &str) -> Result<()> {
        let entry = Self::entry(account)?;
        entry.set_password(secret).map_err(|e| {
            BackFoxError::Credential(format!("Failed to store secret in OS keyring: {e}"))
        })
    }

    fn get_secret(&self, account: &str) -> Result<Option<String>> {
        let entry = Self::entry(account)?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(BackFoxError::Credential(format!(
                "Failed to read secret from OS keyring: {e}"
            ))),
        }
    }

    fn delete_secret(&self, account: &str) -> Result<()> {
        let entry = Self::entry(account)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(BackFoxError::Credential(format!(
                "Failed to delete secret from OS keyring: {e}"
            ))),
        }
    }

    fn backend_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "macOS Keychain"
        }
        #[cfg(target_os = "windows")]
        {
            "Windows Credential Manager"
        }
        #[cfg(target_os = "linux")]
        {
            "Linux Secret Service"
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            "OS Keyring"
        }
    }
}

/// Deterministic in-memory store used for isolated unit/integration tests.
#[derive(Debug, Default)]
pub struct MemoryCredentialStore {
    secrets: RwLock<HashMap<String, String>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn set_secret(&self, account: &str, secret: &str) -> Result<()> {
        self.secrets
            .write()
            .map_err(|_| BackFoxError::Credential("Lock poisoned".to_string()))?
            .insert(account.to_string(), secret.to_string());
        Ok(())
    }

    fn get_secret(&self, account: &str) -> Result<Option<String>> {
        let guard = self
            .secrets
            .read()
            .map_err(|_| BackFoxError::Credential("Lock poisoned".to_string()))?;
        Ok(guard.get(account).cloned())
    }

    fn delete_secret(&self, account: &str) -> Result<()> {
        self.secrets
            .write()
            .map_err(|_| BackFoxError::Credential("Lock poisoned".to_string()))?
            .remove(account);
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "In-Memory (Test)"
    }
}
