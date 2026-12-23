#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod components;
mod state;
mod text_field;
mod theme;
mod views;

use std::borrow::Cow;

use backfox_core::BackupEngine;
use gpui::{
    App, AssetSource, Bounds, SharedString, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use gpui_platform::application;
use tracing_subscriber::EnvFilter;

use crate::state::BackFoxApp;

const FOX_LOGO_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M3.5 3.2L8.6 7.4C9.6 7.1 10.8 6.9 12 6.9C13.2 6.9 14.4 7.1 15.4 7.4L20.5 3.2C20.9 2.9 21.5 3.2 21.4 3.7L20.1 11.4C20.8 12.6 21 13.9 20.5 15.1C19.6 17.3 16.4 19.6 12.6 21.1C12.2 21.3 11.8 21.3 11.4 21.1C7.6 19.6 4.4 17.3 3.5 15.1C3 13.9 3.2 12.6 3.9 11.4L2.6 3.7C2.5 3.2 3.1 2.9 3.5 3.2ZM8.8 13.2C9.5 13.2 10 12.7 10 12C10 11.3 9.5 10.8 8.8 10.8C8.1 10.8 7.6 11.3 7.6 12C7.6 12.7 8.1 13.2 8.8 13.2ZM15.2 13.2C15.9 13.2 16.4 12.7 16.4 12C16.4 11.3 15.9 10.8 15.2 10.8C14.5 10.8 14 11.3 14 12C14 12.7 14.5 13.2 15.2 13.2ZM12 18.2L13.7 16.2H10.3L12 18.2Z"/></svg>"#;

struct BackFoxAssets;

impl AssetSource for BackFoxAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        match path {
            "icons/fox.svg" => Ok(Some(Cow::Borrowed(FOX_LOGO_SVG))),
            _ => Ok(None),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        if path.is_empty() || path == "icons" {
            Ok(vec![SharedString::from("icons/fox.svg")])
        } else {
            Ok(vec![])
        }
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let engine = match BackupEngine::open_default() {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("Failed to initialize BackFox engine: {err}");
            std::process::exit(1);
        }
    };

    let use_blur = engine.config().ui.glass_blur;

    application()
        .with_assets(BackFoxAssets)
        .run(move |cx: &mut App| {
            cx.on_window_closed(|cx, _window_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1240.), px(780.)), cx);
            let engine_for_window = engine.clone();

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(940.), px(600.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("BackFox".into()),
                    appears_transparent: cfg!(target_os = "macos"),
                    traffic_light_position: if cfg!(target_os = "macos") {
                        Some(point(px(14.), px(15.)))
                    } else {
                        None
                    },
                }),
                window_background: if use_blur {
                    WindowBackgroundAppearance::Blurred
                } else {
                    WindowBackgroundAppearance::Opaque
                },
                ..Default::default()
            };

            cx.open_window(options, move |_, cx| {
                cx.new(|cx| BackFoxApp::new(engine_for_window, cx))
            })
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
