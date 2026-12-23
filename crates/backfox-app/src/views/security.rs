use backfox_core::{
    BackupRun, BackupRunKind, RepoId, RunStatus, SecurityFinding, SecuritySeverity,
    format_relative_time,
};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    ghost_button, glass_card, page_container, primary_button, progress_bar, pulsing_dot,
    secondary_button, severity_colors, status_pill, subtle_panel, toggle_switch,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let sec = &app.config.security;

    let active_scans: Vec<&BackupRun> = app
        .run_history
        .iter()
        .filter(|r| r.status == RunStatus::Running && r.kind == BackupRunKind::SecurityScan)
        .collect();

    let scanned_count = app
        .repositories
        .iter()
        .filter(|r| r.last_security_report.is_some())
        .count();

    struct RepoFindingGroup {
        repo_id: RepoId,
        repo_name: String,
        risk_score: u8,
        verdict: &'static str,
        findings: Vec<SecurityFinding>,
    }

    let mut repo_groups: Vec<RepoFindingGroup> = Vec::new();
    let mut total_findings = 0usize;
    let mut total_crit = 0usize;
    let mut total_high = 0usize;
    let mut total_med = 0usize;

    for repo in &app.repositories {
        if let Some(report) = &repo.last_security_report
            && !report.findings.is_empty()
        {
            let mut findings = report.findings.clone();
            findings.sort_by(|a, b| b.severity.cmp(&a.severity).then_with(|| a.id.cmp(&b.id)));
            for f in &findings {
                match f.severity {
                    SecuritySeverity::Critical => total_crit += 1,
                    SecuritySeverity::High => total_high += 1,
                    SecuritySeverity::Medium => total_med += 1,
                    _ => {}
                }
            }
            total_findings += findings.len();
            repo_groups.push(RepoFindingGroup {
                repo_id: repo.id,
                repo_name: repo.name.clone(),
                risk_score: report.risk_score,
                verdict: report.verdict_label(),
                findings,
            });
        }
    }
    repo_groups.sort_by(|a, b| {
        b.risk_score
            .cmp(&a.risk_score)
            .then_with(|| b.findings.len().cmp(&a.findings.len()))
            .then_with(|| a.repo_name.to_lowercase().cmp(&b.repo_name.to_lowercase()))
    });

    div()
        .id("security-scroll")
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
                                        .child("Security"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_muted())
                                        .child("Optional CVE, secret, and malware checks via Trivy, ScanRepo, and local rules."),
                                ),
                        )
                        .child(
                            primary_button("sec-scan-all", "Scan All").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.trigger_backup_all(BackupRunKind::SecurityScan, cx);
                                },
                            )),
                        ),
                )
                // Active scans live feedback
                .when(!active_scans.is_empty(), |d| {
                    d.child(
                        glass_card()
                            .p(px(14.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .children(active_scans.into_iter().map(|run| {
                                div()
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
                                                    .gap(px(8.))
                                                    .child(pulsing_dot(
                                                        SharedString::from(format!(
                                                            "sec-live-{}",
                                                            run.id
                                                        )),
                                                        Theme::sky(),
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(Theme::text_primary())
                                                            .child(format!(
                                                                "Scanning {}",
                                                                run.repo_name
                                                            )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(Theme::sky())
                                                    .child(run.stage.clone()),
                                            ),
                                    )
                                    .child(progress_bar(run.progress, Theme::sky()))
                            })),
                    )
                })
                // Privacy banner & outbound consent
                .child(
                    div()
                        .p(px(15.))
                        .rounded(px(12.))
                        .bg(Theme::emerald_soft())
                        .border_1()
                        .border_color(Theme::with_alpha(Theme::emerald(), 0.28))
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
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::emerald())
                                        .child("Zero Source Uploads"),
                                )
                                .child(status_pill(
                                    if sec.allow_network_queries {
                                        "Outbound Lookups On"
                                    } else {
                                        "Offline Only"
                                    },
                                    if sec.allow_network_queries {
                                        Theme::amber()
                                    } else {
                                        Theme::emerald()
                                    },
                                    if sec.allow_network_queries {
                                        Theme::amber_soft()
                                    } else {
                                        Theme::emerald_soft()
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(Theme::text_secondary())
                                .child("Local code never leaves your machine. Outbound mode only allows Trivy DB updates and private (--no-publish) ScanRepo checks on public GitHub/Bitbucket URLs."),
                        )
                        .child(
                            div()
                                .pt(px(2.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("Allow outbound checks (Trivy DB & ScanRepo)"),
                                )
                                .child(
                                    toggle_switch("toggle-sec-network", sec.allow_network_queries)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mutate_config(cx, |c| {
                                                c.security.allow_network_queries =
                                                    !c.security.allow_network_queries;
                                            });
                                        })),
                                ),
                        ),
                )
                // Modular Scanners Grid (wraps cleanly on narrow windows, never overflows right edge)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.))
                        .children(app.security_tools.iter().map(|tool| {
                            let enabled = match tool.id {
                                "trivy" => sec.enable_trivy,
                                "scanrepo" => sec.enable_scanrepo,
                                "local-heuristics" => sec.enable_local_heuristics,
                                _ => true,
                            };
                            let tool_id = tool.id;
                            glass_card()
                                .flex_1()
                                .min_w(px(230.))
                                .overflow_hidden()
                                .p(px(14.))
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(7.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_size(px(13.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .child(tool.name),
                                                )
                                                .child(
                                                    toggle_switch(
                                                        SharedString::from(format!(
                                                            "sec-tool-{tool_id}"
                                                        )),
                                                        enabled,
                                                    )
                                                    .on_click(
                                                        cx.listener(move |this, _, _, cx| {
                                                            this.mutate_config(cx, |c| {
                                                                match tool_id {
                                                                    "trivy" => {
                                                                        c.security.enable_trivy =
                                                                            !c.security.enable_trivy;
                                                                    }
                                                                    "scanrepo" => {
                                                                        c.security.enable_scanrepo =
                                                                            !c.security
                                                                                .enable_scanrepo;
                                                                    }
                                                                    "local-heuristics" => {
                                                                        c.security
                                                                            .enable_local_heuristics =
                                                                            !c.security
                                                                                .enable_local_heuristics;
                                                                    }
                                                                    _ => {}
                                                                }
                                                            });
                                                        }),
                                                    ),
                                                ),
                                        )
                                        .child(status_pill(
                                            if tool.available {
                                                tool.version
                                                    .clone()
                                                    .unwrap_or_else(|| "Available".to_string())
                                            } else {
                                                "Not installed".to_string()
                                            },
                                            if tool.available {
                                                Theme::emerald()
                                            } else {
                                                Theme::text_muted()
                                            },
                                            if tool.available {
                                                Theme::emerald_soft()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_secondary())
                                                .child(tool.description),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(Theme::text_muted())
                                        .child(tool.privacy_note),
                                )
                        })),
                )
                // Auto-scan toggle
                .child(
                    subtle_panel()
                        .p(px(13.))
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
                                        .child("Auto-scan after backups"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_muted())
                                        .child("Off by default to keep routine backups fast."),
                                ),
                        )
                        .child(
                            toggle_switch("toggle-sec-after-backup", sec.scan_after_backup)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mutate_config(cx, |c| {
                                        c.security.scan_after_backup =
                                            !c.security.scan_after_backup;
                                    });
                                })),
                        ),
                )
                // Collapsible per-repository scan reports
                .child({
                    let results_expanded = app.security_results_expanded;
                    glass_card()
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .id("toggle-scan-results-section")
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .rounded(px(6.))
                                .px(px(4.))
                                .py(px(2.))
                                .hover(|s| s.bg(Theme::bg_hover()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.security_results_expanded =
                                        !this.security_results_expanded;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child(if results_expanded { "▾" } else { "▸" }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child(format!(
                                                    "Scan Results ({scanned_count}/{})",
                                                    app.repositories.len()
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            ghost_button("refresh-tools", "Re-detect").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.security_tools =
                                                        this.engine.detect_security_tools();
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(Theme::text_muted())
                                                .child(if results_expanded {
                                                    "Collapse"
                                                } else {
                                                    "Expand"
                                                }),
                                        ),
                                ),
                        )
                        .when(results_expanded && app.repositories.is_empty(), |d| {
                            d.child(
                                div()
                                    .py(px(18.))
                                    .text_size(px(12.))
                                    .text_color(Theme::text_muted())
                                    .child("No repositories tracked yet."),
                            )
                        })
                        .when(results_expanded, |d| {
                            d.children(app.repositories.iter().map(|repo| {
                            let repo_id = repo.id;
                            let report = repo.last_security_report.as_ref();
                            let (verdict, fg, bg, meta_line, details) = match report {
                                Some(r) => {
                                    let (fg, bg) = match r.risk_score {
                                        0 => (Theme::emerald(), Theme::emerald_soft()),
                                        1..=30 => (Theme::sky(), Theme::sky_soft()),
                                        31..=60 => (Theme::amber(), Theme::amber_soft()),
                                        _ => (Theme::crimson(), Theme::crimson_soft()),
                                    };
                                    let dur = if r.duration_ms < 1000 {
                                        format!("{}ms", r.duration_ms)
                                    } else {
                                        format!("{:.1}s", r.duration_ms as f64 / 1000.0)
                                    };
                                    (
                                        format!("{} ({})", r.verdict_label(), r.risk_score),
                                        fg,
                                        bg,
                                        format!(
                                            "{} files · {} finding(s) · {} · {}",
                                            r.files_scanned,
                                            r.findings.len(),
                                            dur,
                                            format_relative_time(Some(r.scanned_at))
                                        ),
                                        r.scanner_details.clone(),
                                    )
                                }
                                None => (
                                    "Not scanned".to_string(),
                                    Theme::text_muted(),
                                    Theme::bg_hover(),
                                    "Run a scan to inspect files, dependencies, and secrets."
                                        .to_string(),
                                    Vec::new(),
                                ),
                            };

                            div()
                                .py(px(10.))
                                .border_t_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .flex_col()
                                .gap(px(7.))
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
                                                .gap(px(9.))
                                                .flex_1()
                                                .min_w_0()
                                                .child(status_pill(verdict, fg, bg))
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
                                                        .truncate()
                                                        .child(meta_line),
                                                ),
                                        )
                                        .child(
                                            secondary_button(
                                                SharedString::from(format!("sec-row-scan-{repo_id}")),
                                                "Scan",
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.trigger_repo_job(
                                                        repo_id,
                                                        BackupRunKind::SecurityScan,
                                                        cx,
                                                    );
                                                }),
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
                                                    .py(px(2.5))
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
                            }))
                        })
                })
                // Collapsible Findings section grouped by project, sorted by severity within each
                .child({
                    let expanded = app.security_findings_expanded;
                    let mut sev_parts = Vec::new();
                    if total_crit > 0 {
                        sev_parts.push(format!("{total_crit} Critical"));
                    }
                    if total_high > 0 {
                        sev_parts.push(format!("{total_high} High"));
                    }
                    if total_med > 0 {
                        sev_parts.push(format!("{total_med} Medium"));
                    }
                    let summary_hint = sev_parts.join(" · ");
                    let repo_count = repo_groups.len();

                    glass_card()
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .id("toggle-findings-section")
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.security_findings_expanded =
                                        !this.security_findings_expanded;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child(if expanded { "▾" } else { "▸" }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(Theme::text_primary())
                                                .child(format!("Findings ({total_findings})")),
                                        )
                                        .when(repo_count > 0, |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(Theme::text_muted())
                                                    .child(format!(
                                                        "across {repo_count} project{}",
                                                        if repo_count == 1 { "" } else { "s" }
                                                    )),
                                            )
                                        })
                                        .when(!summary_hint.is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(Theme::text_muted())
                                                    .child(format!("· {summary_hint}")),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_muted())
                                        .hover(|s| s.text_color(Theme::text_primary()))
                                        .child(if expanded { "Collapse" } else { "Expand" }),
                                ),
                        )
                        .when(expanded && repo_groups.is_empty(), |d| {
                            d.child(
                                div()
                                    .py(px(20.))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child(if scanned_count == 0 {
                                        "No scans run yet.".to_string()
                                    } else {
                                        format!(
                                            "All {scanned_count} scanned repositor{} clean.",
                                            if scanned_count == 1 { "y is" } else { "ies are" }
                                        )
                                    }),
                            )
                        })
                        .when(expanded && !repo_groups.is_empty(), |d| {
                            d.children(repo_groups.into_iter().map(|group| {
                                let repo_id = group.repo_id;
                                let repo_expanded = !app.collapsed_finding_repos.contains(&repo_id);
                                let (risk_fg, risk_bg) = match group.risk_score {
                                    0 => (Theme::emerald(), Theme::emerald_soft()),
                                    1..=30 => (Theme::sky(), Theme::sky_soft()),
                                    31..=60 => (Theme::amber(), Theme::amber_soft()),
                                    _ => (Theme::crimson(), Theme::crimson_soft()),
                                };
                                let mut r_parts = Vec::new();
                                let r_crit = group
                                    .findings
                                    .iter()
                                    .filter(|f| f.severity == SecuritySeverity::Critical)
                                    .count();
                                let r_high = group
                                    .findings
                                    .iter()
                                    .filter(|f| f.severity == SecuritySeverity::High)
                                    .count();
                                let r_med = group
                                    .findings
                                    .iter()
                                    .filter(|f| f.severity == SecuritySeverity::Medium)
                                    .count();
                                let r_low = group
                                    .findings
                                    .iter()
                                    .filter(|f| f.severity == SecuritySeverity::Low)
                                    .count();
                                if r_crit > 0 {
                                    r_parts.push(format!("{r_crit} Critical"));
                                }
                                if r_high > 0 {
                                    r_parts.push(format!("{r_high} High"));
                                }
                                if r_med > 0 {
                                    r_parts.push(format!("{r_med} Medium"));
                                }
                                if r_low > 0 {
                                    r_parts.push(format!("{r_low} Low"));
                                }
                                let r_summary = r_parts.join(" · ");
                                let finding_count = group.findings.len();

                                subtle_panel()
                                    .p(px(12.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "toggle-repo-findings-{repo_id}"
                                            )))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if !this.collapsed_finding_repos.remove(&repo_id) {
                                                    this.collapsed_finding_repos.insert(repo_id);
                                                }
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.))
                                                    .min_w_0()
                                                    .flex_1()
                                                    .child(
                                                        div()
                                                            .text_size(px(11.))
                                                            .text_color(Theme::text_muted())
                                                            .child(if repo_expanded {
                                                                "▾"
                                                            } else {
                                                                "▸"
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(13.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(Theme::text_primary())
                                                            .truncate()
                                                            .child(group.repo_name),
                                                    )
                                                    .child(status_pill(
                                                        format!(
                                                            "{} ({})",
                                                            group.verdict, group.risk_score
                                                        ),
                                                        risk_fg,
                                                        risk_bg,
                                                    ))
                                                    .when(!r_summary.is_empty(), |d| {
                                                        d.child(
                                                            div()
                                                                .text_size(px(11.))
                                                                .text_color(Theme::text_muted())
                                                                .truncate()
                                                                .child(r_summary),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(11.5))
                                                    .text_color(Theme::text_muted())
                                                    .child(format!(
                                                        "{finding_count} finding{}",
                                                        if finding_count == 1 { "" } else { "s" }
                                                    )),
                                            ),
                                    )
                                    .when(repo_expanded, |d| {
                                        d.children(group.findings.into_iter().take(50).map(
                                            |finding| {
                                                let (fg, bg) = severity_colors(finding.severity);
                                                div()
                                                    .pt(px(9.))
                                                    .border_t_1()
                                                    .border_color(Theme::border_subtle())
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(4.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(10.))
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(8.))
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .child(status_pill(
                                                                        finding.severity.label(),
                                                                        fg,
                                                                        bg,
                                                                    ))
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .text_size(px(12.5))
                                                                            .font_weight(
                                                                                FontWeight::MEDIUM,
                                                                            )
                                                                            .text_color(
                                                                                Theme::text_primary(
                                                                                ),
                                                                            )
                                                                            .child(finding.title),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_size(px(11.5))
                                                                    .text_color(Theme::text_muted())
                                                                    .child(finding.scanner),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .text_color(Theme::text_secondary())
                                                            .child(format!(
                                                                "{} — {}",
                                                                finding.target, finding.description
                                                            )),
                                                    )
                                                    .when_some(finding.remediation, |d, rem| {
                                                        d.child(
                                                            div()
                                                                .text_size(px(11.5))
                                                                .text_color(Theme::emerald())
                                                                .child(format!("Fix: {rem}")),
                                                        )
                                                    })
                                            },
                                        ))
                                    })
                            }))
                        })
                }),
        )
        .into_any_element()
}
