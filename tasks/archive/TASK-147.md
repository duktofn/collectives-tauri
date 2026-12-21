## TASK-147 — Implement GPUI rich Markdown, code, GFM table, YAML chart, and HTML editor engine

**State:** Done
**Current Step:** Complete

### Description
Implement the complete GPUI editor subsystem in `crates/collectives-gpui/src/editor/` per `docs/gpui-spec/02-editor-engine.md` using built-in `gpui-component` primitives (`TextView::markdown`, `TextView::html`, `BarChart`/`LineChart`/`AreaChart`/`PieChart`, `Table`, and `Editor`/`EditorState`/`InputHighlighter`): real-time live render while editing (`EditRender` Write mode), `View` (Read), `EditSource` (Source), standalone HTML Read preview (never rendering HTML inside Markdown), `DEC-001`/`DEC-002` active inline Markdown reveal & trailing-whitespace draft projection, full keyboard shortcut & delimiter-pairing matrix + Smart URL Paste, 94-extension + 15-custom-grammar syntax highlighting & copy-code button, interactive GFM tables (`1–4` col fit, `5+` scroll, hover `+`/`−`), YAML/JSON `chart` blocks, slash/custom-template autocomplete, and WikiLink decorations/hover preview.

### Scope
- `crates/collectives-gpui/src/editor/`

### Related
- `docs/gpui-spec/02-editor-engine.md`, `decisions.md → DEC-001, DEC-002, DEC-018..DEC-022, DEC-026`, `TASK-145`

### Requirements
- [x] All editor modes, formatting/input rules, tables, charts, HTML preview, slash/templates, and WikiLinks from `02-editor-engine.md` implemented using `gpui-component` built-ins and tested in `crates/collectives-gpui/src/editor/`

### Steps
- [x] Step 1 — Implement `crates/collectives-gpui/src/editor/` subsystems and unit tests → verify: `cargo test -p collectives-gpui editor::` (35/35 pass) and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `c3048ad`
- Uncommitted files: none
- Next action: Completed. Wire into root application in TASK-150.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0`, MSVC):
- `cargo test -p collectives-gpui editor::`: 35 passed, 0 failed across `markdown`, `commands`, `highlight`, `table`, `chart`, `html_preview`, `slash_menu`, `wikilink`, and `view`.
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings, 0 errors.

### Log
- 2026-12-20 — Defined after TASK-145 (`893b2c8`) and set Paused at user request.
- 2026-12-21 — Resumed as On-Going for parallel Wave 2 using `Gemini Neon (High)`.
- 2026-12-21 — Verified 35/35 tests + 0 clippy warnings and committed. Marked Done.
