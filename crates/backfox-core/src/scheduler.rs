use chrono::{DateTime, Utc};

use crate::config::ScheduleConfig;
use crate::model::{BackupStatus, RepoId, Repository};

#[derive(Debug, Clone)]
pub struct ScheduledItem {
    pub repo_id: RepoId,
    pub repo_name: String,
    pub next_run_at: DateTime<Utc>,
    pub overdue: bool,
}

/// Compute upcoming scheduled backups sorted earliest-first.
pub fn compute_schedule_plan(
    repos: &[Repository],
    config: &ScheduleConfig,
    now: DateTime<Utc>,
) -> Vec<ScheduledItem> {
    let mut items = Vec::new();
    for repo in repos {
        if !repo.enabled || repo.status == BackupStatus::Syncing {
            continue;
        }
        let interval = repo.effective_schedule(config.default_interval);
        if let Some(next_run_at) = interval.next_run_after(repo.last_backup_at, now) {
            items.push(ScheduledItem {
                repo_id: repo.id,
                repo_name: repo.name.clone(),
                next_run_at,
                overdue: next_run_at <= now,
            });
        }
    }
    items.sort_by_key(|item| item.next_run_at);
    items
}

/// Return all repository IDs currently due for an automatic backup at `now`.
pub fn due_repositories(
    repos: &[Repository],
    config: &ScheduleConfig,
    now: DateTime<Utc>,
) -> Vec<RepoId> {
    if !config.auto_backup_enabled {
        return Vec::new();
    }
    compute_schedule_plan(repos, config, now)
        .into_iter()
        .filter(|item| item.overdue)
        .map(|item| item.repo_id)
        .collect()
}

/// Compute the earliest next wake timestamp for the background scheduler so it sleeps
/// with near-zero CPU when idle.
pub fn next_wake_time(
    repos: &[Repository],
    config: &ScheduleConfig,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if !config.auto_backup_enabled {
        return None;
    }
    compute_schedule_plan(repos, config, now)
        .into_iter()
        .next()
        .map(|item| item.next_run_at)
}
