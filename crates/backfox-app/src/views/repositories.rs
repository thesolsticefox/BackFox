use backfox_core::{
    BackupRunKind, BackupStatus, EventKind, Repository, format_bytes, format_relative_time,
};
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    backup_status_strip, ghost_button, glass_card, hairline_v, metadata_row, primary_button,
    provider_badge, pulsing_dot, secondary_button, status_colors, status_pill,
    subtle_danger_button, subtle_panel, toggle_switch,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let filtered = app.filtered_repositories();

    if app.repositories.is_empty() {
        return render_empty_state(app, cx).into_any_element();
    }

    let failed: Vec<&Repository> = filtered
        .iter()
        .copied()
        .filter(|r| matches!(r.status, BackupStatus::Failed | BackupStatus::Warning))
        .collect();
    let syncing: Vec<&Repository> = filtered
        .iter()
        .copied()
        .filter(|r| r.status == BackupStatus::Syncing)
        .collect();
    let protected: Vec<&Repository> = filtered
        .iter()
        .copied()
        .filter(|r| r.status == BackupStatus::Protected)
        .collect();
    let pending: Vec<&Repository> = filtered
        .iter()
        .copied()
        .filter(|r| r.status == BackupStatus::Pending)
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        // Middle master list pane (Northstar Studio inspired grouped list)
        .child(
            div()
                .id("repo-list-scroll")
                .w(px(336.))
                .h_full()
                .overflow_y_scroll()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .when(!failed.is_empty(), |d| {
                    d.child(render_group("Attention", failed, Theme::crimson(), app, cx))
                })
                .when(!syncing.is_empty(), |d| {
                    d.child(render_group("Syncing", syncing, Theme::sky(), app, cx))
                })
                .when(!protected.is_empty(), |d| {
                    d.child(render_group(
                        "Backed Up",
                        protected,
                        Theme::emerald(),
                        app,
                        cx,
                    ))
                })
                .when(!pending.is_empty(), |d| {
                    d.child(render_group(
                        "Pending",
                        pending,
                        Theme::text_muted(),
                        app,
                        cx,
                    ))
                })
                .when(filtered.is_empty(), |d| {
                    d.child(
                        div()
                            .py(px(28.))
                            .flex()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(Theme::text_muted())
                            .child("No repositories match your filter."),
                    )
                }),
        )
        .child(hairline_v())
        // Right floating Detail Inspector pane (Payment Inspector + Northstar inspired)
        .child(
            div()
                .id("repo-detail-scroll")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .p(px(18.))
                .child(match app.selected_repository() {
                    Some(repo) => render_inspector(app, repo, cx),
                    None => div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(Theme::text_muted())
                        .child("Select a repository to inspect its backup status and history."),
                }),
        )
        .into_any_element()
}

fn render_group(
    title: &str,
    repos: Vec<&Repository>,
    accent: gpui::Rgba,
    app: &BackFoxApp,
    cx: &mut Context<BackFoxApp>,
) -> Div {
    let count = repos.len();
    let mut rows = Vec::with_capacity(repos.len());
    for repo in repos {
        rows.push(render_repo_row(app, repo, cx));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .px(px(6.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_muted())
                        .child(title.to_string())
                        .child(div().text_color(Theme::text_dim()).child(count.to_string())),
                )
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(accent)),
        )
        .children(rows)
}

fn render_repo_row(
    app: &BackFoxApp,
    repo: &Repository,
    cx: &mut Context<BackFoxApp>,
) -> impl IntoElement + use<> {
    let selected = app.selected_repo == Some(repo.id);
    let repo_id = repo.id;
    let (status_fg, _) = status_colors(repo.status);
    let branch_text = repo.default_branch.as_deref().unwrap_or("—");
    let sub_left = format!(
        "{} · {}b/{}t",
        branch_text, repo.branch_count, repo.tag_count
    );
    let sec_chip = repo.last_security_report.as_ref().map(|rep| {
        let dot_color = match rep.risk_score {
            0 => Theme::emerald(),
            1..=30 => Theme::sky(),
            31..=60 => Theme::amber(),
            _ => Theme::crimson(),
        };
        (rep.verdict_label().to_string(), dot_color)
    });
    let time_label = if repo.status == BackupStatus::Syncing {
        "Syncing…".to_string()
    } else if repo.status == BackupStatus::Failed {
        "Failed".to_string()
    } else {
        format_relative_time(repo.last_backup_at)
    };

    div()
        .id(SharedString::from(format!("repo-row-{}", repo.id)))
        .px(px(10.))
        .py(if app.config.ui.show_compact_rows {
            px(7.)
        } else {
            px(10.)
        })
        .rounded(px(10.))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .when(selected, |d| {
            d.bg(Theme::bg_selected())
                .border_1()
                .border_color(Theme::border_default())
        })
        .when(!selected, |d| {
            d.border_1()
                .border_color(gpui::rgba(0x00000000))
                .hover(|s| s.bg(Theme::bg_hover()))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected_repo = Some(repo_id);
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .min_w_0()
                .flex_1()
                .child(provider_badge(&repo.provider))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if repo.enabled {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_muted()
                                        })
                                        .truncate()
                                        .child(repo.name.clone()),
                                )
                                .when(repo.is_dirty, |d| {
                                    d.child(
                                        div().w(px(5.)).h(px(5.)).rounded_full().bg(Theme::amber()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(Theme::text_muted())
                                        .truncate()
                                        .child(sub_left),
                                )
                                .when_some(sec_chip, |d, (label, dot_color)| {
                                    d.child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(Theme::text_dim())
                                            .child("·"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.))
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .w(px(5.))
                                                    .h(px(5.))
                                                    .rounded_full()
                                                    .bg(dot_color),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(Theme::text_muted())
                                                    .child(label),
                                            ),
                                    )
                                }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(3.))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_secondary())
                        .child(format_bytes(repo.repo_size_bytes)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .when(repo.status == BackupStatus::Syncing, |d| {
                            d.child(pulsing_dot(
                                SharedString::from(format!("row-pulse-{}", repo.id)),
                                Theme::sky(),
                            ))
                        })
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(status_fg)
                                .child(time_label),
                        ),
                ),
        )
}

fn render_inspector(app: &BackFoxApp, repo: &Repository, cx: &mut Context<BackFoxApp>) -> Div {
    let repo_id = repo.id;
    let (fg, bg) = status_colors(repo.status);
    let schedule_label = match repo.schedule_override {
        Some(s) => format!("{} (custom)", s.label()),
        None => format!("{} (global)", app.config.schedule.default_interval.label()),
    };
    let mirrored_gitlab_path = if repo.is_mirrored_to_gitlab() {
        repo.gitlab_project_path.clone()
    } else {
        None
    };
    let gitlab_web_url = mirrored_gitlab_path.as_deref().and_then(|path| {
        app.config
            .gitlab
            .normalized_base_url()
            .map(|base| format!("{base}/{}", path.trim_start_matches('/')))
    });
    let remote_web_url = repo
        .source_remote_url
        .as_deref()
        .and_then(remote_url_to_web_url);
    let has_local_tree = !repo.local_path.as_os_str().is_empty();
    let local_path_for_open = repo.local_path.clone();

    glass_card()
        .p(px(20.))
        .flex()
        .flex_col()
        .gap(px(18.))
        // Header block
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(repo.name.clone()),
                                )
                                .child(status_pill(repo.status.label(), fg, bg)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(12.))
                                .text_color(Theme::text_muted())
                                .child(repo.provider.label().to_string())
                                .child("·")
                                .child(format!(
                                    "{} @ {}",
                                    repo.default_branch.as_deref().unwrap_or("main"),
                                    repo.head_commit.as_deref().unwrap_or("—")
                                ))
                                .when(repo.is_dirty, |d| {
                                    d.child("·").child(
                                        div()
                                            .text_color(Theme::amber())
                                            .child("Uncommitted changes"),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_muted())
                                        .child("Auto"),
                                )
                                .child(
                                    toggle_switch(
                                        SharedString::from(format!("repo-enable-{repo_id}")),
                                        repo.enabled,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let next = !this
                                                .repositories
                                                .iter()
                                                .find(|r| r.id == repo_id)
                                                .map(|r| r.enabled)
                                                .unwrap_or(true);
                                            this.engine.set_repository_enabled(repo_id, next);
                                            this.sync_from_engine();
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(
                            subtle_danger_button(
                                SharedString::from(format!("repo-remove-{repo_id}")),
                                "Remove",
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    match this.engine.remove_repository(repo_id) {
                                        Ok(()) => {
                                            this.sync_from_engine();
                                            this.show_toast(
                                                crate::state::ToastKind::Info,
                                                "Repository removed",
                                                cx,
                                            );
                                        }
                                        Err(err) => {
                                            this.show_toast(
                                                crate::state::ToastKind::Error,
                                                err.to_string(),
                                                cx,
                                            );
                                        }
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                ),
        )
        // Quick action bar
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    primary_button(
                        SharedString::from(format!("act-backup-{repo_id}")),
                        "Backup",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trigger_repo_job(repo_id, BackupRunKind::FullBackup, cx);
                    })),
                )
                .child(
                    secondary_button(
                        SharedString::from(format!("act-gitlab-{repo_id}")),
                        "Mirror",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trigger_repo_job(repo_id, BackupRunKind::GitLabMirror, cx);
                    })),
                )
                .child(
                    secondary_button(
                        SharedString::from(format!("act-local-{repo_id}")),
                        "Archive",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trigger_repo_job(repo_id, BackupRunKind::LocalSource, cx);
                    })),
                )
                .child(
                    secondary_button(
                        SharedString::from(format!("act-verify-{repo_id}")),
                        "Verify",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.trigger_repo_job(repo_id, BackupRunKind::VerifyOnly, cx);
                    })),
                )
                .child(
                    secondary_button(SharedString::from(format!("act-sec-{repo_id}")), "Scan")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.trigger_repo_job(repo_id, BackupRunKind::SecurityScan, cx);
                        })),
                )
                .when_some(gitlab_web_url.clone(), |d, url| {
                    d.child(
                        secondary_button(
                            SharedString::from(format!("act-open-gl-{repo_id}")),
                            "GitLab ↗",
                        )
                        .on_click(move |_, _, cx| {
                            cx.open_url(&url);
                        }),
                    )
                }),
        )
        // Error callout (if last run failed)
        .when_some(repo.last_error.clone(), |d, err| {
            d.child(
                div()
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(Theme::crimson_soft())
                    .border_1()
                    .border_color(Theme::with_alpha(Theme::crimson(), 0.35))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::crimson())
                            .child("Last Backup Error"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(Theme::text_primary())
                            .child(err),
                    ),
            )
        })
        // Concrete 4-tile backup status summary (GitLab, Verification, Local, Security)
        .child(backup_status_strip(repo))
        // Vertical Timeline with optional Clear action
        .child(render_timeline(repo, cx))
        // Crisp Key-Value Metadata Table
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(px(6.))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_muted())
                        .child("Details"),
                )
                .child(match (repo.source_remote_url.clone(), remote_web_url) {
                    (Some(display_remote), Some(web_url)) => div()
                        .w_full()
                        .py(px(8.))
                        .border_b_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(Theme::text_muted())
                                .child("Remote"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("link-remote-{repo_id}")))
                                .min_w_0()
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(Theme::sky())
                                .hover(|s| s.text_color(Theme::text_primary()))
                                .truncate()
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&web_url);
                                })
                                .child(format!("{display_remote} ↗")),
                        )
                        .into_any_element(),
                    (Some(display_remote), None) => {
                        metadata_row("Remote", display_remote, false).into_any_element()
                    }
                    (None, _) => {
                        metadata_row("Remote", "Local only".to_string(), false).into_any_element()
                    }
                })
                .child(if has_local_tree {
                    let path_label = local_path_for_open.display().to_string();
                    div()
                        .w_full()
                        .py(px(8.))
                        .border_b_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(12.))
                                .text_color(Theme::text_muted())
                                .child("Path"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("link-path-{repo_id}")))
                                .min_w_0()
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(Theme::sky())
                                .hover(|s| s.text_color(Theme::text_primary()))
                                .truncate()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_folder(&local_path_for_open, false, cx);
                                }))
                                .child(format!("{path_label} ↗")),
                        )
                        .into_any_element()
                } else {
                    metadata_row("Path", "Mirror cache".to_string(), true).into_any_element()
                })
                .child(match (mirrored_gitlab_path, gitlab_web_url) {
                    (Some(gitlab_target), Some(url)) => div()
                        .w_full()
                        .py(px(8.))
                        .border_b_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(Theme::text_muted())
                                .child("GitLab"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("link-gl-{repo_id}")))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .text_color(Theme::sky())
                                .hover(|s| s.text_color(Theme::text_primary()))
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&url);
                                })
                                .child(format!("{gitlab_target} ↗")),
                        )
                        .into_any_element(),
                    (Some(gitlab_target), None) => {
                        metadata_row("GitLab", gitlab_target, true).into_any_element()
                    }
                    (None, _) => metadata_row("GitLab", String::new(), true).into_any_element(),
                })
                .child(metadata_row(
                    "Refs",
                    format!("{} branches · {} tags", repo.branch_count, repo.tag_count),
                    false,
                ))
                .child(metadata_row("Schedule", schedule_label, true))
                .child(metadata_row(
                    "Verified",
                    match &repo.last_verification {
                        Some(v) if v.verified => format!(
                            "{}/{} refs · {}",
                            v.matched_refs,
                            v.local_refs,
                            format_relative_time(Some(v.verified_at))
                        ),
                        Some(v) => format!("Mismatch ({}/{} refs)", v.matched_refs, v.local_refs),
                        None => "—".to_string(),
                    },
                    false,
                ))
                .child(metadata_row(
                    "Archive",
                    match &repo.last_local_summary {
                        Some(s) => format!(
                            "{} files · {} · {}",
                            s.files_copied + s.files_unchanged,
                            format_bytes(s.total_bytes),
                            format_relative_time(Some(s.completed_at))
                        ),
                        None => "—".to_string(),
                    },
                    true,
                ))
                .child(match &repo.last_security_report {
                    Some(rep) => {
                        let risk_fg = match rep.risk_score {
                            0 => Theme::emerald(),
                            1..=30 => Theme::sky(),
                            31..=60 => Theme::amber(),
                            _ => Theme::crimson(),
                        };
                        let ago = format_relative_time(Some(rep.scanned_at));
                        div()
                            .w_full()
                            .py(px(8.))
                            .border_b_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(Theme::text_muted())
                                    .child("Security"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(risk_fg))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(risk_fg)
                                            .child(format!(
                                                "{} ({}/100)",
                                                rep.verdict_label(),
                                                rep.risk_score
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .child(format!("· {ago}")),
                                    ),
                            )
                            .into_any_element()
                    }
                    None => metadata_row("Security", "Not scanned", true).into_any_element(),
                }),
        )
        // Bottom Security / Integrity Card (inspired by Risk Score card)
        .child(render_security_card(repo))
}

fn render_timeline(repo: &Repository, cx: &mut Context<BackFoxApp>) -> Div {
    let repo_id = repo.id;
    let has_events = !repo.recent_events.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(Theme::text_muted())
                        .child("Timeline"),
                )
                .when(has_events, |d| {
                    d.child(
                        ghost_button(
                            SharedString::from(format!("clear-timeline-{repo_id}")),
                            "Clear",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.clear_repo_timeline(repo_id, cx);
                        })),
                    )
                }),
        )
        .when(!has_events, |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(Theme::text_dim())
                    .child("No activity yet."),
            )
        })
        .children(
            repo.recent_events
                .iter()
                .take(5)
                .enumerate()
                .map(|(i, ev)| {
                    let dot = match ev.kind {
                        EventKind::Success if i == 0 => Theme::emerald(),
                        EventKind::Success => Theme::text_muted(),
                        EventKind::Info => Theme::text_dim(),
                        EventKind::Warning => Theme::amber(),
                        EventKind::Error => Theme::crimson(),
                    };
                    let ts = ev.timestamp.format("%H:%M:%S").to_string();
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(9.))
                                .min_w_0()
                                .child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(dot)
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(if i == 0 {
                                            Theme::text_primary()
                                        } else {
                                            Theme::text_secondary()
                                        })
                                        .truncate()
                                        .child(ev.message.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .flex_shrink_0()
                                .child(ts),
                        )
                }),
        )
}

fn render_security_card(repo: &Repository) -> Div {
    let (score_text, badge_label, scanned_ago, fg, bg, subtitle, details) =
        match &repo.last_security_report {
            Some(report) => {
                let (fg, bg) = match report.risk_score {
                    0 => (Theme::emerald(), Theme::emerald_soft()),
                    1..=30 => (Theme::sky(), Theme::sky_soft()),
                    31..=60 => (Theme::amber(), Theme::amber_soft()),
                    _ => (Theme::crimson(), Theme::crimson_soft()),
                };
                let dur = if report.duration_ms < 1000 {
                    format!("{}ms", report.duration_ms)
                } else {
                    format!("{:.1}s", report.duration_ms as f64 / 1000.0)
                };
                (
                    format!("Security · {}", report.verdict_label()),
                    format!("{}/100", report.risk_score),
                    Some(format!(
                        "Scanned {}",
                        format_relative_time(Some(report.scanned_at))
                    )),
                    fg,
                    bg,
                    format!(
                        "{} finding(s) · {} files inspected · {} · 0 bytes uploaded",
                        report.findings.len(),
                        report.files_scanned,
                        dur
                    ),
                    report.scanner_details.clone(),
                )
            }
            None => (
                "Not scanned yet".to_string(),
                "Optional".to_string(),
                None,
                Theme::text_secondary(),
                Theme::bg_hover(),
                "Trivy, ScanRepo, and local rules — zero source uploads.".to_string(),
                Vec::new(),
            ),
        };

    let has_report = repo.last_security_report.is_some();
    subtle_panel()
        .p(px(13.))
        .when(has_report, |d| {
            d.border_color(Theme::with_alpha(fg, 0.28))
                .bg(Theme::with_alpha(fg, 0.05))
        })
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(13.))
                .child(
                    div()
                        .w(px(36.))
                        .h(px(36.))
                        .rounded_full()
                        .border_2()
                        .border_color(fg)
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .flex_shrink_0()
                        .child(
                            repo.last_security_report
                                .as_ref()
                                .map(|r| r.risk_score.to_string())
                                .unwrap_or_else(|| "—".to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child(score_text),
                                        )
                                        .child(
                                            div()
                                                .px(px(7.))
                                                .py(px(1.5))
                                                .rounded(px(5.))
                                                .bg(bg)
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(fg)
                                                .child(badge_label),
                                        ),
                                )
                                .when_some(scanned_ago, |d, ago| {
                                    d.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(Theme::text_muted())
                                            .child(ago),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child(subtitle),
                        ),
                ),
        )
        .when(!details.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(details.into_iter().map(|s| {
                        let (chip_fg, chip_bg) = if s.ran {
                            (Theme::emerald(), Theme::emerald_soft())
                        } else {
                            (Theme::text_muted(), Theme::bg_hover())
                        };
                        let prefix = if s.ran { "✓" } else { "○" };
                        let dur_part = if s.ran {
                            format!(" · {}ms", s.duration_ms)
                        } else {
                            String::new()
                        };
                        div()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .bg(chip_bg)
                            .text_size(px(11.))
                            .text_color(chip_fg)
                            .child(format!(
                                "{prefix} {} · {}{dur_part}",
                                s.scanner, s.status_note
                            ))
                    })),
            )
        })
}

fn render_empty_state(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> Div {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .p(px(32.))
        .child(
            glass_card()
                .w(px(460.))
                .p(px(28.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .w(px(44.))
                        .h(px(44.))
                        .rounded(px(12.))
                        .bg(Theme::bg_selected())
                        .border_1()
                        .border_color(Theme::border_default())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .child("BF"),
                )
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child("No repositories tracked yet"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(Theme::text_secondary())
                        .child(format!(
                            "Scan {} configured root folder(s) or add any local/remote Git repository to protect.",
                            app.config.scan_roots.len()
                        )),
                )
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            primary_button("empty-scan", "Scan Repositories").on_click(
                                cx.listener(|this, _, _, cx| this.trigger_discovery(cx)),
                            ),
                        )
                        .child(
                            secondary_button("empty-add", "+ Add Repository").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.show_add_modal = true;
                                    cx.notify();
                                }),
                            ),
                        ),
                ),
        )
}

/// Convert a Git remote URL (`https://`, `http://`, `git@host:org/repo.git`, or `ssh://`)
/// into a clean clickable browser URL.
fn remote_url_to_web_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let mut parsed = url::Url::parse(trimmed).ok()?;
        let _ = parsed.set_username("");
        let _ = parsed.set_password(None);
        let cleaned = parsed.to_string();
        return Some(cleaned.trim_end_matches(".git").to_string());
    }

    if let Some(rest) = trimmed.strip_prefix("ssh://") {
        let host_and_path = rest.rsplit_once('@').map(|(_, h)| h).unwrap_or(rest);
        let (host_port, path) = host_and_path.split_once('/')?;
        let host = host_port.split(':').next().unwrap_or(host_port);
        let path = path.trim_end_matches(".git").trim_start_matches('/');
        if !host.is_empty() && !path.is_empty() {
            return Some(format!("https://{host}/{path}"));
        }
        return None;
    }

    // SCP-like SSH syntax: git@github.com:owner/repo.git
    if let Some((left, path)) = trimmed.split_once(':')
        && !left.contains('/')
    {
        let host = left.rsplit_once('@').map(|(_, h)| h).unwrap_or(left);
        let path = path.trim_end_matches(".git").trim_start_matches('/');
        if !host.is_empty() && !path.is_empty() {
            return Some(format!("https://{host}/{path}"));
        }
    }

    None
}
