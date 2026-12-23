use backfox_core::{
    BackupRun, BackupRunKind, BackupStatus, RunStatus, format_bytes, format_relative_time,
};
use gpui::{Context, Div, FontWeight, Render, SharedString, Window, div, prelude::*, px, svg};

use crate::components::{
    hairline_h, hairline_v, primary_button, progress_bar, pulsing_dot, secondary_button,
    section_label,
};
use crate::state::{AddRepoMode, BackFoxApp, NavSection, ToastKind};
use crate::theme::Theme;
use crate::views::{activity, local_backup, repositories, schedules, security, settings};

impl Render for BackFoxApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg_root = if self.config.ui.glass_blur {
            Theme::bg_window()
        } else {
            Theme::bg_window_opaque()
        };

        div()
            .id("backfox-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg_root)
            .text_color(Theme::text_primary())
            .font_family(".SystemUIFont")
            .child(self.render_top_bar(cx))
            .child(hairline_h())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.render_sidebar(cx))
                    .child(hairline_v())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .bg(Theme::bg_canvas())
                            .flex()
                            .flex_col()
                            .child(self.render_active_view(cx)),
                    ),
            )
            .when_some(self.toast.clone(), |root, toast| {
                root.child(self.render_toast(toast.kind, toast.text, cx))
            })
            .when(self.show_add_modal, |root| {
                root.child(self.render_add_repo_modal(cx))
            })
    }
}

impl BackFoxApp {
    fn render_top_bar(&self, cx: &mut Context<Self>) -> Div {
        let active_runs = self.active_runs_count();
        let total_repos = self.repositories.len();
        let left_pad = if cfg!(target_os = "macos") {
            px(78.)
        } else {
            px(16.)
        };

        div()
            .h(px(46.))
            .w_full()
            .pl(left_pad)
            .pr(px(16.))
            .bg(Theme::bg_sidebar())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Theme::text_muted())
                            .child("BackFox"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Theme::text_dim())
                            .child("›"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Theme::text_primary())
                            .child(self.active_section.title()),
                    )
                    .when(self.active_section == NavSection::Repositories, |d| {
                        d.child(
                            div()
                                .px(px(6.5))
                                .py(px(1.5))
                                .rounded(px(5.))
                                .bg(Theme::bg_hover())
                                .text_size(px(11.))
                                .text_color(Theme::text_muted())
                                .child(total_repos.to_string()),
                        )
                    })
                    .when(self.discovering, |d| {
                        d.child(
                            div()
                                .ml(px(8.))
                                .px(px(9.))
                                .py(px(3.))
                                .rounded_full()
                                .bg(Theme::sky_soft())
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(11.5))
                                .text_color(Theme::sky())
                                .child(pulsing_dot("topbar-discover-dot", Theme::sky()))
                                .child(
                                    self.discovery_status
                                        .clone()
                                        .unwrap_or_else(|| "Scanning…".to_string()),
                                ),
                        )
                    })
                    .when(active_runs > 0, |d| {
                        d.child(
                            div()
                                .ml(px(6.))
                                .px(px(9.))
                                .py(px(3.))
                                .rounded_full()
                                .bg(Theme::sky_soft())
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(11.5))
                                .text_color(Theme::sky())
                                .child(pulsing_dot("topbar-sync-dot", Theme::sky()))
                                .child(format!("{active_runs} active")),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        secondary_button(
                            "btn-top-scan",
                            if self.discovering {
                                "Scanning…"
                            } else {
                                "Scan"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trigger_discovery(cx);
                        })),
                    )
                    .child(
                        secondary_button("btn-top-backup-all", "Backup All").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.trigger_backup_all(BackupRunKind::FullBackup, cx);
                            },
                        )),
                    )
                    .child(
                        primary_button("btn-top-add-repo", "+ Add").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.add_repo_mode = AddRepoMode::RemoteUrl;
                                this.show_add_modal = true;
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let protected = self
            .repositories
            .iter()
            .filter(|r| r.status == BackupStatus::Protected)
            .count();
        let total = self.repositories.len();
        let total_size: u64 = self.repositories.iter().map(|r| r.repo_size_bytes).sum();
        let last_any = self
            .repositories
            .iter()
            .filter_map(|r| r.last_backup_at)
            .max();
        let running_jobs: Vec<&BackupRun> = self
            .run_history
            .iter()
            .filter(|r| r.status == RunStatus::Running)
            .collect();
        let active_runs = running_jobs.len();
        let queued = self.queued_jobs;
        let show_activity_box = active_runs > 0 || queued > 0 || self.discovering;
        let findings_count = self.total_security_findings();
        let local_enabled_count = self
            .repositories
            .iter()
            .filter(|r| r.local_backup_enabled)
            .count();

        div()
            .w(px(228.))
            .h_full()
            .bg(Theme::bg_sidebar())
            .flex()
            .flex_col()
            .justify_between()
            .p(px(12.))
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    // Brand row
                    .child(
                        div()
                            .px(px(6.))
                            .pt(px(2.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .child(
                                        div()
                                            .w(px(25.))
                                            .h(px(25.))
                                            .rounded(px(7.))
                                            .bg(Theme::fox_orange_soft())
                                            .border_1()
                                            .border_color(Theme::with_alpha(
                                                Theme::fox_orange(),
                                                0.32,
                                            ))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/fox.svg")
                                                    .size(px(16.))
                                                    .text_color(Theme::fox_orange()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::fox_orange())
                                            .child("BackFox"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(Theme::text_muted())
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    // Search input
                    .child(self.search_field.clone())
                    // Primary navigation
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(
                                div()
                                    .px(px(8.))
                                    .pb(px(3.))
                                    .child(section_label("Workspace")),
                            )
                            .child(self.nav_item(
                                NavSection::Repositories,
                                "◈",
                                (total > 0).then(|| total.to_string()),
                                false,
                                cx,
                            ))
                            .child(self.nav_item(
                                NavSection::Activity,
                                "↻",
                                if active_runs > 0 {
                                    Some(format!("{active_runs} live"))
                                } else if !self.run_history.is_empty() {
                                    Some(self.run_history.len().to_string())
                                } else {
                                    None
                                },
                                active_runs > 0,
                                cx,
                            ))
                            .child(
                                self.nav_item(
                                    NavSection::Schedules,
                                    "◷",
                                    self.config
                                        .schedule
                                        .auto_backup_enabled
                                        .then(|| "On".to_string()),
                                    false,
                                    cx,
                                ),
                            )
                            .child(self.nav_item(
                                NavSection::LocalBackups,
                                "◫",
                                (local_enabled_count > 0).then(|| local_enabled_count.to_string()),
                                false,
                                cx,
                            ))
                            .child(self.nav_item(
                                NavSection::Security,
                                "◎",
                                (findings_count > 0).then(|| findings_count.to_string()),
                                findings_count > 0,
                                cx,
                            ))
                            .child(self.nav_item(NavSection::Settings, "⚙", None, false, cx)),
                    ),
            )
            // Bottom stack: live Running / Queued box (when active) + Protected summary card
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when(show_activity_box, |d| {
                        let header_label = match (active_runs, queued, self.discovering) {
                            (a, q, _) if a > 0 && q > 0 => format!("Running · {q} pending"),
                            (a, _, _) if a > 0 => "Running".to_string(),
                            (_, q, _) if q > 0 => format!("Pending ({q})"),
                            _ => "Scanning".to_string(),
                        };
                        let overflow_count = active_runs.saturating_sub(2);
                        d.child(
                            div()
                                .id("sidebar-live-activity")
                                .p(px(10.))
                                .rounded(px(10.))
                                .bg(Theme::bg_card_subtle())
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .border_1()
                                .border_color(Theme::with_alpha(Theme::sky(), 0.28))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(7.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.active_section = NavSection::Activity;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::sky())
                                                .child(pulsing_dot("sidebar-run-dot", Theme::sky()))
                                                .child(header_label),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(Theme::text_muted())
                                                .child("View →"),
                                        ),
                                )
                                .children(running_jobs.iter().take(2).map(|run| {
                                    let pct = (run.progress * 100.0).round() as u32;
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_size(px(11.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(Theme::text_primary())
                                                        .child(run.repo_name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(10.5))
                                                        .text_color(Theme::sky())
                                                        .child(format!("{pct}%")),
                                                ),
                                        )
                                        .child(progress_bar(run.progress, Theme::sky()))
                                        .child(
                                            div()
                                                .overflow_hidden()
                                                .text_size(px(10.5))
                                                .text_color(Theme::text_muted())
                                                .child(run.stage.clone()),
                                        )
                                }))
                                .when(active_runs == 0 && queued > 0, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(Theme::text_secondary())
                                            .child(format!(
                                                "Waiting to start next ({queued} queued)…"
                                            )),
                                    )
                                })
                                .when(active_runs == 0 && queued == 0 && self.discovering, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(Theme::text_secondary())
                                            .child(self.discovery_status.clone().unwrap_or_else(
                                                || "Scanning folders…".to_string(),
                                            )),
                                    )
                                })
                                .when(overflow_count > 0, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(Theme::text_muted())
                                            .child(format!("+{overflow_count} more running")),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .p(px(11.))
                            .rounded(px(10.))
                            .bg(Theme::bg_card_subtle())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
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
                                            .text_color(Theme::emerald())
                                            .child("●")
                                            .child("Backed Up"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(Theme::text_muted())
                                            .child(if self.has_gitlab_token {
                                                if cfg!(target_os = "macos") {
                                                    "Keychain OK"
                                                } else {
                                                    "Credentials OK"
                                                }
                                            } else {
                                                "No PAT"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child(format!("{protected} / {total}")),
                            )
                            .child(progress_bar(
                                if total == 0 {
                                    0.0
                                } else {
                                    protected as f32 / total as f32
                                },
                                Theme::emerald(),
                            ))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(Theme::text_muted())
                                    .child(format!(
                                        "{} · {}",
                                        format_bytes(total_size),
                                        format_relative_time(last_any)
                                    )),
                            ),
                    ),
            )
    }

    fn nav_item(
        &self,
        section: NavSection,
        glyph: &'static str,
        badge: Option<String>,
        highlight_badge: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_section == section;
        div()
            .id(SharedString::from(format!("nav-{:?}", section)))
            .h(px(32.))
            .px(px(9.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .when(active, |d| {
                d.bg(Theme::bg_selected())
                    .text_color(Theme::text_primary())
                    .border_1()
                    .border_color(Theme::border_default())
            })
            .when(!active, |d| {
                d.border_1()
                    .border_color(gpui::rgba(0x00000000))
                    .text_color(Theme::text_secondary())
                    .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_section = section;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.5))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .child(div().w(px(2.5)).h(px(13.)).rounded_full().bg(if active {
                        Theme::fox_orange()
                    } else {
                        gpui::rgba(0x00000000)
                    }))
                    .child(
                        div()
                            .w(px(14.))
                            .text_color(if active {
                                Theme::fox_orange()
                            } else {
                                Theme::text_muted()
                            })
                            .child(glyph),
                    )
                    .child(section.title()),
            )
            .when_some(badge, |d, b| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(if highlight_badge {
                            Theme::amber()
                        } else {
                            Theme::text_muted()
                        })
                        .child(b),
                )
            })
    }

    fn render_active_view(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        match self.active_section {
            NavSection::Repositories => repositories::render(self, cx),
            NavSection::Activity => activity::render(self, cx),
            NavSection::Schedules => schedules::render(self, cx),
            NavSection::LocalBackups => local_backup::render(self, cx),
            NavSection::Security => security::render(self, cx),
            NavSection::Settings => settings::render(self, cx),
        }
    }

    fn render_toast(&self, kind: ToastKind, text: String, cx: &mut Context<Self>) -> Div {
        let (dot_color, border_color) = match kind {
            ToastKind::Success => (Theme::emerald(), Theme::with_alpha(Theme::emerald(), 0.35)),
            ToastKind::Error => (Theme::crimson(), Theme::with_alpha(Theme::crimson(), 0.40)),
            ToastKind::Info => (Theme::sky(), Theme::with_alpha(Theme::sky(), 0.35)),
        };

        div()
            .absolute()
            .bottom(px(16.))
            .right(px(18.))
            .max_w(px(460.))
            .overflow_hidden()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(10.))
            .bg(Theme::bg_card_elevated())
            .border_1()
            .border_color(border_color)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .w(px(7.))
                            .h(px(7.))
                            .rounded_full()
                            .bg(dot_color)
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(Theme::text_primary())
                            .child(text),
                    ),
            )
            .child(
                div()
                    .id("toast-dismiss")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(Theme::text_muted())
                    .hover(|s| s.text_color(Theme::text_primary()))
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_toast(cx)))
                    .child("✕"),
            )
    }

    fn render_add_repo_modal(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let is_local = self.add_repo_mode == AddRepoMode::LocalPath;

        div()
            .id("add-repo-backdrop")
            .absolute()
            .inset_0()
            .bg(Theme::bg_modal_backdrop())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(480.))
                    .p(px(20.))
                    .rounded(px(14.))
                    .bg(Theme::bg_card_elevated())
                    .border_1()
                    .border_color(Theme::border_default())
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Add Repository"),
                            )
                            .child(
                                div()
                                    .id("close-add-modal")
                                    .cursor_pointer()
                                    .text_color(Theme::text_muted())
                                    .hover(|s| s.text_color(Theme::text_primary()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_add_modal = false;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    // Mode switcher (Remote URL first, Local Path second)
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .p(px(3.))
                            .rounded(px(9.))
                            .bg(Theme::bg_input())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .child(
                                div()
                                    .id("mode-remote")
                                    .flex_1()
                                    .py(px(6.))
                                    .rounded(px(7.))
                                    .flex()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .when(!is_local, |d| {
                                        d.bg(Theme::bg_selected()).text_color(Theme::text_primary())
                                    })
                                    .when(is_local, |d| d.text_color(Theme::text_muted()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_repo_mode = AddRepoMode::RemoteUrl;
                                        cx.notify();
                                    }))
                                    .child("Remote URL"),
                            )
                            .child(
                                div()
                                    .id("mode-local")
                                    .flex_1()
                                    .py(px(6.))
                                    .rounded(px(7.))
                                    .flex()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .when(is_local, |d| {
                                        d.bg(Theme::bg_selected()).text_color(Theme::text_primary())
                                    })
                                    .when(!is_local, |d| d.text_color(Theme::text_muted()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_repo_mode = AddRepoMode::LocalPath;
                                        cx.notify();
                                    }))
                                    .child("Local Path"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_secondary())
                                    .child(if is_local {
                                        "Folder Path"
                                    } else {
                                        "Git URL (GitHub, GitLab, Bitbucket, or custom)"
                                    }),
                            )
                            .child(self.add_repo_input.clone()),
                    )
                    .when(!is_local, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_secondary())
                                        .child("Name (optional)"),
                                )
                                .child(self.add_repo_name_input.clone()),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child("Mirrors full commit history, branches, and tags without touching your working tree."),
                    )
                    .child(
                        div()
                            .pt(px(4.))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                secondary_button("cancel-add-repo", "Cancel").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.show_add_modal = false;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                primary_button("confirm-add-repo", "Add Repository").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.submit_add_repo(cx);
                                    }),
                                ),
                            ),
                    ),
            )
            .into_any_element()
    }
}
