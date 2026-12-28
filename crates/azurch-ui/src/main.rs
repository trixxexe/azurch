#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod app;
mod settings;
mod theme;

use app::AzurchApp;
use azurch_core::AzurchEngine;
use gpui_kit::*;
use settings::AzurchSettings;
use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "azurch=info".into()),
        )
        .init();

    if !azurch_win32::ensure_single_instance() {
        return;
    }

    let loaded_settings = AzurchSettings::load();
    let custom_roots: Vec<PathBuf> = loaded_settings
        .custom_roots
        .iter()
        .map(PathBuf::from)
        .collect();

    let engine = Arc::new(AzurchEngine::new());
    engine.start_indexing(custom_roots);

    // Start native Windows Alt+Space global hotkey listener & system tray (no-op on Linux/macOS)
    let hotkey_rx = azurch_win32::start_global_hotkey_listener();
    azurch_win32::start_system_tray();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let engine_for_window = Arc::clone(&engine);
            let settings_for_window = loaded_settings.clone();
            let hotkey_for_window = hotkey_rx.clone();
            let window_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.0), px(800.0)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Azurch — Instant Azure Search".into()),
                    appears_transparent: false,
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(window_opts, cx, move |window, cx| {
                cx.new(|cx| {
                    AzurchApp::new(
                        engine_for_window,
                        settings_for_window,
                        hotkey_for_window,
                        window,
                        cx,
                    )
                })
            })
            .detach_and_log_err(cx);
        });
}
