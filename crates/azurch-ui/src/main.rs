#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod actions;
mod app;
mod events;
mod file_manager_actions;
mod icons;
mod keyboard;
mod preview_actions;
mod settings;
mod shell_actions;
mod state;
mod theme;
mod views;
mod widgets;

use app::AzurchApp;
use azurch_core::AzurchEngine;
use gpui_kit::*;
use icons::AzurchAssets;
use settings::AzurchSettings;
use std::path::PathBuf;
use std::sync::Arc;
use theme::AzurchPalette;

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = dirs::data_local_dir().or_else(dirs::cache_dir) {
            let log_dir = dir.join("Azurch");
            let _ = std::fs::create_dir_all(&log_dir);
            let log_path = log_dir.join("crash.log");
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_path)
            {
                use std::io::Write;
                let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
                let bt = std::backtrace::Backtrace::force_capture();
                let _ = writeln!(f, "[{ts}] PANIC: {info}\n{bt}\n---");
            }
        }
        default_hook(info);
    }));
}

fn main() {
    install_panic_hook();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "azurch=info".into()),
        )
        .init();

    let initial_folder_arg: Option<String> = std::env::args().nth(1).and_then(|arg| {
        let p = PathBuf::from(&arg);
        p.exists().then_some(arg)
    });

    if !azurch_win32::ensure_single_instance_with_arg(initial_folder_arg.as_deref()) {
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

    let hotkey_rx = azurch_win32::start_global_hotkey_listener();
    let tray_rx = azurch_win32::start_system_tray();

    gpui_kit::application()
        .with_assets(AzurchAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let initial_palette = AzurchPalette::for_theme_with(
                loaded_settings.theme,
                loaded_settings.backdrop,
                loaded_settings.use_system_accent,
            );
            let initial_backdrop = loaded_settings.backdrop;
            let engine_for_window = Arc::clone(&engine);
            let settings_for_window = loaded_settings.clone();
            let hotkey_for_window = hotkey_rx.clone();
            let tray_for_window = tray_rx.clone();
            let init_folder_for_window = initial_folder_arg.clone();
            let window_background = match initial_backdrop {
                settings::BackdropMode::Solid => WindowBackgroundAppearance::Opaque,
                settings::BackdropMode::Mica => WindowBackgroundAppearance::MicaBackdrop,
                settings::BackdropMode::Acrylic => WindowBackgroundAppearance::Blurred,
            };
            let window_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.0), px(800.0)),
                    cx,
                ))),
                window_background,
                titlebar: Some(TitlebarOptions {
                    title: Some("Azurch".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(window_opts, cx, move |window, cx| {
                initial_palette.sync_platform(initial_backdrop, Some(window), cx);
                cx.new(|cx| {
                    let mut app = AzurchApp::new(
                        engine_for_window,
                        settings_for_window,
                        hotkey_for_window,
                        tray_for_window,
                        window,
                        cx,
                    );
                    if let Some(dir) = init_folder_for_window {
                        app.browse_folder_in_fm(dir, cx);
                    }
                    app
                })
            })
            .detach_and_log_err(cx);
        });
}
