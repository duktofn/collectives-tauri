//! Interactive integration tests for TASK-153:
//! real-time live-render Markdown (`orbital-mission-showcase.md`), standalone HTML
//! (`orbital-mission-dashboard.html`), tables, multi-series charts, WikiLinks with
//! hyphenated block IDs, task-checkbox mapping, and shell navigation/hover-reveal.

use collectives_gpui::app::CollectivesController;
use collectives_gpui::editor::chart::{ChartKind, parse_chart_spec, serialize_chart_spec};
use collectives_gpui::editor::commands::{can_format_document, format_document_source};
use collectives_gpui::editor::html_preview::sanitize_html_for_sandbox;
use collectives_gpui::editor::markdown::{
    MarkdownBlockKind, extract_outline_headings, find_task_checkbox_ranges,
    normalize_draft_on_exit, parse_markdown_blocks, resolve_raw_task_marker_range,
};
use collectives_gpui::editor::table::{
    TableAlignment, TableInlineStyle, TableLayoutMode, parse_table_cell_inline_runs,
};
use collectives_gpui::editor::view::{
    available_modes_for, initial_mode_for_document, is_render_refresh_visible,
};
use collectives_gpui::editor::wikilink::{
    WikiLinkStatus, find_fragment_line, find_wikilinks_outside_code,
    preprocess_markdown_for_text_view,
};
use collectives_gpui::shell::app_shell::HoverRevealState;
use collectives_gpui::shell::window_frame::can_format_document_path;
use collectives_gpui::state::BackendRuntime;
use collectives_gpui::types::{
    DocumentFileKind, EditorMode, WikiLinkFragment, is_html_preview_mode,
};
use std::path::Path;
use tauri_app_lib::application::services;
use tauri_app_lib::platform_paths::AppPaths;

fn showcase_md() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/samples/orbital-mission-showcase.md");
    std::fs::read_to_string(&path).expect("orbital-mission-showcase.md must exist")
}

fn showcase_html() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/samples/orbital-mission-dashboard.html");
    std::fs::read_to_string(&path).expect("orbital-mission-dashboard.html must exist")
}

#[test]
fn orbital_mission_showcase_parses_every_block_table_chart_wikilink_and_task() {
    let source = showcase_md();
    let blocks = parse_markdown_blocks(&source);

    let headings: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.kind, MarkdownBlockKind::Heading { .. }))
        .collect();
    let blockquotes: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.kind, MarkdownBlockKind::Blockquote { .. }))
        .collect();
    let hrs: Vec<_> = blocks
        .iter()
        .filter(|b| matches!(b.kind, MarkdownBlockKind::HorizontalRule))
        .collect();
    let tables: Vec<_> = blocks
        .iter()
        .filter_map(|b| match &b.kind {
            MarkdownBlockKind::Table(t) => Some(t),
            _ => None,
        })
        .collect();
    let code_langs: Vec<&str> = blocks
        .iter()
        .filter_map(|b| match &b.kind {
            MarkdownBlockKind::FencedCode { lang, closed, .. } => {
                assert!(*closed, "every code fence in showcase must close cleanly");
                Some(lang.as_str())
            }
            _ => None,
        })
        .collect();
    let charts: Vec<_> = blocks
        .iter()
        .filter_map(|b| match &b.kind {
            MarkdownBlockKind::Chart { yaml, closed, .. } => {
                assert!(*closed);
                Some(parse_chart_spec(yaml).expect("showcase chart YAML must parse cleanly"))
            }
            _ => None,
        })
        .collect();

    assert!(headings.len() >= 15, "expected H1..H6 headings in showcase");
    assert!(
        blockquotes
            .iter()
            .any(|b| matches!(b.kind, MarkdownBlockKind::Blockquote { depth: 2 })),
        "expected nested depth-2 blockquote"
    );
    assert!(hrs.len() >= 8, "expected --- and *** horizontal rules");
    assert_eq!(
        code_langs,
        vec!["typescript", "rust", "python", "sql", "json", "bash"]
    );

    // Table verification (4 columns -> FitContainer, alignments, inline Markdown cells)
    assert_eq!(tables.len(), 1);
    let table = tables[0];
    assert_eq!(table.column_count(), 4);
    assert_eq!(table.layout_mode(), TableLayoutMode::FitContainer);
    assert_eq!(
        table.alignments,
        vec![
            TableAlignment::Left,
            TableAlignment::Center,
            TableAlignment::Right,
            TableAlignment::Left,
        ]
    );
    assert_eq!(table.rows.len(), 4);

    let (bold_plain, bold_runs) = parse_table_cell_inline_runs(&table.rows[0][0].source);
    assert_eq!(bold_plain, "Điều hướng GNC");
    assert_eq!(
        bold_runs,
        vec![(0..bold_plain.len(), TableInlineStyle::Bold)]
    );

    let (mixed_plain, mixed_runs) = parse_table_cell_inline_runs(&table.rows[0][3].source);
    assert_eq!(mixed_plain, "Dự phòng kép A | B");
    assert!(
        mixed_runs
            .iter()
            .any(|(_, s)| *s == TableInlineStyle::Italic)
    );
    assert!(
        mixed_runs
            .iter()
            .any(|(_, s)| *s == TableInlineStyle::InlineCode)
    );

    let (strike_plain, strike_runs) = parse_table_cell_inline_runs(&table.rows[3][0].source);
    assert_eq!(strike_plain, "Cảm biến cũ v1");
    assert_eq!(
        strike_runs,
        vec![(0..strike_plain.len(), TableInlineStyle::Strikethrough)]
    );

    // All 5 chart kinds (`bar` multi-series, `line`, `area`, `pie`, `doughnut`)
    assert_eq!(charts.len(), 5);
    assert_eq!(
        charts.iter().map(|c| c.kind).collect::<Vec<_>>(),
        vec![
            ChartKind::Bar,
            ChartKind::Line,
            ChartKind::Area,
            ChartKind::Pie,
            ChartKind::Doughnut,
        ]
    );
    assert_eq!(
        charts[0].series.len(),
        2,
        "bar chart 7.1 must preserve both Chu kỳ ngày and Chu kỳ tối series"
    );

    // Task checkboxes
    let task_ranges = find_task_checkbox_ranges(&source);
    assert_eq!(task_ranges.len(), 6);

    // WikiLinks including hyphenated block ID `^core-telemetry`
    let wikilinks = find_wikilinks_outside_code(&source);
    assert_eq!(wikilinks.len(), 4);
    assert_eq!(
        wikilinks[1].token.fragment,
        Some(WikiLinkFragment::Heading("5. Bảng thông số quỹ đạo".into()))
    );
    assert_eq!(
        wikilinks[2].token.fragment,
        Some(WikiLinkFragment::Block("core-telemetry".into()))
    );
    assert_eq!(wikilinks[3].token.note_name, "Nhat-Ky-Chua-Ton-Tai");

    // Fragment navigation resolves both heading and hyphenated block ID
    assert!(
        find_fragment_line(
            &source,
            &WikiLinkFragment::Heading("5. Bảng thông số quỹ đạo".into())
        )
        .is_some()
    );
    assert!(
        find_fragment_line(&source, &WikiLinkFragment::Block("core-telemetry".into())).is_some()
    );

    // Preprocessed rendered view hides trailing ` ^core-telemetry` and converts all 4 wikilinks
    let rendered = preprocess_markdown_for_text_view(&source, |name| {
        if name == "orbital-mission-showcase" {
            WikiLinkStatus::Resolved
        } else {
            WikiLinkStatus::Missing
        }
    });
    assert!(!rendered.contains(" ^core-telemetry"));
    assert!(
        rendered
            .contains("collectives-wikilink://resolved/orbital-mission-showcase#^core-telemetry")
    );
    assert!(rendered.contains("Nhat-Ky-Chua-Ton-Tai ⚠"));

    // Raw HTML inside Markdown is NEVER treated as HTML preview
    assert!(!is_html_preview_mode(
        Some(DocumentFileKind::Markdown),
        Some("orbital-mission-showcase.md"),
        EditorMode::View
    ));
    assert!(extract_outline_headings(&source).len() >= 15);
}

#[test]
fn task_checkbox_mapping_survives_wikilink_expansion_and_crlf() {
    let raw = "- [ ] Review [[orbital-mission-showcase]] ^task1\r\n- [ ] Verify telemetry\r\n";
    let processed = preprocess_markdown_for_text_view(raw, |_| WikiLinkStatus::Resolved);
    let processed_ranges = find_task_checkbox_ranges(&processed);
    assert_eq!(processed_ranges.len(), 2);

    // Second checkbox shifted in byte offset after [[...]] expanded into a full markdown link
    assert_ne!(
        processed_ranges[1],
        find_task_checkbox_ranges(raw)[1],
        "preprocessed byte offsets differ after wikilink expansion"
    );

    let mapped = resolve_raw_task_marker_range(raw, &processed, processed_ranges[1].clone())
        .expect("must map preprocessed marker range back to exact raw checkbox");
    assert_eq!(&raw[mapped.clone()], "[ ]");
    assert_eq!(mapped, find_task_checkbox_ranges(raw)[1]);
}

#[test]
fn standalone_html_dashboard_sanitizes_head_style_script_and_enforces_read_source_modes() {
    let html = showcase_html();
    let path_str = "D:/Projects/Collectives/docs/samples/orbital-mission-dashboard.html";
    let path = Some(path_str);
    let kind = DocumentFileKind::classify_path(path_str).unwrap();
    assert_eq!(kind, DocumentFileKind::TextSource);

    // Opens immediately in Read (`View`), offers ONLY Read & Source (never Write)
    assert_eq!(
        initial_mode_for_document(kind, path, false, EditorMode::EditRender),
        EditorMode::View
    );
    let modes = available_modes_for(kind, path, false);
    assert_eq!(
        modes.iter().map(|m| m.label).collect::<Vec<_>>(),
        vec!["Read", "Source"]
    );
    assert!(is_html_preview_mode(Some(kind), path, EditorMode::View));
    assert!(!is_html_preview_mode(
        Some(kind),
        path,
        EditorMode::EditSource
    ));
    assert!(is_render_refresh_visible(
        Some(kind),
        path,
        EditorMode::View
    ));
    assert!(!is_render_refresh_visible(
        Some(kind),
        path,
        EditorMode::EditSource
    ));

    // Sanitizer strips <head>/<style>/<script> so CSS & <title> don't leak and script cannot run
    let clean = sanitize_html_for_sandbox(&html);
    assert!(!clean.contains("<script"));
    assert!(!clean.contains("<style"));
    assert!(!clean.contains("<head>"));
    assert!(!clean.contains("</head>"));
    assert!(!clean.contains("<title>"));
    assert!(!clean.contains("CẢNH BÁO: Script đã chạy ngoài dự kiến!"));
    assert!(clean.contains("<header class=\"hero\">"));
    assert!(clean.contains("Bảng Điều Khiển Sứ Mệnh Helios-7"));
    assert!(clean.contains("Script đã bị chặn an toàn ✓"));

    // Topbar format capability matches editor formatter for HTML & JSON only
    assert!(can_format_document_path(path_str));
    assert!(can_format_document(path_str));
    assert!(format_document_source(&html, path_str).is_ok());
    assert!(!can_format_document_path("notes.ts"));
    assert!(!can_format_document("notes.ts"));
}

#[test]
fn chart_yaml_splice_on_crlf_showcase_leaves_no_extra_blank_line_and_reparses() {
    let tmp = tempfile::tempdir().unwrap();
    let app_dir = tmp.path().join("appdata");
    let notes_dir = tmp.path().join("notes");
    std::fs::create_dir_all(&notes_dir).unwrap();

    let note_path = notes_dir.join("orbital-mission-showcase.md");
    std::fs::write(&note_path, showcase_md()).unwrap();

    let runtime = BackendRuntime::initialize(AppPaths::from_root(app_dir)).unwrap();
    let col = services::create_collection(&runtime.services, "Helios".into()).unwrap();
    let note_str = note_path.to_string_lossy().into_owned();
    let updated_entries =
        services::add_file_entries(&runtime.services, col.id.clone(), vec![note_str.clone()])
            .unwrap();
    let entry_id = match &updated_entries[0] {
        tauri_app_lib::collection::model::Entry::File { id, .. } => id.clone(),
        _ => panic!("expected file entry"),
    };

    let mut ctrl = CollectivesController::new(runtime, true);
    ctrl.run_startup_critical_path().unwrap();
    assert!(ctrl.store.open_collection(&col.id).unwrap());
    assert!(ctrl.store.select_entry(Some(entry_id)).unwrap());

    let content = ctrl.store.document.current_content.clone();
    let sk = ctrl.store.document.session_key();
    let blocks = parse_markdown_blocks(&content);
    let (yaml_range, yaml) = blocks
        .iter()
        .find_map(|b| match &b.kind {
            MarkdownBlockKind::Chart {
                yaml_range, yaml, ..
            } => Some((yaml_range.clone(), yaml.clone())),
            _ => None,
        })
        .expect("first chart block must exist");

    let mut spec = parse_chart_spec(&yaml).unwrap();
    spec.title = Some("Công suất cập nhật (W)".into());
    let new_yaml = serialize_chart_spec(&spec);

    assert!(ctrl.apply_chart_edit(&sk, yaml_range, &new_yaml).unwrap());

    let updated = std::fs::read_to_string(&note_path).unwrap();
    assert!(updated.contains("Công suất cập nhật (W)"));
    assert!(
        !updated.contains("\n\n```"),
        "splicing chart YAML must not insert an extra blank line before closing fence"
    );
    let reparsed_charts: Vec<_> = parse_markdown_blocks(&updated)
        .into_iter()
        .filter_map(|b| match b.kind {
            MarkdownBlockKind::Chart { yaml, .. } => Some(parse_chart_spec(&yaml).unwrap()),
            _ => None,
        })
        .collect();
    assert_eq!(reparsed_charts.len(), 5);
    assert_eq!(
        reparsed_charts[0].title.as_deref(),
        Some("Công suất cập nhật (W)")
    );
}

#[test]
fn hover_reveal_works_on_tall_1440p_viewport_and_dec002_draft_commits() {
    let mut hr = HoverRevealState::new(true, true);
    assert_eq!(
        hr.on_pointer_move(6.0, 1200.0, 1440.0, 292.0, 52.0, 1428.0),
        Some(true)
    );
    let rev = hr.reveal_generation;
    assert!(hr.complete_reveal(rev, 1440.0));
    assert!(hr.peeking);

    assert_eq!(
        hr.on_pointer_move(600.0, 1200.0, 1440.0, 292.0, 52.0, 1428.0),
        Some(false)
    );
    let hide = hr.hide_generation;
    assert!(hr.complete_hide(hide, 1440.0, 292.0, 52.0, 1428.0));
    assert!(!hr.peeking);

    // DEC-002 trailing-whitespace draft commits cleanly on cursor exit
    let draft = "**Helios-7 ** mission";
    let res = normalize_draft_on_exit(draft, 11, 14).expect("draft must normalize on exit");
    assert_eq!(res.new_text, "**Helios-7**  mission");
}
