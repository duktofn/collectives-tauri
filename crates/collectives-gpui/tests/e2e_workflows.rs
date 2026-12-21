//! End-to-end integration tests for the pure-Rust GPUI Collectives desktop application (`TASK-150`).
//!
//! Exercises full cross-subsystem orchestration through `CollectivesController`, `AppStore`,
//! `BackendRuntime`, `DocumentSession`, `CollectionsState`, `NavigationState`, `QuickNotesWorkspace`,
//! `ThemeEngine`, `ChartEditor`, `CustomTemplates`, `WikiLink` resolution, and safe-close barriers.

use collectives_gpui::app::{AUTOSAVE_DEBOUNCE_MS, CollectivesController, WikiLinkAction};
use collectives_gpui::dialogs::{
    ChartDraft, ChartKind, ChartSeriesDraft, ZipResolution, serialize_chart_draft,
};
use collectives_gpui::editor::{WikiLinkStatus, parse_markdown_blocks, parse_wikilink};
use collectives_gpui::state::{
    BackendRuntime, ClosePreparationOutcome, HistoryDirection, STARTUP_MAX_DELAY_MS, StartupWave,
    path_to_string,
};
use collectives_gpui::theme::{TemplateOpOutcome, apply_palette, builtin_themes};
use collectives_gpui::types::{DocumentConflictKind, ModalKind, QuickNoteSaveStatus, StartupStage};
use std::collections::HashMap;
use std::fs;
use std::time::{Duration, Instant};
use tauri_app_lib::application::domain::Settings;
use tauri_app_lib::platform_paths::AppPaths;

fn new_test_controller(temp: &tempfile::TempDir) -> CollectivesController {
    let paths = AppPaths::from_root(temp.path().join("app-data"));
    let runtime = BackendRuntime::initialize(paths).expect("runtime initializes");
    CollectivesController::new(runtime, true)
}

#[test]
fn e2e_1_progressive_startup_theme_hydration_and_corrupt_settings_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let app_root = temp.path().join("app-data");
    let paths = AppPaths::from_root(&app_root);

    // First run: apply a built-in inspired theme and verify startup snapshot caches it.
    {
        let runtime = BackendRuntime::initialize(paths.clone()).unwrap();
        let mut ctrl = CollectivesController::new(runtime, true);
        ctrl.run_startup_critical_path().unwrap();
        ctrl.run_all_startup_waves();
        assert!(ctrl.store.startup.elapsed_ms() < STARTUP_MAX_DELAY_MS);
        assert_eq!(ctrl.store.startup.progress.stage, StartupStage::Ready);

        let preset = builtin_themes()
            .into_iter()
            .find(|t| t.palette.is_some() && t.id != "default:dark" && t.id != "default:light")
            .expect("inspired preset theme exists");
        let themed = apply_palette(
            &ctrl.store.settings,
            preset.palette.as_ref().unwrap(),
            &preset.id,
        );
        ctrl.apply_settings_and_fonts(themed, HashMap::new(), HashMap::new())
            .unwrap();
        assert!(ctrl.store.cached_startup_theme.is_some());
    }

    // Second run: cached startup theme is applied before critical path; Waves 1-3 finish <1000ms.
    {
        let runtime = BackendRuntime::initialize(paths.clone()).unwrap();
        let mut ctrl = CollectivesController::new(runtime, true);
        assert!(ctrl.store.cached_startup_theme.is_some());
        ctrl.run_startup_critical_path().unwrap();
        assert!(!ctrl.store.startup.progress.blocking_shell);
        ctrl.run_startup_wave(StartupWave::Wave1EventsAndFonts);
        ctrl.run_startup_wave(StartupWave::Wave2WatchAndIdentity);
        ctrl.run_startup_wave(StartupWave::Wave3ValidationAndRecovery);
        assert!(ctrl.store.startup.is_finished());
        assert_eq!(ctrl.store.startup.progress.stage, StartupStage::Ready);
    }

    // Corrupt settings file triggers SettingsRecovery modal instead of silently overwriting.
    fs::write(paths.settings_path(), b"{ invalid json !!!").unwrap();
    {
        let runtime = BackendRuntime::initialize(paths.clone()).unwrap();
        let mut ctrl = CollectivesController::new(runtime, true);
        ctrl.run_startup_critical_path().unwrap();
        assert!(ctrl.store.settings_load_issue.is_some());
        assert_eq!(ctrl.store.active_modal, ModalKind::SettingsRecovery);

        // Unconfirmed save is rejected; confirmed recovery backs up file and clears issue.
        assert!(
            ctrl.store
                .save_settings(Settings::default(), false)
                .is_err()
        );
        let backup = ctrl.store.save_settings(Settings::default(), true).unwrap();
        assert!(backup.is_some());
        assert!(ctrl.store.settings_load_issue.is_none());
    }
}

#[test]
fn e2e_2_collection_create_note_edit_autosave_tabs_history_outline_and_backlinks() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let notes_dir = temp.path().join("notes");
    fs::create_dir_all(&notes_dir).unwrap();

    let col = ctrl
        .store
        .collections
        .create_collection(&ctrl.store.runtime.services, "Architecture")
        .unwrap();
    assert!(ctrl.store.open_collection(&col.id).unwrap());

    // Create two linked notes in the active collection.
    let alpha_id = ctrl
        .create_note_in_active_collection(
            "Alpha",
            Some(&notes_dir),
            "# Alpha\n\n## Overview\nSee [[Beta]].\n",
        )
        .unwrap();
    let beta_id = ctrl
        .create_note_in_active_collection("Beta", Some(&notes_dir), "# Beta\n\nTarget body.\n")
        .unwrap();

    // Tabs contain both notes; backlinks for Beta list Alpha.
    assert_eq!(ctrl.store.navigation.tabs.get_tabs(Some(&col.id)).len(), 2);
    assert_eq!(ctrl.store.navigation.active_backlinks.len(), 1);
    assert_eq!(ctrl.store.navigation.active_backlinks[0].entry_id, alpha_id);

    // Navigate back to Alpha (Alt+Left) and verify Outline headings.
    assert!(ctrl.store.navigate_history(HistoryDirection::Back).unwrap());
    assert_eq!(
        ctrl.store.selected_entry_id.as_deref(),
        Some(alpha_id.as_str())
    );
    assert_eq!(ctrl.store.navigation.active_outline.len(), 2);
    assert_eq!(ctrl.store.navigation.active_outline[0].text, "Alpha");
    assert_eq!(ctrl.store.navigation.active_outline[1].text, "Overview");

    // Live edit schedules 600ms debounced autosave and updates BLAKE3 version token on flush.
    let initial_token = ctrl.store.document.version_token.clone();
    let sk = ctrl.store.document.session_key();
    let t0 = Instant::now();
    assert!(ctrl.on_editor_content_changed(
        &sk,
        "# Alpha\n\n## Overview\nSee [[Beta]].\n\n### Added Section\n".into(),
        t0,
    ));
    assert!(ctrl.store.document.is_dirty);
    assert_eq!(ctrl.store.navigation.active_outline.len(), 3);
    assert!(
        ctrl.flush_autosave_if_due(t0 + Duration::from_millis(200))
            .is_none()
    );

    let save_res = ctrl
        .flush_autosave_if_due(t0 + Duration::from_millis(AUTOSAVE_DEBOUNCE_MS + 10))
        .expect("autosave due")
        .expect("autosave succeeded");
    assert!(save_res.written);
    assert_ne!(save_res.version_token, initial_token);
    assert!(!ctrl.store.document.is_dirty);

    // Forward history returns to Beta (Alt+Right).
    assert!(
        ctrl.store
            .navigate_history(HistoryDirection::Forward)
            .unwrap()
    );
    assert_eq!(
        ctrl.store.selected_entry_id.as_deref(),
        Some(beta_id.as_str())
    );
}

#[test]
fn e2e_3_wikilink_unique_ambiguous_missing_and_fragment_jump_resolution() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let dir_a = temp.path().join("folder_a");
    let dir_b = temp.path().join("folder_b");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    let col = ctrl
        .store
        .collections
        .create_collection(&ctrl.store.runtime.services, "Wiki")
        .unwrap();
    ctrl.store.open_collection(&col.id).unwrap();

    // Unique target with heading + alphanumeric block ID.
    ctrl.create_note_in_active_collection(
        "Guide",
        Some(&dir_a),
        "# Guide\n\nIntro\n\n## Installation\nSteps here ^install1\n",
    )
    .unwrap();

    // Ambiguous targets with same stem "Shared" in two folders.
    ctrl.create_note_in_active_collection("Shared", Some(&dir_a), "# Shared A\n")
        .unwrap();
    ctrl.create_note_in_active_collection("Shared", Some(&dir_b), "# Shared B\n")
        .unwrap();

    // Source note referencing unique, ambiguous, and missing targets.
    ctrl.create_note_in_active_collection(
        "Index",
        Some(&dir_a),
        "Links: [[Guide#Installation]], [[Guide#^install1]], [[Shared]], [[DoesNotExist]]",
    )
    .unwrap();

    // Verify WikiLink status map classifies Resolved / Ambiguous / Missing accurately.
    let status_map = ctrl.build_wikilink_status_map();
    assert_eq!(status_map.get("guide"), Some(&WikiLinkStatus::Resolved));
    assert_eq!(
        status_map.get("shared"),
        Some(&WikiLinkStatus::Ambiguous(2))
    );
    assert_eq!(
        status_map.get("doesnotexist"),
        Some(&WikiLinkStatus::Missing)
    );

    // Ambiguous target returns ChooseAmbiguous with both candidates.
    let ambig_token = parse_wikilink("[[Shared]]").unwrap();
    match ctrl.resolve_wikilink_action(&ambig_token).unwrap() {
        WikiLinkAction::ChooseAmbiguous { candidates, .. } => {
            assert_eq!(candidates.len(), 2);
        }
        other => panic!("expected ChooseAmbiguous, got {other:?}"),
    }

    // Missing target returns Missing.
    let missing_token = parse_wikilink("[[DoesNotExist]]").unwrap();
    assert!(matches!(
        ctrl.resolve_wikilink_action(&missing_token).unwrap(),
        WikiLinkAction::Missing { ref note_name } if note_name == "DoesNotExist"
    ));

    // Unique target with #Installation fragment navigates directly to line 5 (1-based).
    let heading_token = parse_wikilink("[[Guide#Installation]]").unwrap();
    match ctrl.resolve_wikilink_action(&heading_token).unwrap() {
        WikiLinkAction::OpenUnique { target_line, .. } => {
            assert_eq!(target_line, Some(5));
        }
        other => panic!("expected OpenUnique, got {other:?}"),
    }

    // Unique target with #^install1 fragment jumps to line 6 (1-based).
    let block_token = parse_wikilink("[[Guide#^install1]]").unwrap();
    match ctrl.resolve_wikilink_action(&block_token).unwrap() {
        WikiLinkAction::OpenUnique { target_line, .. } => {
            assert_eq!(target_line, Some(6));
        }
        other => panic!("expected OpenUnique, got {other:?}"),
    }
}

#[test]
fn e2e_4_chart_edit_session_key_guard_and_custom_template_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let notes_dir = temp.path().join("charts");
    fs::create_dir_all(&notes_dir).unwrap();

    let col = ctrl
        .store
        .collections
        .create_collection(&ctrl.store.runtime.services, "Metrics")
        .unwrap();
    ctrl.store.open_collection(&col.id).unwrap();

    let initial_md = "# Quarterly Report\n\n```chart\ntype: bar\ndata:\n  labels:\n    - Q1\n    - Q2\n  datasets:\n    - label: Revenue\n      data:\n        - 10\n        - 20\n```\n";
    ctrl.create_note_in_active_collection("Report", Some(&notes_dir), initial_md)
        .unwrap();

    // Locate the chart block's inner YAML byte range directly from the parsed block.
    let blocks = parse_markdown_blocks(&ctrl.store.document.current_content);
    let yaml_range = blocks
        .iter()
        .find_map(|b| match &b.kind {
            collectives_gpui::editor::MarkdownBlockKind::Chart { yaml_range, .. } => {
                Some(yaml_range.clone())
            }
            _ => None,
        })
        .expect("chart block parsed");

    let updated_draft = ChartDraft {
        kind: ChartKind::Line,
        title: "Updated Revenue".into(),
        labels: vec!["Q1".into(), "Q2".into(), "Q3".into()],
        series: vec![ChartSeriesDraft {
            id: "s1".into(),
            name: "Revenue".into(),
            values: vec!["15".into(), "25".into(), "40".into()],
            color: "#3b82f6".into(),
            colors: Vec::new(),
        }],
        legend: true,
        percentages: false,
    };
    let updated_yaml = serialize_chart_draft(&updated_draft).unwrap();

    // Stale session key is rejected (DEC-020).
    assert!(
        !ctrl
            .apply_chart_edit("stale:session", yaml_range.clone(), &updated_yaml)
            .unwrap()
    );

    // Matching session key splices YAML cleanly and persists to disk.
    let sk = ctrl.store.document.session_key();
    assert!(
        ctrl.apply_chart_edit(&sk, yaml_range, &updated_yaml)
            .unwrap()
    );
    assert!(
        ctrl.store
            .document
            .current_content
            .contains("Updated Revenue")
    );
    assert!(ctrl.store.document.current_content.contains("Q3"));
    assert!(!ctrl.store.document.is_dirty);

    // Save selection as custom template -> available immediately in editor slash menu list.
    let created = ctrl
        .create_custom_template(
            "Meeting Notes".into(),
            "## Agenda\n- [ ] Action item\n".into(),
        )
        .unwrap();
    assert!(matches!(created, TemplateOpOutcome::Created(_)));
    let editor_templates = ctrl.list_custom_templates_for_editor();
    assert_eq!(editor_templates.len(), 1);
    assert_eq!(editor_templates[0].name, "Meeting Notes");
    assert_eq!(editor_templates[0].revision, 1);
}

#[test]
fn e2e_5_external_file_conflict_and_keep_vs_reload_resolution() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let notes_dir = temp.path().join("conflicts");
    fs::create_dir_all(&notes_dir).unwrap();

    let col = ctrl
        .store
        .collections
        .create_collection(&ctrl.store.runtime.services, "Sync")
        .unwrap();
    ctrl.store.open_collection(&col.id).unwrap();

    ctrl.create_note_in_active_collection("Draft", Some(&notes_dir), "Initial version")
        .unwrap();
    let file_path = ctrl.store.document.open_file_path.clone().unwrap();

    // User edits locally (dirty buffer + recovery draft persisted).
    let sk = ctrl.store.document.session_key();
    ctrl.on_editor_content_changed(&sk, "Local user edit".into(), Instant::now());
    assert!(ctrl.store.document.is_dirty);

    // External tool modifies file on disk.
    fs::write(&file_path, "External disk edit").unwrap();

    // Attempting standard save detects external_change_conflict and preserves local draft.
    assert!(ctrl.save_active_document().is_err());
    assert_eq!(
        ctrl.store.document.conflict_kind,
        Some(DocumentConflictKind::File)
    );
    assert_eq!(ctrl.store.document.current_content, "Local user edit");

    // Option A: Overwrite disk with local draft after comparing versions.
    assert!(ctrl.overwrite_external_conflict().unwrap());
    assert_eq!(ctrl.store.document.conflict_kind, None);
    assert_eq!(fs::read_to_string(&file_path).unwrap(), "Local user edit");

    // Trigger second conflict and resolve via Option B: Reload disk and discard draft.
    let sk2 = ctrl.store.document.session_key();
    ctrl.on_editor_content_changed(&sk2, "Unwanted draft".into(), Instant::now());
    fs::write(&file_path, "Authoritative disk version").unwrap();
    assert!(ctrl.save_active_document().is_err());
    assert_eq!(
        ctrl.store.document.conflict_kind,
        Some(DocumentConflictKind::File)
    );

    assert!(ctrl.reload_external_conflict().unwrap());
    assert_eq!(ctrl.store.document.conflict_kind, None);
    assert!(!ctrl.store.document.is_dirty);
    assert_eq!(
        ctrl.store.document.current_content,
        "Authoritative disk version"
    );
}

#[test]
fn e2e_6_quick_notes_create_edit_debounced_cas_rename_switch_and_safe_close() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let repo = ctrl.store.runtime.services.quick_notes.clone();
    let ui = ctrl.store.runtime.ui_state_store.clone();

    // Open Quick Notes -> creates initial blank capture note.
    assert!(ctrl.store.quick_notes.open(&repo, &ui).unwrap());
    let first_id = ctrl.quick_note_active_state().unwrap().id;
    let key1 = ctrl.store.quick_notes.active_key;

    // Edit content and flush after 200ms debounce.
    assert!(
        ctrl.store
            .quick_notes
            .edit(&ui, "Scratchpad ideas\nLine 2".into(), None, key1)
    );
    let after_debounce = Instant::now() + Duration::from_millis(250);
    assert!(
        ctrl.store
            .quick_notes
            .tick_debounce(&repo, &ui, after_debounce)
    );
    let state1 = ctrl.quick_note_active_state().unwrap();
    assert_eq!(state1.status, QuickNoteSaveStatus::Saved);
    assert!(!state1.dirty);

    // Rename inline title (revision increments via CAS).
    assert!(
        ctrl.store
            .quick_notes
            .rename(&repo, &ui, Some("Daily Scratch"))
    );
    let renamed = ctrl.quick_note_active_state().unwrap();
    assert_eq!(renamed.title.as_deref(), Some("Daily Scratch"));
    assert!(renamed.revision > state1.revision);

    // Create second note, edit, switch back to first note, then close safely.
    assert!(ctrl.store.quick_notes.create(&repo, &ui).unwrap());
    let key2 = ctrl.store.quick_notes.active_key;
    assert!(
        ctrl.store
            .quick_notes
            .edit(&ui, "Second quick note".into(), None, key2)
    );
    assert!(
        ctrl.store
            .quick_notes
            .select(&repo, &ui, &first_id)
            .unwrap()
    );
    assert_eq!(
        ctrl.quick_note_active_state().unwrap().title.as_deref(),
        Some("Daily Scratch")
    );
    assert_eq!(ctrl.quick_note_summaries().len(), 2);

    assert!(ctrl.store.quick_notes.close(&repo, &ui));
    assert!(!ctrl.store.quick_notes.is_open);
}

#[test]
fn e2e_7_safe_close_barrier_blocks_on_operation_lease_then_flushes_dirty_buffers() {
    let temp = tempfile::tempdir().unwrap();
    let mut ctrl = new_test_controller(&temp);
    ctrl.run_startup_critical_path().unwrap();
    ctrl.run_all_startup_waves();

    let notes_dir = temp.path().join("close_test");
    fs::create_dir_all(&notes_dir).unwrap();

    let col = ctrl
        .store
        .collections
        .create_collection(&ctrl.store.runtime.services, "SafeClose")
        .unwrap();
    ctrl.store.open_collection(&col.id).unwrap();
    let note_entry_id = ctrl
        .create_note_in_active_collection("Note", Some(&notes_dir), "Before edit")
        .unwrap();
    let file_path = ctrl.store.document.open_file_path.clone().unwrap();

    // Dirty the active document without saving yet.
    let sk = ctrl.store.document.session_key();
    ctrl.on_editor_content_changed(&sk, "Flushed on safe close".into(), Instant::now());
    assert!(ctrl.store.document.is_dirty);

    // Also test ZIP export & import roundtrip while checking leases.
    let zip_path = temp.path().join("safeclose.zip");
    ctrl.export_collection_zip(&col.id, &path_to_string(&zip_path))
        .unwrap();
    assert!(zip_path.exists());

    // Holding an archive OperationLease blocks close.
    let lease = ctrl.store.leases.acquire("archive");
    assert_eq!(
        ctrl.try_prepare_close(Duration::from_millis(20)),
        ClosePreparationOutcome::BlockedByLeases(vec!["archive".into()])
    );
    // File not yet flushed while blocked by lease.
    assert!(ctrl.store.document.is_dirty);

    // Releasing the lease allows safe close and flushes dirty document to disk cleanly.
    lease.release();
    assert_eq!(
        ctrl.try_prepare_close(Duration::from_millis(50)),
        ClosePreparationOutcome::ReadyToClose
    );
    assert!(!ctrl.store.document.is_dirty);
    assert_eq!(
        fs::read_to_string(&file_path).unwrap(),
        "Flushed on safe close"
    );

    // Verify ZIP conflict preflight + ZipResolution::Rename roundtrip cleanly.
    ctrl.store
        .collections
        .rename_collection(&ctrl.store.runtime.services, &col.id, "SafeClose Orig")
        .unwrap();
    let extract_dir = temp.path().join("extracted_zip");
    fs::create_dir_all(&extract_dir).unwrap();
    fs::write(
        extract_dir.join(format!("{note_entry_id}.md")),
        "Pre-existing conflicting asset",
    )
    .unwrap();
    let conflicts = ctrl
        .store
        .collections
        .check_zip_conflicts(
            &ctrl.store.runtime.services,
            &path_to_string(&zip_path),
            &path_to_string(&extract_dir),
        )
        .unwrap();
    assert_eq!(conflicts.len(), 1);
    let mut resolutions: HashMap<String, ZipResolution> = HashMap::new();
    resolutions.insert(conflicts[0].conflict_id.clone(), ZipResolution::Rename);
    let imported = ctrl
        .import_collection_zip(
            &path_to_string(&zip_path),
            &path_to_string(&extract_dir),
            resolutions,
        )
        .unwrap();
    assert_eq!(imported.entries.len(), 1);
}
