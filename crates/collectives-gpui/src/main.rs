#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use collectives_gpui::actions;
use collectives_gpui::app::{CollectivesApp, theme_tokens_from_startup_snapshot};
use collectives_gpui::assets::CollectivesAssets;
use collectives_gpui::state::BackendRuntime;
use collectives_gpui::theme::apply_theme_to_gpui;
use gpui_kit::{AppContext, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use tauri_app_lib::platform_paths::AppPaths;

fn main() {
    let paths =
        AppPaths::detect().expect("failed to resolve Collectives application data directory");
    let runtime = BackendRuntime::initialize(paths)
        .expect("failed to initialize Collectives backend services");

    // Read cached startup theme snapshot synchronously so the initial GPUI theme applies before first paint.
    let cached_snapshot = runtime.ui_state_store.load_startup_theme();

    gpui_kit::application()
        .with_assets(CollectivesAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::register_keybindings(cx);

            let initial_tokens = theme_tokens_from_startup_snapshot(cached_snapshot.as_ref(), true);
            apply_theme_to_gpui(&initial_tokens, cx);

            let bounds = WindowBounds::centered(size(px(1200.0), px(780.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some("Collectives".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..WindowOptions::default()
            };

            let runtime_for_window = runtime.clone();
            if let Err(error) = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| CollectivesApp::new(runtime_for_window, window, cx))
            }) {
                eprintln!("Failed to open Collectives main window: {error}");
            }
        });
}
