use backfox_core::{BackupRunKind, LocalBackupFormat, format_bytes, format_relative_time};
use gpui::{Context, Div, FontWeight, SharedString, div, prelude::*, px};

use crate::components::{
    glass_card, page_container, primary_button, secondary_button, subtle_panel, toggle_switch,
};
use crate::state::BackFoxApp;
use crate::theme::Theme;

pub fn render(app: &BackFoxApp, cx: &mut Context<BackFoxApp>) -> gpui::AnyElement {
    let cfg = &app.config.local_backup;

    div()
        .id("local-backup-scroll")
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
                                        .child("Local Backups"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_muted())
                                        .child("Source-only archives or folders — always excludes .git, build artifacts, and caches."),
                                ),
                        )
                        .child(
                            primary_button("local-backup-all", "Archive All").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.trigger_backup_all(BackupRunKind::LocalSource, cx);
                                }),
                            ),
                        ),
                )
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
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child("Enable Local Backups"),
                                )
                                .child(
                                    toggle_switch("toggle-local-enabled", cfg.enabled).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.mutate_config(cx, |c| {
                                                c.local_backup.enabled = !c.local_backup.enabled;
                                            });
                                        }),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(Theme::text_secondary())
                                        .child("Backup Folder"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(div().flex_1().child(app.local_dest_field.clone()))
                                        .child(
                                            secondary_button("save-local-dest", "Save").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.save_local_destination(cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            secondary_button("open-local-dest", "Open Folder")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.open_local_backup_folder(cx);
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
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
                                                .text_color(Theme::text_primary())
                                                .child("Format"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(Theme::text_muted())
                                                .child("Compressed archives save 3–6× space and extract into a clean repo folder."),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.))
                                        .children(LocalBackupFormat::ALL.into_iter().map(|fmt| {
                                            let active = cfg.format == fmt;
                                            div()
                                                .id(SharedString::from(format!("local-fmt-{fmt:?}")))
                                                .px(px(11.))
                                                .py(px(5.))
                                                .rounded(px(7.))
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
                                                            s.bg(Theme::bg_hover())
                                                                .text_color(Theme::text_primary())
                                                        })
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.mutate_config(cx, |c| {
                                                        c.local_backup.format = fmt;
                                                    });
                                                }))
                                                .child(fmt.label())
                                        })),
                                ),
                        )
                        .child(
                            subtle_panel()
                                .p(px(12.))
                                .flex()
                                .flex_col()
                                .gap(px(10.))
                                .child(option_row(
                                    "Respect .gitignore",
                                    "Skip ignored files automatically.",
                                    "toggle-local-gitignore",
                                    cfg.respect_gitignore,
                                    cx.listener(|this, _, _, cx| {
                                        this.mutate_config(cx, |c| {
                                            c.local_backup.respect_gitignore =
                                                !c.local_backup.respect_gitignore;
                                        });
                                    }),
                                ))
                                .child(option_row(
                                    "BLAKE3 verification",
                                    "Verify checksums after writing.",
                                    "toggle-local-verify",
                                    cfg.verify_hashes,
                                    cx.listener(|this, _, _, cx| {
                                        this.mutate_config(cx, |c| {
                                            c.local_backup.verify_hashes =
                                                !c.local_backup.verify_hashes;
                                        });
                                    }),
                                ))
                                .child(option_row(
                                    "Prune deleted files",
                                    "Remove deleted source files from directory backups.",
                                    "toggle-local-prune",
                                    cfg.prune_deleted,
                                    cx.listener(|this, _, _, cx| {
                                        this.mutate_config(cx, |c| {
                                            c.local_backup.prune_deleted =
                                                !c.local_backup.prune_deleted;
                                        });
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_secondary())
                                        .child("Exclusions (.git always excluded)"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .child(app.exclude_pattern_field.clone()),
                                        )
                                        .child(
                                            secondary_button("add-excl-pat", "+ Add").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.add_exclude_pattern(cx);
                                                }),
                                            ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.))
                                        .children(cfg.exclude_patterns.iter().map(|pat| {
                                            let pat_owned = pat.clone();
                                            let locked = pat == ".git" || pat == ".git/**";
                                            div()
                                                .id(SharedString::from(format!("excl-{pat}")))
                                                .px(px(8.))
                                                .py(px(3.5))
                                                .rounded(px(6.))
                                                .bg(Theme::bg_card_subtle())
                                                .border_1()
                                                .border_color(Theme::border_subtle())
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .text_size(px(11.5))
                                                .text_color(if locked {
                                                    Theme::emerald()
                                                } else {
                                                    Theme::text_secondary()
                                                })
                                                .child(pat.clone())
                                                .when(!locked, |d| {
                                                    d.cursor_pointer()
                                                        .hover(|s| {
                                                            s.border_color(Theme::crimson())
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.remove_exclude_pattern(
                                                                    &pat_owned, cx,
                                                                );
                                                            },
                                                        ))
                                                        .child(
                                                            div()
                                                                .text_color(Theme::text_dim())
                                                                .child("×"),
                                                        )
                                                })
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
                                .child("Repositories"),
                        )
                        .children(app.repositories.iter().map(|repo| {
                            let repo_id = repo.id;
                            let source_kind = if repo.local_path.as_os_str().is_empty() {
                                "Mirror"
                            } else {
                                "Local"
                            };
                            let sub = match &repo.last_local_summary {
                                Some(s) => format!(
                                    "{source_kind} · {} files · {} · {}",
                                    s.files_copied + s.files_unchanged,
                                    format_bytes(s.total_bytes),
                                    format_relative_time(Some(s.completed_at))
                                ),
                                None => format!(
                                    "{source_kind} → {}",
                                    cfg.format
                                        .target_path(&cfg.destination_root, &repo.gitlab_slug())
                                        .display()
                                ),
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
                                                .truncate()
                                                .child(sub),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(
                                            toggle_switch(
                                                SharedString::from(format!(
                                                    "local-repo-toggle-{repo_id}"
                                                )),
                                                repo.local_backup_enabled,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    let next = !this
                                                        .repositories
                                                        .iter()
                                                        .find(|r| r.id == repo_id)
                                                        .map(|r| r.local_backup_enabled)
                                                        .unwrap_or(true);
                                                    this.engine
                                                        .set_repository_local_backup(repo_id, next);
                                                    this.sync_from_engine();
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            secondary_button(
                                                SharedString::from(format!("snap-now-{repo_id}")),
                                                "Archive",
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.trigger_repo_job(
                                                        repo_id,
                                                        BackupRunKind::LocalSource,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        ),
                                )
                        })),
                ),
        )
        .into_any_element()
}

fn option_row(
    title: &str,
    desc: &str,
    id: &'static str,
    checked: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(Theme::text_primary())
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Theme::text_muted())
                        .child(desc.to_string()),
                ),
        )
        .child(toggle_switch(id, checked).on_click(on_click))
}
