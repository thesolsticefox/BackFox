use backfox_core::{ScheduleInterval, format_relative_time};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    glass_card, page_container, secondary_button, status_pill, subtle_panel, toggle_switch,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let auto_on = app.config.schedule.auto_backup_enabled;
    let default_interval = app.config.schedule.default_interval;
    let max_jobs = app.config.schedule.max_concurrent_jobs;

    div()
        .id("schedules-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .child(
            page_container()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(19.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Schedules"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_muted())
                                        .child("Runs automatically on your cadence with near-zero idle CPU."),
                                ),
                        )
                        .child(status_pill(
                            if auto_on {
                                format!("Active · {}", format_relative_time(app.next_scheduled_due))
                            } else {
                                "Paused".to_string()
                            },
                            if auto_on {
                                Theme::emerald()
                            } else {
                                Theme::text_secondary()
                            },
                            if auto_on {
                                Theme::emerald_soft()
                            } else {
                                Theme::bg_hover()
                            },
                        )),
                )
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child("Automatic Backups"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_muted())
                                                .child("Mirror and verify repositories in the background."),
                                        ),
                                )
                                .child(
                                    toggle_switch("toggle-auto-backup", auto_on).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.mutate_config(cx, |cfg| {
                                                cfg.schedule.auto_backup_enabled =
                                                    !cfg.schedule.auto_backup_enabled;
                                            });
                                        }),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(Theme::text_secondary())
                                        .child("Default Cadence"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.))
                                        .children(ScheduleInterval::ALL.into_iter().map(
                                            |interval| {
                                                let active = interval == default_interval;
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "sched-{interval:?}"
                                                    )))
                                                    .px(px(11.))
                                                    .py(px(6.))
                                                    .rounded(px(8.))
                                                    .cursor_pointer()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .when(active, |d| {
                                                        d.bg(Theme::btn_primary_bg())
                                                            .text_color(Theme::btn_primary_fg())
                                                    })
                                                    .when(!active, |d| {
                                                        d.bg(Theme::bg_card_subtle())
                                                            .border_1()
                                                            .border_color(Theme::border_subtle())
                                                            .text_color(Theme::text_secondary())
                                                            .hover(|s| {
                                                                s.bg(Theme::bg_hover()).text_color(
                                                                    Theme::text_primary(),
                                                                )
                                                            })
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.mutate_config(cx, |cfg| {
                                                            cfg.schedule.default_interval =
                                                                interval;
                                                        });
                                                    }))
                                                    .child(interval.label())
                                            },
                                        )),
                                ),
                        )
                        .child(
                            subtle_panel()
                                .p(px(12.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child("Concurrency"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child("Max parallel Git jobs."),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .children([1usize, 2, 4].into_iter().map(|n| {
                                            let active = max_jobs == n;
                                            div()
                                                .id(SharedString::from(format!("conc-{n}")))
                                                .w(px(32.))
                                                .h(px(28.))
                                                .rounded(px(7.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .when(active, |d| {
                                                    d.bg(Theme::bg_selected())
                                                        .border_1()
                                                        .border_color(Theme::border_default())
                                                        .text_color(Theme::text_primary())
                                                })
                                                .when(!active, |d| {
                                                    d.bg(Theme::bg_input())
                                                        .text_color(Theme::text_muted())
                                                        .hover(|s| {
                                                            s.text_color(Theme::text_primary())
                                                        })
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.mutate_config(cx, |cfg| {
                                                        cfg.schedule.max_concurrent_jobs = n;
                                                    });
                                                }))
                                                .child(n.to_string())
                                        })),
                                ),
                        ),
                )
                .child(
                    glass_card()
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::text_primary())
                                .child("Per-Repository"),
                        )
                        .when(app.repositories.is_empty(), |d| {
                            d.child(
                                div()
                                    .py(px(18.))
                                    .text_size(px(12.))
                                    .text_color(Theme::text_muted())
                                    .child("No repositories tracked yet."),
                            )
                        })
                        .children(app.repositories.iter().map(|repo| {
                            let repo_id = repo.id;
                            let eff = repo.effective_schedule(default_interval);
                            let next = eff.next_run_after(repo.last_backup_at, chrono::Utc::now());
                            let label = match repo.schedule_override {
                                Some(custom) => custom.label().to_string(),
                                None => format!("Default ({})", default_interval.label()),
                            };
                            div()
                                .py(px(9.))
                                .border_t_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child(repo.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child(format!(
                                                    "Last {} · Next {}",
                                                    format_relative_time(repo.last_backup_at),
                                                    format_relative_time(next)
                                                )),
                                        ),
                                )
                                .child(
                                    secondary_button(
                                        SharedString::from(format!("cycle-sched-{repo_id}")),
                                        label,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.cycle_repo_schedule(repo_id, cx);
                                        },
                                    )),
                                )
                        })),
                ),
        )
        .into_any_element()
}
