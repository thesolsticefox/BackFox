use gpui::{Context, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    ghost_button, glass_card, page_container, primary_button, secondary_button, status_pill,
    subtle_danger_button, subtle_panel, toggle_switch,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let gl = &app.config.gitlab;
    let rl = &app.config.rate_limit;

    div()
        .id("settings-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .child(
            page_container()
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
                                .child("Settings"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(Theme::text_muted())
                                        .child("GitLab destination, provider tokens, pacing, and scan folders."),
                        ),
                )
                // Self-hosted GitLab destination
                .child(
                    glass_card()
                        .p(px(18.))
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
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("GitLab Destination"),
                                )
                                .when_some(app.gitlab_connected_user.clone(), |d, user| {
                                    d.child(status_pill(
                                        format!("Connected · {user}"),
                                        Theme::emerald(),
                                        Theme::emerald_soft(),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_secondary())
                                                .child("Instance URL"),
                                        )
                                        .child(app.gitlab_url_field.clone()),
                                )
                                .child(
                                    div()
                                        .w(px(210.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_secondary())
                                                .child("Namespace / Group"),
                                        )
                                        .child(app.gitlab_namespace_field.clone()),
                                ),
                        )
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
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_secondary())
                                                .child("Visibility"),
                                        )
                                        .children(["private", "internal", "public"].into_iter().map(
                                            |vis| {
                                                let active = gl.visibility == vis;
                                                div()
                                                    .id(SharedString::from(format!("vis-{vis}")))
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .rounded(px(6.))
                                                    .cursor_pointer()
                                                    .text_size(px(11.5))
                                                    .when(active, |d| {
                                                        d.bg(Theme::bg_selected())
                                                            .border_1()
                                                            .border_color(Theme::border_default())
                                                            .text_color(Theme::text_primary())
                                                    })
                                                    .when(!active, |d| {
                                                        d.bg(Theme::bg_input())
                                                            .text_color(Theme::text_muted())
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.mutate_config(cx, |c| {
                                                                c.gitlab.visibility =
                                                                    vis.to_string();
                                                            });
                                                        },
                                                    ))
                                                    .child(vis)
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            secondary_button("btn-save-gitlab", "Save").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_gitlab_settings(cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            primary_button("btn-test-gitlab", "Test").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.test_gitlab_connection(cx);
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            subtle_panel()
                                .p(px(12.))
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
                                                .text_size(px(12.5))
                                                .text_color(Theme::text_primary())
                                                .child("Auto-create missing projects"),
                                        )
                                        .child(
                                            toggle_switch(
                                                "toggle-gl-autocreate",
                                                gl.auto_create_projects,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.mutate_config(cx, |c| {
                                                        c.gitlab.auto_create_projects =
                                                            !c.gitlab.auto_create_projects;
                                                    });
                                                }),
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(Theme::text_primary())
                                                .child("Verify refs after push"),
                                        )
                                        .child(
                                            toggle_switch(
                                                "toggle-gl-verify",
                                                gl.verify_after_push,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.mutate_config(cx, |c| {
                                                        c.gitlab.verify_after_push =
                                                            !c.gitlab.verify_after_push;
                                                    });
                                                }),
                                            ),
                                        ),
                                ),
                        ),
                )
                // OS Native Credential Storage Card
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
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
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Theme::text_primary())
                                                .child("Access Token"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(Theme::text_muted())
                                                .child(format!(
                                                    "Stored in {} · Never saved to disk or logs.",
                                                    app.engine.credential_backend_name()
                                                )),
                                        ),
                                )
                                .child(status_pill(
                                    if app.has_gitlab_token {
                                        "Stored"
                                    } else {
                                        "Missing"
                                    },
                                    if app.has_gitlab_token {
                                        Theme::emerald()
                                    } else {
                                        Theme::amber()
                                    },
                                    if app.has_gitlab_token {
                                        Theme::emerald_soft()
                                    } else {
                                        Theme::amber_soft()
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().child(app.gitlab_token_field.clone()))
                                .child(
                                    primary_button("btn-save-token", "Save Token").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.save_gitlab_token(cx);
                                        }),
                                    ),
                                )
                                .when(app.has_gitlab_token, |d| {
                                    d.child(
                                        subtle_danger_button("btn-clear-token", "Clear").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.clear_gitlab_token(cx);
                                            }),
                                        ),
                                    )
                                }),
                        ),
                )
                // Source Providers (GitHub & GitLab.com optional auth)
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Source Providers"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(Theme::text_muted())
                                        .child(format!(
                                            "Optional upstream tokens in {} for higher API limits (60 → 5,000 req/hr) and private repos.",
                                            app.engine.credential_backend_name()
                                        )),
                                ),
                        )
                        // GitHub PAT row
                        .child(
                            subtle_panel()
                                .p(px(13.))
                                .flex()
                                .flex_col()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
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
                                                        .child("GitHub Token"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("Used by ScanRepo (GITHUB_TOKEN) and GitHub mirror fetches."),
                                                ),
                                        )
                                        .child(status_pill(
                                            if let Some(u) = &app.github_connected_user {
                                                u.clone()
                                            } else if app.has_github_token {
                                                "Stored".to_string()
                                            } else {
                                                "Not set".to_string()
                                            },
                                            if app.has_github_token {
                                                Theme::emerald()
                                            } else {
                                                Theme::text_muted()
                                            },
                                            if app.has_github_token {
                                                Theme::emerald_soft()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(div().flex_1().child(app.github_token_field.clone()))
                                        .child(
                                            secondary_button("btn-save-gh", "Save").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_github_token(cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            secondary_button("btn-test-gh", "Test").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.test_github_connection(cx);
                                                }),
                                            ),
                                        )
                                        .when(app.has_github_token, |d| {
                                            d.child(
                                                subtle_danger_button("btn-clear-gh", "Clear")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.clear_github_token(cx);
                                                    })),
                                            )
                                        }),
                                ),
                        )
                        // GitLab.com source PAT row
                        .child(
                            subtle_panel()
                                .p(px(13.))
                                .flex()
                                .flex_col()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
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
                                                        .child("GitLab.com Source Token"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("Authenticates fetches from gitlab.com (separate from your backup target)."),
                                                ),
                                        )
                                        .child(status_pill(
                                            if let Some(u) = &app.source_gitlab_connected_user {
                                                u.clone()
                                            } else if app.has_source_gitlab_token {
                                                "Stored".to_string()
                                            } else {
                                                "Not set".to_string()
                                            },
                                            if app.has_source_gitlab_token {
                                                Theme::emerald()
                                            } else {
                                                Theme::text_muted()
                                            },
                                            if app.has_source_gitlab_token {
                                                Theme::emerald_soft()
                                            } else {
                                                Theme::bg_hover()
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .child(app.source_gitlab_token_field.clone()),
                                        )
                                        .child(
                                            secondary_button("btn-save-glsrc", "Save").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_source_gitlab_token(cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            secondary_button("btn-test-glsrc", "Test").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.test_source_gitlab_connection(cx);
                                                }),
                                            ),
                                        )
                                        .when(app.has_source_gitlab_token, |d| {
                                            d.child(
                                                subtle_danger_button("btn-clear-glsrc", "Clear")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.clear_source_gitlab_token(cx);
                                                    })),
                                            )
                                        }),
                                ),
                        ),
                )
                // Rate Limits & Request Pacing Card
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Rate Limits & Pacing"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(Theme::text_muted())
                                        .child("Control automatic retries on HTTP 429 / API limits and spacing between repositories."),
                                ),
                        )
                        // Retry wait time (default 60s)
                        .child(
                            subtle_panel()
                                .p(px(13.))
                                .flex()
                                .flex_col()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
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
                                                        .child("Rate-Limit Retry Delay"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("Wait before retrying a rate-limited request (0 disables retries, max 300s)."),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .w(px(64.))
                                                        .child(app.retry_delay_field.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("sec"),
                                                )
                                                .child(
                                                    secondary_button("btn-apply-retry", "Apply")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.apply_retry_delay_field(cx);
                                                        })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.))
                                        .children([0u64, 15, 30, 60, 120, 300].into_iter().map(
                                            |secs| {
                                                let active = rl.retry_delay_secs == secs;
                                                let label = if secs == 0 {
                                                    "Off".to_string()
                                                } else {
                                                    format!("{secs}s")
                                                };
                                                div()
                                                    .id(SharedString::from(format!("retry-{secs}")))
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .rounded(px(6.))
                                                    .cursor_pointer()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .when(active, |d| {
                                                        d.bg(Theme::btn_primary_bg())
                                                            .text_color(Theme::btn_primary_fg())
                                                    })
                                                    .when(!active, |d| {
                                                        d.bg(Theme::bg_input())
                                                            .text_color(Theme::text_secondary())
                                                            .hover(|s| {
                                                                s.bg(Theme::bg_hover())
                                                                    .text_color(Theme::text_primary())
                                                            })
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_retry_delay_secs(secs, cx);
                                                    }))
                                                    .child(label)
                                            },
                                        )),
                                ),
                        )
                        // Max retries row
                        .child(
                            subtle_panel()
                                .p(px(13.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.))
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
                                                .child("Max Rate-Limit Retries"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child("Retry attempts before reporting partial results or failure."),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .children([0u32, 1, 2, 3, 5].into_iter().map(|n| {
                                            let active = rl.max_retries == n;
                                            div()
                                                .id(SharedString::from(format!("max-retry-{n}")))
                                                .w(px(32.))
                                                .h(px(26.))
                                                .rounded(px(6.))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .text_size(px(11.5))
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
                                                    this.mutate_config(cx, |c| {
                                                        c.rate_limit.max_retries = n;
                                                    });
                                                }))
                                                .child(n.to_string())
                                        })),
                                ),
                        )
                        // Inter-repo delay row
                        .child(
                            subtle_panel()
                                .p(px(13.))
                                .flex()
                                .flex_col()
                                .gap(px(9.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.))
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
                                                        .child("Delay Between Repositories"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("Pause between consecutive mirrors or scans during batch & scheduled runs."),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .w(px(64.))
                                                        .child(app.inter_repo_delay_field.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(Theme::text_muted())
                                                        .child("sec"),
                                                )
                                                .child(
                                                    secondary_button("btn-apply-delay", "Apply")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.apply_inter_repo_delay_field(cx);
                                                        })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.))
                                        .children([0u64, 2, 5, 15, 30, 60].into_iter().map(
                                            |secs| {
                                                let active = rl.inter_repo_delay_secs == secs;
                                                let label = if secs == 0 {
                                                    "None".to_string()
                                                } else {
                                                    format!("{secs}s")
                                                };
                                                div()
                                                    .id(SharedString::from(format!("inter-{secs}")))
                                                    .px(px(10.))
                                                    .py(px(4.))
                                                    .rounded(px(6.))
                                                    .cursor_pointer()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .when(active, |d| {
                                                        d.bg(Theme::btn_primary_bg())
                                                            .text_color(Theme::btn_primary_fg())
                                                    })
                                                    .when(!active, |d| {
                                                        d.bg(Theme::bg_input())
                                                            .text_color(Theme::text_secondary())
                                                            .hover(|s| {
                                                                s.bg(Theme::bg_hover())
                                                                    .text_color(Theme::text_primary())
                                                            })
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_inter_repo_delay_secs(secs, cx);
                                                    }))
                                                    .child(label)
                                            },
                                        )),
                                ),
                        ),
                )
                // Scan Roots Card
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Scan Folders"),
                                )
                                .child(
                                    ghost_button("btn-settings-scan", "Scan Now").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.trigger_discovery(cx);
                                        }),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().flex_1().child(app.scan_root_field.clone()))
                                .child(
                                    secondary_button("btn-add-root", "+ Add").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.add_scan_root(cx);
                                        }),
                                    ),
                                ),
                        )
                        .children(app.config.scan_roots.iter().map(|root| {
                            let root_clone = root.clone();
                            let root_str = root.display().to_string();
                            div()
                                .py(px(7.))
                                .border_t_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(Theme::text_secondary())
                                        .child(root_str.clone()),
                                )
                                .child(
                                    subtle_danger_button(
                                        SharedString::from(format!("rm-root-{root_str}")),
                                        "Remove",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.remove_scan_root(&root_clone, cx);
                                        },
                                    )),
                                )
                        })),
                )
                // Appearance Card
                .child(
                    glass_card()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .child("Appearance"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_secondary())
                                        .child("Translucent glass backdrop (restart to apply)"),
                                )
                                .child(
                                    toggle_switch("toggle-glass-blur", app.config.ui.glass_blur)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.mutate_config(cx, |c| {
                                                c.ui.glass_blur = !c.ui.glass_blur;
                                            });
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_secondary())
                                        .child("Compact repository rows"),
                                )
                                .child(
                                    toggle_switch(
                                        "toggle-compact-rows",
                                        app.config.ui.show_compact_rows,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.mutate_config(cx, |c| {
                                            c.ui.show_compact_rows = !c.ui.show_compact_rows;
                                        });
                                    })),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
