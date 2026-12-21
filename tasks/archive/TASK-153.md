## TASK-153 — Verify and polish interactive live-render Write mode, tables, charts, HTML preview, and shell navigation on real documents

**State:** Done
**Current Step:** Completed

### Description
After `TASK-152` resolved the startup crash/skeleton issue, perform deep end-to-end interactive verification and polish of the core GPUI shell and real-time live-render editor (`TextView::markdown`, `TextView::html`, `InteractiveTableWidget`, `ChartBlockView`, `Editor`/`EditorState`, `DEC-001` inline delimiter reveal, `DEC-002` whitespace draft projection, and 94-extension syntax highlighting) on real showcase files. **Assigned tier:** `Gemini Neon (High)`.

### Scope
- `crates/collectives-gpui/src/editor/`
- `crates/collectives-gpui/src/shell/`
- `crates/collectives-gpui/src/sidebar/`
- `crates/collectives-gpui/src/app.rs`
- `crates/collectives-gpui/tests/editor_shell_interactive.rs`

### Related
- `docs/gpui-spec/02-editor-engine.md`, `docs/gpui-spec/03-shell-sidebar-navigation.md`, `TASK-147`, `TASK-148`, `TASK-152`, `decisions.md → DEC-001, DEC-002, DEC-018, DEC-026, DEC-027`

### Requirements
- [x] All shell, topbar tab, hover-reveal sidebar (`65ms`/`200ms`), `FileTree`, `CollectionPicker`, `Outline`/`Backlinks`, and floating `EditorModeSwitcher` controls respond cleanly to mouse clicks and keyboard shortcuts without hit-box occlusion
- [x] `docs/samples/orbital-mission-showcase.md` renders and edits smoothly in real-time `Write` (`EditRender`), `Read` (`View`), and `Source` (`EditSource`) modes (headings, lists, blockquotes, task checkboxes, code copy button, 1–4 col & 5+ col GFM tables, bar/line/area/pie/doughnut YAML charts, `/` slash commands, and WikiLinks)
- [x] `docs/samples/orbital-mission-dashboard.html` opens immediately in `Read` (`TextView::html`) and toggles cleanly with `Source` without offering `Write`

### Steps
- [x] Step 1 — Audit and test interactive hit-testing, layout bounds, scrolling, and live block activation across `shell/`, `sidebar/`, and `editor/` using the showcase Markdown & HTML documents → verify: hit-box/click propagation, task checkbox WikiLink offset mapping, hyphenated block IDs, CRLF ghost 5th table column, inline table cell Markdown formatting, multi-series charts, HTML preview sanitization & light style, hover-reveal z-order & viewport height, focus-isolated tree keyboard nav, and inline group `InputState` all fixed and tested
- [x] Step 2 — Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and live binary verification → verify: all checks pass with zero warnings

### Handoff
- Branch: `GPUI`
- Base commit: `8445fdf`
- Uncommitted files: none
- Next action: Completed and archived; follow-up UX/perf polish tracked in `TASK-156`.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (283/283 passed: 123 `collectives-gpui` including 5 new tests in `tests/editor_shell_interactive.rs`, plus 160 `tauri-app`).
- Live binary interactive Win32 smoke verification on `orbital-mission-showcase.md` and `orbital-mission-dashboard.html` (`1200x780`, `exit=RUNNING`, `stderr=0`, temp dirs cleaned).

### Log
- 2026-12-21 — Created as part of GPUI frontend migration handoff.
- 2026-12-21 — Started (`On-Going`) after `TASK-152` committed (`3f66fda`), reusing Neon High subagent `94255575-2195-48ab-8463-b41fcf230e86`.
- 2026-12-21 — Verified across workspace checks and live binary smoke tests; committed as `8445fdf`. Marked `Done` and archived.
