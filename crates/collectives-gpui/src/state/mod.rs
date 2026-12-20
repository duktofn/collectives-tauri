use crate::platform::UiStateStore;
use std::sync::{Arc, Mutex};
use tauri_app_lib::application::services::AppServices;
use tauri_app_lib::event_sink::{ChannelEventSink, EventSink};
use tauri_app_lib::fs_layer::file_identity::FileIdentityCache;
use tauri_app_lib::fs_layer::watcher::{WatchManager, WatchState};
use tauri_app_lib::platform_paths::AppPaths;

/// Core backend handles shared across GPUI entities and windows.
#[derive(Clone)]
pub struct BackendRuntime {
    pub paths: AppPaths,
    pub services: AppServices,
    pub event_sink: Arc<ChannelEventSink>,
    pub watch_state: WatchState,
    pub identity_cache: Arc<FileIdentityCache>,
    pub ui_state_store: UiStateStore,
}

impl BackendRuntime {
    /// Bootstrap the pure-Rust backend runtime (transaction recovery, SQLite services, watcher, UI state).
    pub fn initialize(paths: AppPaths) -> Result<Self, String> {
        let collections_dir = paths.ensure_collections_dir()?;
        tauri_app_lib::collection::import_transaction::recover(&collections_dir)
            .map_err(|error| error.to_string())?;

        let event_sink = Arc::new(ChannelEventSink::new());
        let sink_trait: Arc<dyn EventSink> = event_sink.clone();
        let services = AppServices::from_paths(&paths, Some(sink_trait.clone()))?;

        let watch_manager = Arc::new(Mutex::new(WatchManager::new()));
        watch_manager
            .lock()
            .map_err(|_| "WatchManager mutex poisoned".to_string())?
            .init_with_sink(sink_trait)?;

        let ui_state_store = UiStateStore::from_app_paths(&paths);

        Ok(Self {
            paths,
            services,
            event_sink,
            watch_state: WatchState(watch_manager),
            identity_cache: Arc::new(FileIdentityCache::new()),
            ui_state_store,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_runtime_initializes_cleanly_in_temp_dir() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let collections = tauri_app_lib::application::services::get_collections(&runtime.services)
            .expect("collections query succeeds");
        assert!(collections.is_empty());
        assert_eq!(runtime.ui_state_store.load_ui_state().sidebar_width, 280.0);
    }
}
