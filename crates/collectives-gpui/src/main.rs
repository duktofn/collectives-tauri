#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use collectives_gpui::actions;
use collectives_gpui::assets::CollectivesAssets;
use collectives_gpui::shell::CollectivesShellView;
use collectives_gpui::state::BackendRuntime;
use gpui_kit::{AppContext, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use tauri_app_lib::platform_paths::AppPaths;

fn main() {
    let paths =
        AppPaths::detect().expect("failed to resolve Collectives application data directory");
    let runtime = BackendRuntime::initialize(paths)
        .expect("failed to initialize Collectives backend services");

    gpui_kit::application()
        .with_assets(CollectivesAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::register_keybindings(cx);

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
            if let Err(error) = gpui_kit::open_window(options, cx, move |_window, cx| {
                cx.new(|_| CollectivesShellView::new(runtime_for_window))
            }) {
                eprintln!("Failed to open Collectives main window: {error}");
            }
        });
}
