## TASK-169 — Make editor scrollbar faithfully reflect full document length

**State:** Done
**Current Step:** Done — Commit `070b464`

### Description
`EditorView` used lazy `gpui::ListState` measurement without `.measure_all()`, causing the vertical scrollbar thumb to appear oversized on initial load and shrink/jump as blocks were scrolled into view. Measure all blocks up front for documents up to 400 blocks, fall back to a content-derived uniform height estimate for huge documents, remeasure on typography/width changes, and attach a tracked vertical scrollbar to standalone HTML preview.

### Scope
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/editor/html_preview.rs`

### Related
- `TASK-159`, `TASK-165`, `TASK-168`

### Requirements
- [x] Markdown Write and Read modes show a vertical scrollbar thumb faithfully proportional to the entire file length from the first frame
- [x] Huge documents (>400 blocks) still get a faithful proportional initial scrollbar via estimated average block height without blocking frame 1
- [x] Typography/width setting changes remeasure the list so scrollbar proportions stay accurate
- [x] Standalone HTML preview renders a tracked vertical scrollbar matching the full HTML document height

### Steps
- [x] Step 1 — Add `MEASURE_ALL_BLOCK_LIMIT`, `estimate_average_block_height`, and `sync_block_list_state` in `editor/view.rs`, wire `html_scroll_handle` in `editor/html_preview.rs` and `editor/view.rs`, and add unit tests → verify: `cargo fmt`, `cargo clippy`, `cargo test --workspace`, and `cargo build -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `070b464`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (`305/305` passed: `144` `collectives-gpui` including `estimate_average_block_height_reflects_headings_charts_and_tables` and `clamp_preserved_list_offset_keeps_exact_scroll_and_clamps_bounds`, plus `161` `tauri-app`).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Enabled eager `ListState::measure_all()` up to `MEASURE_ALL_BLOCK_LIMIT` (`400`) with content-derived `with_uniform_item_height` estimate above 400 blocks, remeasured on layout token changes, wired `html_scroll_handle` + `Scrollbar::vertical` for standalone HTML preview, and verified `fmt`, `clippy`, `305/305` tests, and `cargo build -p collectives-gpui`; committed `070b464`, marked Done.
