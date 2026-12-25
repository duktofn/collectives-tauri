## TASK-168 — Redesign Chart Editor dialog and preserve editor scroll position after chart edits

**State:** Done
**Current Step:** Done — Commit `c7eeb1b`

### Description
Fix two user-reported issues with chart editing: (1) editing a chart snapped the document scroll position back to the top of the file because `sync_editor_from_store` called `open_document` and reset `block_list_state`; (2) redesign `ChartEditorDialog` so live previews never clip/overflow or collide with controls (Pie/Doughnut labels, Bar X-axis labels, multi-series colors), add real interactive editing for series names, colors, row labels, and per-series data values, and polish visual hierarchy and buttons.

### Scope
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/app.rs`
- `crates/collectives-gpui/src/dialogs/chart_dialog.rs`

### Related
- `TASK-147`, `TASK-149`, `TASK-154`, `decisions.md → DEC-020`

### Requirements
- [x] Editing a chart updates the document in place without snapping the editor scroll position back to the top of the file
- [x] Chart Editor live preview cleanly contains Pie, Doughnut, Bar, Line, and Area charts (including multi-series Bar/Line/Area) with zero label overflow, clipping, or overlap onto adjacent controls
- [x] Chart Editor Visual tab provides real editable controls for chart type (segmented selector), title, toggles, series names & colors, and per-row labels & per-series numeric values, alongside the YAML tab
- [x] Header, cards, inputs, and Cancel / Save footer buttons are cleanly styled to match both dark and light themes; all Windows checks pass

### Steps
- [x] Step 1 — Add `EditorView::update_document_content_preserving_scroll` and update `CollectivesApp::sync_editor_from_store` to preserve `ListState` scroll position on same-session edits → verify: `clamp_preserved_list_offset_keeps_exact_scroll_and_clamps_bounds` passes
- [x] Step 2 — Redesign `ChartEditorDialog` (`chart_dialog.rs`) with overflow-free live preview, multi-series support, interactive series/data grid inputs, clickable color swatches, segmented type selector, and themed footer → verify: unit tests cover multi-series colors, axis abbreviation, validation, and YAML roundtrip
- [x] Step 3 — Run full Windows verification (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build -p collectives-gpui`) → verify: all checks pass

### Handoff
- Branch: `GPUI`
- Base commit: `c7eeb1b`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (`304/304` passed: `143` `collectives-gpui` including `clamp_preserved_list_offset_keeps_exact_scroll_and_clamps_bounds`, `multi_series_bar_preserves_distinct_series_colors_and_fixes_legacy_arrays`, and `abbreviates_unicode_axis_labels_without_panicking`, plus `161` `tauri-app`).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Implemented in-place scroll-preserving content sync in `EditorView`/`CollectivesApp` and full `ChartEditorDialog` redesign (overflow-free preview, multi-series colors & grouped bars, editable series/data table, clickable color swatches, segmented chart type selector, Cancel/Save themed footer); verified `fmt`, `clippy`, `304/304` tests, and `cargo build -p collectives-gpui`; committed `c7eeb1b`, marked Done.
