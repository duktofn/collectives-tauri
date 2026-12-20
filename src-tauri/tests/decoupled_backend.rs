use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri_app_lib::application::domain::Entry;
use tauri_app_lib::application::services::{self, AppServices};
use tauri_app_lib::event_sink::{
    BackendEvent, ChannelEventSink, CollectionChangeKind, EventSink, FsEntryChangeKind,
};
use tauri_app_lib::fs_layer::file_identity::FileIdentityCache;
use tauri_app_lib::fs_layer::watcher::{WatchManager, WatchSpec, WatchState};
use tauri_app_lib::metadata::{MutationOperation, MutationRequest};
use tauri_app_lib::platform_paths::AppPaths;

#[test]
fn app_services_from_paths_initializes_and_emits_events_without_tauri() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(temp.path());
    let sink = Arc::new(ChannelEventSink::new());
    let rx = sink.subscribe();

    let services = AppServices::from_paths(&paths, Some(sink.clone() as Arc<dyn EventSink>))
        .expect("AppServices::from_paths should initialize in TempDir");

    // 1. Create collection -> CollectionChanged(Created)
    let collection = services::create_collection(&services, "GPUI Vault".into()).unwrap();
    let first = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(
        first,
        BackendEvent::CollectionChanged {
            ref collection_id,
            kind: CollectionChangeKind::Created
        } if collection_id == &collection.id
    ));

    // 2. Apply v2 mutation -> CollectionMetadataChangedV2
    let note_path = temp.path().join("welcome.md");
    std::fs::write(&note_path, "# Welcome\n").unwrap();
    let mutation = services::apply_collection_mutation_v2(
        &services,
        MutationRequest {
            collection_id: collection.id.clone(),
            expected_revision: 1,
            mutation_id: "mut-decoupled-1".into(),
            operation: MutationOperation::AddEntry {
                parent_path: vec![],
                entry: Entry::File {
                    id: "note-1".into(),
                    path: note_path.to_string_lossy().into_owned(),
                },
            },
        },
    )
    .unwrap();
    assert_eq!(mutation.revision, 2);
    let second = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(
        second,
        BackendEvent::CollectionMetadataChangedV2(ref delta)
            if delta.collection_id == collection.id && delta.revision == 2
    ));

    // 3. Save settings -> SettingsChanged
    let mut settings = services::load_settings_checked(&services).unwrap();
    settings.theme = "light".into();
    settings.font_scale = 1.15;
    services::save_settings(&services, settings.clone()).unwrap();
    let third = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(matches!(
        third,
        BackendEvent::SettingsChanged(ref updated) if updated.theme == "light"
    ));
    let reloaded = services::load_settings_checked(&services).unwrap();
    assert_eq!(reloaded.theme, "light");

    // 4. Templates & Quick Notes work purely through AppServices
    let tmpl =
        services::create_custom_template(&services, "Daily".into(), "# Daily".into()).unwrap();
    assert!(matches!(
        tmpl,
        tauri_app_lib::repositories::templates::CreateTemplateResult::Created { .. }
    ));
    let quick = services
        .quick_notes
        .create(Some("Scratch".into()), "Hello GPUI".into())
        .unwrap();
    assert_eq!(quick.revision, 1);

    // 5. FileIdentityCache works without AppHandle
    let id_cache = FileIdentityCache::new();
    services::initialize_identity_cache(&services, &id_cache, collection.id.clone()).unwrap();
}

#[test]
fn watch_manager_init_with_sink_delivers_file_modification_events() {
    let temp = tempfile::tempdir().unwrap();
    let watched_file = temp.path().join("watched.md");
    std::fs::write(&watched_file, "initial").unwrap();

    let sink = Arc::new(ChannelEventSink::new());
    let rx = sink.subscribe();

    let watch_state = WatchState(Arc::new(Mutex::new(WatchManager::new())));
    watch_state
        .0
        .lock()
        .unwrap()
        .init_with_sink(sink.clone() as Arc<dyn EventSink>)
        .unwrap();

    let paths = AppPaths::from_root(temp.path().join("app-data"));
    let services = AppServices::from_paths(&paths, Some(sink as Arc<dyn EventSink>)).unwrap();
    let cursor = services::sync_collection_watches(
        &services,
        &watch_state,
        "col-watch".into(),
        vec![WatchSpec {
            path: watched_file.clone(),
            entry_id: "entry-watched".into(),
            recursive: false,
        }],
    )
    .unwrap();
    assert_eq!(cursor.sequence, 0);

    // Trigger a real filesystem modification.
    std::fs::write(&watched_file, "updated content").unwrap();

    let mut saw_v2 = false;
    let mut saw_entry = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline && (!saw_v2 || !saw_entry) {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(BackendEvent::WatchChangesV2(batch)) if batch.collection_id == "col-watch" => {
                saw_v2 = true;
            }
            Ok(BackendEvent::FsEntryChanged(FsEntryChangeKind::Modified { entry_id, .. }))
                if entry_id == "entry-watched" =>
            {
                saw_entry = true;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }

    services::clear_watches(&services, &watch_state).unwrap();
    assert!(saw_v2, "Expected WatchChangesV2 event from WatchManager");
    assert!(
        saw_entry,
        "Expected FsEntryChanged::Modified event from WatchManager"
    );
}
