use backfox_core::{BackupRun, RunStatus, format_bytes, format_relative_time};
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    danger_button, ghost_button, glass_card, page_container, progress_bar, pulsing_dot,
    status_pill, subtle_danger_button,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let active: Vec<&BackupRun> = app
        .run_history
        .iter()
        .filter(|r| r.status == RunStatus::Running)
        .collect();
    let history: Vec<&BackupRun> = app
        .run_history
        .iter()
        .filter(|r| r.status != RunStatus::Running)
        .collect();
    let has_history = !history.is_empty();
    let has_timelines = app.has_any_timeline_events();

    div()
        .id("activity-scroll")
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
                                        .child("Activity"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_muted())
                                        .child("Live transfers, verification checks, local archives, and scan history."),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .when(has_timelines, |d| {
                                    d.child(
                                        ghost_button("btn-clear-all-timelines", "Clear Timelines")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_all_timelines(cx);
                                            })),
                                    )
                                })
                                .when(has_history, |d| {
                                    d.child(
                                        subtle_danger_button("btn-clear-activity", "Clear Log")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_activity_log(cx);
                                            })),
                                    )
                                }),
                        ),
                )
                .when(!active.is_empty() || app.queued_jobs > 0, |d| {
                    let heading = match (active.len(), app.queued_jobs) {
                        (a, 0) => format!("Running ({a})"),
                        (0, q) => format!("Queued ({q})"),
                        (a, q) => format!("Running ({a}) · {q} queued"),
                    };
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(Theme::sky())
                                    .child(heading),
                            )
                            .children(active.into_iter().map(|run| render_active_run(run, cx))),
                    )
                })
                .child(
                    glass_card()
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pb(px(4.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("History"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{}", history.len())),
                                ),
                        )
                        .when(history.is_empty(), |d| {
                            d.child(
                                div()
                                    .py(px(28.))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child("No completed runs yet."),
                            )
                        })
                        .children(history.into_iter().take(40).map(render_history_row)),
                ),
        )
        .into_any_element()
}

fn render_active_run(run: &BackupRun, cx: &mut Context<BackFoxApp>) -> Div {
    let run_id = run.id;
    let pct = (run.progress * 100.0).round() as u32;
    glass_card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(pulsing_dot(
                            SharedString::from(format!("run-pulse-{run_id}")),
                            Theme::sky(),
                        ))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child(run.repo_name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child(run.kind.label()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::sky())
                                .child(format!("{pct}%")),
                        )
                        .child(
                            danger_button(SharedString::from(format!("cancel-{run_id}")), "Cancel")
                                .on_click(cx.listener(move |this, _, _, _| {
                                    this.engine.cancel_run(run_id);
                                })),
                        ),
                ),
        )
        .child(progress_bar(run.progress, Theme::sky()))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.5))
                .text_color(Theme::text_secondary())
                .child(run.stage.clone())
                .child(format_bytes(run.bytes_processed)),
        )
}

fn render_history_row(run: &BackupRun) -> Div {
    let (fg, bg) = match run.status {
        RunStatus::Succeeded => (Theme::emerald(), Theme::emerald_soft()),
        RunStatus::Warning => (Theme::amber(), Theme::amber_soft()),
        RunStatus::Failed => (Theme::crimson(), Theme::crimson_soft()),
        RunStatus::Cancelled => (Theme::text_secondary(), Theme::bg_hover()),
        RunStatus::Running => (Theme::sky(), Theme::sky_soft()),
    };

    let duration_str = match run.finished_at {
        Some(end) => {
            let ms = (end - run.started_at).num_milliseconds().max(0);
            if ms < 1000 {
                format!("{ms}ms")
            } else {
                format!("{:.1}s", ms as f64 / 1000.0)
            }
        }
        None => "—".to_string(),
    };

    div()
        .py(px(10.))
        .border_t_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .min_w_0()
                        .child(status_pill(run.status.label(), fg, bg))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Theme::text_primary())
                                .child(run.repo_name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child(run.kind.label()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .text_size(px(11.5))
                        .text_color(Theme::text_muted())
                        .child(duration_str)
                        .child(format_relative_time(Some(run.started_at))),
                ),
        )
        .when(!run.summary.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(Theme::text_secondary())
                    .child(run.summary.clone()),
            )
        })
        .when_some(run.error.clone(), |d, err| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .bg(Theme::crimson_soft())
                    .text_size(px(11.5))
                    .text_color(Theme::crimson())
                    .child(err),
            )
        })
}
