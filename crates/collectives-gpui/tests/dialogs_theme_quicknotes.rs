//! Integration tests verifying TASK-154 spec compliance across:
//! - `dialogs/` (ModalStack, Announcer, QuickOpen, ContentSearch, ChartEditor, Recovery, ZipConflict)
//! - `theme/` (21 built-in themes WCAG contrast, validation, import/export, SettingsTab, TemplateManagerState)
//! - `quick_notes/` (geometry, display title, 7-state save status, safe-close barrier)

use std::collections::HashMap;

use collectives_gpui::dialogs::{
    AnnouncementPriority, Announcer, CHART_PREVIEW_DEBOUNCE_MS, CONTENT_SEARCH_DEBOUNCE_MS,
    CONTENT_SEARCH_PAGE_SIZE, ChartDraft, ChartKind, DRAWER_TOP_OFFSET,
    MODAL_LAYER_DEFERRED_PRIORITY, ModalPlacement, ModalStack, QUICK_OPEN_DEBOUNCE_MS,
    QUICK_OPEN_LIMIT, QuickOpenCandidate, RECOVERY_PREVIEW_MAX_CHARS, ZipConflictItem,
    ZipResolution, announcement_key, apply_bulk_zip_resolution, chart_draft_from_yaml,
    merge_bulk_zip_resolution, pie_shares, rank_quick_open_candidates, serialize_chart_draft,
    split_utf16_snippet_highlight, truncate_recovery_preview, validate_chart_draft,
    validate_zip_resolutions,
};
use collectives_gpui::platform::WindowPosition;
use collectives_gpui::quick_notes::{
    MonitorWorkArea, QUICK_NOTES_AUTOSAVE_MS, QUICK_NOTES_MARGIN, QUICK_NOTES_MIN_HEIGHT,
    QUICK_NOTES_MIN_WIDTH, can_safely_close_quick_note, compute_quick_notes_geometry,
    quick_note_display_title, quick_note_status_label,
};
use collectives_gpui::theme::{
    BUILTIN_THEME_COUNT, CustomTemplateRecord, DEFAULT_NOTE_WIDTH, DEFAULT_TAB_WIDTH,
    MAX_NOTE_WIDTH, MAX_TAB_WIDTH, MIN_NOTE_WIDTH, MIN_TAB_WIDTH, SettingsTab,
    TemplateConfirmation, TemplateManagerState, TemplateOpOutcome, accent_color_variables,
    builtin_themes, capture_theme, clamp_note_width, clamp_tab_width, contrast_ratio,
    find_duplicate_themes, normalize_accent_color, reset_settings_preserving_library,
    stable_settings_key, step_setting_value, validate_settings, validate_theme_export_json,
};
use collectives_gpui::types::QuickNoteSaveStatus;
use tauri_app_lib::settings::{CustomFont, CustomTheme, Settings};

#[test]
fn all_21_builtin_themes_match_spec_and_meet_wcag_aa_on_all_readable_tokens() {
    let themes = builtin_themes();
    assert_eq!(themes.len(), BUILTIN_THEME_COUNT);
    assert_eq!(BUILTIN_THEME_COUNT, 21);

    let expected_ids = [
        "default:dark",
        "default:light",
        "default:system",
        "default:pastel-dark",
        "default:pastel-light",
        "default:cerulean",
        "default:blues",
        "default:sicily",
        "default:ice-and-butter",
        "default:desert-nights",
        "default:viola",
        "default:luigi",
        "default:cove",
        "default:pinheiro",
        "default:holst",
        "default:embers",
        "default:luna",
        "default:sunset",
        "default:violet-dusk",
        "default:ocean",
        "default:marple",
    ];
    let actual_ids: Vec<&str> = themes.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(actual_ids, expected_ids);
    assert_eq!(themes[2].mode, "system");
    assert!(themes[2].palette.is_none());

    for theme in themes.iter().skip(3) {
        let p = theme.palette.as_ref().expect("inspired preset has palette");
        let bg = p.interface.background.as_deref().unwrap();
        let surface = p.interface.surface.as_deref().unwrap();
        let code_bg = p.code.background.as_deref().unwrap();

        for (label, fg) in [
            ("accent", p.accent.as_str()),
            ("text", p.interface.text.as_deref().unwrap()),
            ("muted", p.interface.secondary_text.as_deref().unwrap()),
        ] {
            assert!(
                contrast_ratio(fg, bg) >= 4.5,
                "{}: {label} vs bg contrast {:.2} < 4.5",
                theme.name,
                contrast_ratio(fg, bg)
            );
            assert!(
                contrast_ratio(fg, surface) >= 4.5,
                "{}: {label} vs surface contrast {:.2} < 4.5",
                theme.name,
                contrast_ratio(fg, surface)
            );
        }

        for note_key in [
            "colorBody",
            "colorH1",
            "colorH2",
            "colorH3",
            "colorH4",
            "colorLink",
            "colorLinkHover",
        ] {
            let fg = p.note.get(note_key).expect(note_key);
            assert!(
                contrast_ratio(fg, bg) >= 4.5,
                "{}: {note_key} vs bg contrast {:.2} < 4.5",
                theme.name,
                contrast_ratio(fg, bg)
            );
        }

        for (tok_name, fg) in [
            ("text", p.code.text.as_deref().unwrap()),
            ("keyword", p.code.keyword.as_deref().unwrap()),
            ("modifier", p.code.modifier.as_deref().unwrap()),
            ("type", p.code.r#type.as_deref().unwrap()),
            ("function", p.code.function.as_deref().unwrap()),
            ("variable", p.code.variable.as_deref().unwrap()),
            ("property", p.code.property.as_deref().unwrap()),
            ("string", p.code.string.as_deref().unwrap()),
            ("number", p.code.number.as_deref().unwrap()),
            ("comment", p.code.comment.as_deref().unwrap()),
            ("annotation", p.code.annotation.as_deref().unwrap()),
            ("macro", p.code.r#macro.as_deref().unwrap()),
            ("lineNumber", p.code.line_number.as_deref().unwrap()),
            (
                "activeLineNumber",
                p.code.active_line_number.as_deref().unwrap(),
            ),
        ] {
            assert!(
                contrast_ratio(fg, code_bg) >= 4.5,
                "{}: code.{tok_name} vs code_bg contrast {:.2} < 4.5",
                theme.name,
                contrast_ratio(fg, code_bg)
            );
        }
    }
}

#[test]
fn settings_tabs_bounds_validation_and_export_schema() {
    let tabs: Vec<&str> = SettingsTab::ALL.iter().map(|t| t.label()).collect();
    assert_eq!(tabs, vec!["Appearance", "Behavior", "Templates"]);

    assert_eq!(DEFAULT_NOTE_WIDTH, 760.0);
    assert_eq!(MIN_NOTE_WIDTH, 480.0);
    assert_eq!(MAX_NOTE_WIDTH, 1200.0);
    assert_eq!(clamp_note_width(Some(10.0)), 480.0);
    assert_eq!(clamp_note_width(Some(5000.0)), 1200.0);

    assert_eq!(DEFAULT_TAB_WIDTH, 160.0);
    assert_eq!(MIN_TAB_WIDTH, 100.0);
    assert_eq!(MAX_TAB_WIDTH, 280.0);
    assert_eq!(clamp_tab_width(None), 160.0);
    assert_eq!(clamp_tab_width(Some(20.0)), 100.0);
    assert_eq!(clamp_tab_width(Some(999.0)), 280.0);
    assert_eq!(step_setting_value(1.0, 1.0, 0.1, 0.05, 1), 1.05);

    assert_eq!(normalize_accent_color("#F0a"), Some("#ff00aa".into()));
    assert_eq!(
        accent_color_variables(Some("#111827"), true)
            .unwrap()
            .on_accent,
        "#ffffff"
    );
    assert_eq!(
        accent_color_variables(Some("#fde047"), false)
            .unwrap()
            .on_accent,
        "#000000"
    );

    let mut s = Settings::default();
    assert!(validate_settings(&s).is_ok());
    s.custom_themes = Some(vec![CustomTheme {
        id: "uuid-1".into(),
        name: "Mine".into(),
        palette: capture_theme(&s, true),
    }]);
    s.custom_fonts = Some(vec![CustomFont {
        family: "Fira Sans".into(),
        file_name: "Fira_Sans_400_normal.woff2".into(),
        weight: "400".into(),
        style: "normal".into(),
    }]);
    let reset = reset_settings_preserving_library(&s);
    assert_eq!(reset.theme, "dark");
    assert_eq!(reset.font_scale, 1.0);
    assert_eq!(reset.custom_themes.as_ref().map(Vec::len), Some(1));
    assert_eq!(reset.custom_fonts.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        stable_settings_key(&Settings::default()),
        stable_settings_key(&Settings {
            line_height: None,
            ..Default::default()
        })
    );
    assert!(
        find_duplicate_themes(&capture_theme(&Settings::default(), true), &[])
            .iter()
            .any(|(id, _)| id == "default:dark")
    );

    let bad_ext = serde_json::json!({
        "settings": { "theme": "dark", "fontScale": 1.0 },
        "fonts": [{
            "family": "X",
            "fileName": "font.exe",
            "weight": "400",
            "style": "normal",
            "base64Data": "YQ=="
        }]
    })
    .to_string();
    assert!(validate_theme_export_json(&bad_ext).is_err());

    let missing_b64 = serde_json::json!({
        "settings": { "theme": "dark", "fontScale": 1.0 },
        "fonts": [{
            "family": "X",
            "fileName": "font.woff2",
            "weight": "400",
            "style": "normal",
            "base64Data": "   "
        }]
    })
    .to_string();
    assert!(validate_theme_export_json(&missing_b64).is_err());
}

#[test]
fn template_manager_cas_covers_rename_conflict_and_stale_draft_preservation() {
    let mut state = TemplateManagerState::default();
    let src = CustomTemplateRecord {
        id: "t-src".into(),
        name: "Alpha".into(),
        content: "# Alpha".into(),
        revision: 2,
    };
    let tgt = CustomTemplateRecord {
        id: "t-tgt".into(),
        name: "Beta".into(),
        content: "# Beta".into(),
        revision: 5,
    };
    state.choose(Some(src.clone()));
    state.name = "Beta".into();

    state.apply_outcome(TemplateOpOutcome::ConflictRename {
        source: src.clone(),
        target: tgt.clone(),
    });
    assert!(matches!(
        &state.confirmation,
        Some(TemplateConfirmation::RenameReplace { source, target })
            if source.revision == 2 && target.revision == 5
    ));
    assert!(state.take_confirmation().is_some());
    assert!(state.confirmation.is_none());

    state.content = "# Local draft".into();
    state.apply_outcome(TemplateOpOutcome::Stale);
    assert_eq!(state.content, "# Local draft");
    assert_eq!(
        state.error.as_deref(),
        Some(
            "This template changed or was deleted. Review the latest version before trying again. Your draft is kept."
        )
    );
}

#[test]
fn modal_stack_announcer_and_search_constants_match_spec() {
    assert_eq!(QUICK_OPEN_DEBOUNCE_MS, 140);
    assert_eq!(QUICK_OPEN_LIMIT, 40);
    assert_eq!(CONTENT_SEARCH_DEBOUNCE_MS, 300);
    assert_eq!(CONTENT_SEARCH_PAGE_SIZE, 20);
    assert_eq!(RECOVERY_PREVIEW_MAX_CHARS, 12_000);
    assert_eq!(CHART_PREVIEW_DEBOUNCE_MS, 120);

    let mut stack = ModalStack::new();
    stack.acquire(None);
    stack.on_backdrop_pointer_down(true);
    assert!(!stack.should_close_on_backdrop_click(true, false));
    stack.on_backdrop_pointer_down(false);
    assert!(!stack.should_close_on_backdrop_click(true, true));
    stack.on_backdrop_pointer_down(false);
    assert!(stack.should_close_on_backdrop_click(true, false));
    assert!(!ModalStack::should_close_on_escape(true));
    assert!(ModalStack::should_close_on_escape(false));

    let mut ann = Announcer::new();
    assert_eq!(announcement_key("save", "a.md", "1:1"), "save|a.md|1:1");
    assert!(!ann.polite("Saving draft", "s1", false));
    assert!(!ann.polite("Opened", "s2", true));
    assert!(ann.alert("Save conflict", "c1", false));
    assert!(!ann.alert("Save conflict", "c1", false));
    assert_eq!(ann.drain()[0].priority, AnnouncementPriority::Assertive);

    let cands = vec![
        QuickOpenCandidate {
            entry_id: "1".into(),
            display_name: "Alpha Guide".into(),
            path: "/docs/alpha.md".into(),
            entry_type: "file".into(),
        },
        QuickOpenCandidate {
            entry_id: "2".into(),
            display_name: "Alpha".into(),
            path: "/alpha.md".into(),
            entry_type: "file".into(),
        },
    ];
    let ranked = rank_quick_open_candidates(&cands, "alpha", QUICK_OPEN_LIMIT);
    assert_eq!(ranked[0].entry_id, "2");
    assert_eq!(
        split_utf16_snippet_highlight("😀 hi there", 3, 5),
        ("😀 ".into(), "hi".into(), " there".into())
    );
}

#[test]
fn chart_yaml_rejects_mixed_types_and_validates_all_kinds() {
    let mixed = r#"
type: bar
data:
  labels: [A, B]
  datasets:
    - type: line
      label: S1
      data: [1, 2]
"#;
    assert!(chart_draft_from_yaml(mixed).is_err());

    let obj_data = r#"
type: line
data:
  labels: [A]
  datasets:
    - label: S1
      data:
        - x: 1
          y: 2
"#;
    assert!(chart_draft_from_yaml(obj_data).is_err());

    for kind in [
        ChartKind::Bar,
        ChartKind::Line,
        ChartKind::Area,
        ChartKind::Pie,
        ChartKind::Doughnut,
    ] {
        let draft = ChartDraft {
            kind,
            title: "Sales".into(),
            ..Default::default()
        };
        assert!(validate_chart_draft(&draft).is_ok());
        let yaml = serialize_chart_draft(&draft).unwrap();
        assert_eq!(chart_draft_from_yaml(&yaml).unwrap().kind, kind);
    }

    let mut neg_doughnut = ChartDraft {
        kind: ChartKind::Doughnut,
        ..Default::default()
    };
    neg_doughnut.series[0].values[0] = "-1".into();
    assert!(validate_chart_draft(&neg_doughnut).is_err());
    assert_eq!(pie_shares(&[0.0, 0.0]), vec![0.0, 0.0]);
}

#[test]
fn zip_bulk_merge_preserves_valid_selections_on_disallowed_items() {
    let conflicts = vec![
        ZipConflictItem {
            conflict_id: "c1".into(),
            entry_id: "e1".into(),
            display_name: "a.md".into(),
            target_path: "/a.md".into(),
            origin_members: vec!["a.md".into()],
            allowed_resolutions: vec![ZipResolution::Overwrite, ZipResolution::Skip],
            kind: "file".into(),
        },
        ZipConflictItem {
            conflict_id: "c2".into(),
            entry_id: "e2".into(),
            display_name: "b.md".into(),
            target_path: "/b.md".into(),
            origin_members: vec!["b.md".into()],
            allowed_resolutions: vec![ZipResolution::Rename, ZipResolution::Skip],
            kind: "file".into(),
        },
    ];

    let mut chosen = HashMap::new();
    chosen.insert("c2".to_string(), ZipResolution::Rename);

    // Merging bulk Overwrite updates c1 while preserving c2's Rename choice.
    let merged = merge_bulk_zip_resolution(&chosen, &conflicts, ZipResolution::Overwrite);
    assert_eq!(merged.get("c1"), Some(&ZipResolution::Overwrite));
    assert_eq!(merged.get("c2"), Some(&ZipResolution::Rename));
    assert!(validate_zip_resolutions(&conflicts, &merged).is_ok());

    // Replacing without merge leaves c2 unset and fails validation.
    let replaced = apply_bulk_zip_resolution(&conflicts, ZipResolution::Overwrite);
    assert!(!replaced.contains_key("c2"));
    assert!(validate_zip_resolutions(&conflicts, &replaced).is_err());

    let (trunc, did_truncate) =
        truncate_recovery_preview(&"x".repeat(RECOVERY_PREVIEW_MAX_CHARS + 10));
    assert!(did_truncate);
    assert_eq!(trunc.chars().count(), RECOVERY_PREVIEW_MAX_CHARS);
}

#[test]
fn quick_notes_geometry_title_status_and_close_barrier_match_spec() {
    assert_eq!(QUICK_NOTES_AUTOSAVE_MS, 200);
    assert_eq!(QUICK_NOTES_MIN_WIDTH, 280.0);
    assert_eq!(QUICK_NOTES_MIN_HEIGHT, 260.0);
    assert_eq!(QUICK_NOTES_MARGIN, 8.0);

    let m = MonitorWorkArea {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let g = compute_quick_notes_geometry(Some(WindowPosition { x: 0.0, y: 0.0 }), &[m], m);
    assert_eq!(g.x, 8.0);
    assert_eq!(g.y, 8.0);
    assert_eq!(g.width, 480.0);
    assert_eq!(g.height, 540.0);

    assert_eq!(quick_note_display_title(None, "\n  Idea \nMore"), "Idea");
    assert_eq!(quick_note_display_title(Some(" "), " "), "Untitled");
    assert_eq!(
        quick_note_status_label(QuickNoteSaveStatus::Conflict, true, true),
        ("Save conflict", true)
    );
    assert_eq!(
        quick_note_status_label(QuickNoteSaveStatus::Unsafe, false, true),
        ("Not yet safe — save needed", false)
    );
    assert!(can_safely_close_quick_note(
        QuickNoteSaveStatus::Saved,
        false,
        false
    ));
    assert!(!can_safely_close_quick_note(
        QuickNoteSaveStatus::Conflict,
        false,
        false
    ));
    assert!(!can_safely_close_quick_note(
        QuickNoteSaveStatus::Missing,
        false,
        false
    ));
}

#[test]
fn modal_placement_and_z_order_sit_above_tooltips_and_below_popups() {
    assert_eq!(ModalPlacement::default(), ModalPlacement::Centered);
    assert_ne!(ModalPlacement::Centered, ModalPlacement::RightDrawer);
    assert_eq!(DRAWER_TOP_OFFSET, 41.0);
    // Strictly above chart tooltip deferred priority (0) and below gpui_base::POPUP_PRIORITY (100).
    const {
        assert!(MODAL_LAYER_DEFERRED_PRIORITY > 0);
        assert!(MODAL_LAYER_DEFERRED_PRIORITY < 100);
    }
}
