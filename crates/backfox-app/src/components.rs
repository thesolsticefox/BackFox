use std::time::Duration;

use backfox_core::{
    BackupStatus, RepoProvider, Repository, SecuritySeverity, format_bytes, format_relative_time,
};
use gpui::{
    Animation, AnimationExt as _, Div, ElementId, IntoElement, Rgba, SharedString, Stateful,
    bounce, div, ease_in_out, prelude::*, px,
};

use crate::theme::Theme;

pub fn glass_card() -> Div {
    div()
        .rounded(px(12.))
        .bg(Theme::bg_card())
        .border_1()
        .border_color(Theme::border_default())
        .shadow_sm()
}

pub fn subtle_panel() -> Div {
    div()
        .rounded(px(10.))
        .bg(Theme::bg_card_subtle())
        .border_1()
        .border_color(Theme::border_subtle())
}

pub fn page_container() -> Div {
    div()
        .w_full()
        .min_w_0()
        .max_w(px(900.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(18.))
}

pub fn section_label(text: &str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::text_muted())
        .child(text.to_string())
}

pub fn hairline_h() -> Div {
    div().w_full().h(px(1.)).bg(Theme::border_subtle())
}

pub fn hairline_v() -> Div {
    div().h_full().w(px(1.)).bg(Theme::border_subtle())
}

pub fn status_colors(status: BackupStatus) -> (Rgba, Rgba) {
    match status {
        BackupStatus::Protected => (Theme::emerald(), Theme::emerald_soft()),
        BackupStatus::Syncing => (Theme::sky(), Theme::sky_soft()),
        BackupStatus::Warning => (Theme::amber(), Theme::amber_soft()),
        BackupStatus::Failed => (Theme::crimson(), Theme::crimson_soft()),
        BackupStatus::Pending => (Theme::text_secondary(), Theme::bg_hover()),
    }
}

pub fn severity_colors(sev: SecuritySeverity) -> (Rgba, Rgba) {
    match sev {
        SecuritySeverity::Critical => (Theme::crimson(), Theme::crimson_soft()),
        SecuritySeverity::High => (Theme::fox_orange(), Theme::fox_orange_soft()),
        SecuritySeverity::Medium => (Theme::amber(), Theme::amber_soft()),
        SecuritySeverity::Low => (Theme::sky(), Theme::sky_soft()),
        SecuritySeverity::Info => (Theme::text_secondary(), Theme::bg_hover()),
    }
}

pub fn status_pill(label: impl Into<SharedString>, fg: Rgba, bg: Rgba) -> Div {
    div()
        .px(px(8.))
        .py(px(2.5))
        .rounded(px(6.))
        .bg(bg)
        .border_1()
        .border_color(Theme::with_alpha(fg, 0.22))
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(fg)
        .child(div().w(px(5.5)).h(px(5.5)).rounded_full().bg(fg))
        .child(label.into())
}

/// Subtle low-FPS pulsing dot used ONLY while a job is actively running.
pub fn pulsing_dot(id: impl Into<ElementId>, color: Rgba) -> impl IntoElement {
    div()
        .w(px(7.))
        .h(px(7.))
        .rounded_full()
        .bg(color)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1300))
                .repeat()
                .with_easing(bounce(ease_in_out))
                .with_max_fps(24.0),
            move |el, delta| el.bg(Theme::with_alpha(color, 0.35 + 0.65 * delta)),
        )
}

pub fn provider_badge(provider: &RepoProvider) -> Div {
    let (accent, tint) = match provider {
        RepoProvider::GitHub => (Theme::text_primary(), Theme::bg_selected()),
        RepoProvider::GitLab => (Theme::amber(), Theme::amber_soft()),
        RepoProvider::Bitbucket => (Theme::sky(), Theme::sky_soft()),
        RepoProvider::SelfHosted => (Theme::emerald(), Theme::emerald_soft()),
        RepoProvider::LocalOnly => (Theme::text_secondary(), Theme::bg_hover()),
        RepoProvider::ThirdParty(_) => (Theme::violet(), Theme::violet_soft()),
    };
    div()
        .w(px(26.))
        .h(px(26.))
        .rounded(px(7.))
        .bg(tint)
        .border_1()
        .border_color(Theme::with_alpha(accent, 0.24))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(accent)
        .child(provider.short_badge().to_string())
}

pub fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(Theme::btn_primary_bg())
        .hover(|s| s.bg(Theme::btn_primary_hover()))
        .shadow_xs()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(Theme::btn_primary_fg())
        .child(label.into())
}

pub fn secondary_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px(px(11.))
        .rounded(px(8.))
        .bg(Theme::btn_secondary_bg())
        .hover(|s| {
            s.bg(Theme::btn_secondary_hover())
                .border_color(Theme::border_glass())
        })
        .border_1()
        .border_color(Theme::border_default())
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::text_primary())
        .child(label.into())
}

pub fn ghost_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(9.))
        .rounded(px(7.))
        .bg(gpui::rgba(0x00000000))
        .hover(|s| s.bg(Theme::bg_hover()).text_color(Theme::text_primary()))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::text_muted())
        .child(label.into())
}

pub fn subtle_danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px(px(10.))
        .rounded(px(7.))
        .bg(gpui::rgba(0x00000000))
        .hover(|s| s.bg(Theme::crimson_soft()).text_color(Theme::crimson()))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::text_muted())
        .child(label.into())
}

pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px(px(11.))
        .rounded(px(8.))
        .bg(Theme::crimson_soft())
        .hover(|s| s.bg(Theme::with_alpha(Theme::crimson(), 0.25)))
        .border_1()
        .border_color(Theme::with_alpha(Theme::crimson(), 0.35))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(Theme::crimson())
        .child(label.into())
}

pub fn toggle_switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(34.))
        .h(px(19.))
        .px(px(2.))
        .rounded_full()
        .bg(if on {
            Theme::emerald()
        } else {
            Theme::bg_selected()
        })
        .border_1()
        .border_color(if on {
            Theme::emerald()
        } else {
            Theme::border_default()
        })
        .flex()
        .items_center()
        .when(on, |d| d.justify_end())
        .when(!on, |d| d.justify_start())
        .cursor_pointer()
        .child(
            div()
                .w(px(13.))
                .h(px(13.))
                .rounded_full()
                .bg(Theme::text_primary()),
        )
}

pub fn metadata_row(label: &str, value: impl Into<SharedString>, muted: bool) -> Div {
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
                .flex_shrink_0()
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(if muted {
                    Theme::text_secondary()
                } else {
                    Theme::text_primary()
                })
                .truncate()
                .child(value.into()),
        )
}

pub fn progress_bar(progress: f32, color: Rgba) -> Div {
    let pct = progress.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(5.))
        .rounded_full()
        .bg(Theme::bg_selected())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(pct))
                .rounded_full()
                .bg(color),
        )
}

/// Four-tile concrete status summary showing GitLab mirror, ref verification,
/// local archive, and security scan state at a glance.
pub fn backup_status_strip(repo: &Repository) -> Div {
    let gitlab_tile = match repo.gitlab_mirror_timestamp() {
        Some(ts) => status_tile(
            "GitLab Mirror",
            "Mirrored",
            format_relative_time(Some(ts)),
            Theme::emerald(),
            true,
        ),
        None => status_tile(
            "GitLab Mirror",
            "Not mirrored",
            "—".to_string(),
            Theme::text_muted(),
            false,
        ),
    };

    let verify_tile = match &repo.last_verification {
        Some(v) if v.verified => status_tile(
            "Verification",
            "Verified",
            format!("{}/{} refs", v.matched_refs, v.local_refs),
            Theme::emerald(),
            true,
        ),
        Some(v) => status_tile(
            "Verification",
            "Mismatch",
            format!("{}/{} refs", v.matched_refs, v.local_refs),
            Theme::amber(),
            true,
        ),
        None => status_tile(
            "Verification",
            "Not verified",
            "—".to_string(),
            Theme::text_muted(),
            false,
        ),
    };

    let local_tile = match (&repo.last_local_backup_at, &repo.last_local_summary) {
        (Some(ts), Some(sum)) => status_tile(
            "Local Backup",
            "Backed up",
            format!(
                "{} · {}",
                format_bytes(sum.total_bytes),
                format_relative_time(Some(*ts))
            ),
            Theme::emerald(),
            true,
        ),
        (Some(ts), None) => status_tile(
            "Local Backup",
            "Backed up",
            format_relative_time(Some(*ts)),
            Theme::emerald(),
            true,
        ),
        (None, _) => status_tile(
            "Local Backup",
            "Not backed up",
            "—".to_string(),
            Theme::text_muted(),
            false,
        ),
    };

    let security_tile = match &repo.last_security_report {
        Some(rep) => {
            let fg = match rep.risk_score {
                0 => Theme::emerald(),
                1..=30 => Theme::sky(),
                31..=60 => Theme::amber(),
                _ => Theme::crimson(),
            };
            status_tile(
                "Security",
                rep.verdict_label(),
                format!(
                    "{}/100 · {}",
                    rep.risk_score,
                    format_relative_time(Some(rep.scanned_at))
                ),
                fg,
                true,
            )
        }
        None => status_tile(
            "Security",
            "Not scanned",
            "—".to_string(),
            Theme::text_muted(),
            false,
        ),
    };

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(gitlab_tile)
        .child(verify_tile)
        .child(local_tile)
        .child(security_tile)
}

fn status_tile(title: &str, state: &str, detail: String, accent: Rgba, active: bool) -> Div {
    div()
        .flex_1()
        .min_w(px(120.))
        .p(px(10.))
        .rounded(px(9.))
        .bg(if active {
            Theme::with_alpha(accent, 0.06)
        } else {
            Theme::bg_card_subtle().into()
        })
        .border_1()
        .border_color(if active {
            Theme::with_alpha(accent, 0.24)
        } else {
            Theme::border_subtle().into()
        })
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(Theme::text_muted())
                .child(title.to_string()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(if active {
                    accent
                } else {
                    Theme::text_dim()
                }))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if active {
                            accent
                        } else {
                            Theme::text_secondary()
                        })
                        .truncate()
                        .child(state.to_string()),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(Theme::text_muted())
                .truncate()
                .child(detail),
        )
}
