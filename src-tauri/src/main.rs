// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "tauri-runtime")]
fn main() {
    tauri_app_lib::run()
}

#[cfg(not(feature = "tauri-runtime"))]
fn main() {
    eprintln!(
        "tauri-app binary requires `--features tauri-runtime`; run `collectives-gpui` for the native GPUI frontend."
    );
}
