## TASK-159 — Fix Write-mode active line indentation/scroll, smooth Outline scroll, and persistent low-FPS lag

**State:** Done
**Current Step:** Completed

### Description
Follow up on remaining editor and performance issues reported in `USER_REVIEW.md` after `TASK-156`: active line in Write mode still shifts indentation and remains scrollable instead of matching Obsidian (`Pasted image 20261221175101.png`, `175124.png`, `175302.png`), Outline clicks snap instead of scrolling smoothly/quickly, and low-FPS lag persists.

### Scope
- `crates/collectives-gpui/src/editor/markdown.rs`
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/app.rs`

### Related
- `USER_REVIEW.md`, `TASK-156`, `decisions.md → DEC-001, DEC-002`

### Requirements
- [x] Write-mode active line keeps the exact same indentation/height as its rendered state and is NOT scrollable (Obsidian parity: `Pasted image 20261221175101.png` → `175124.png` vs expected `175302.png`)
- [x] Clicking an item in the Outline scrolls quickly and smoothly to that line instead of snapping
- [x] Eliminate persistent low-FPS lag by virtualizing Markdown block rendering with `gpui::list` (`ListState`) so off-screen blocks/charts/tables are not rebuilt/laid out on every scroll or typing frame

### Steps
- [x] Step 1 — Replace `EditorState` active block with auto-grow `TextareaState` (zero gutter shift, zero internal scroll, theme-matched inline code/marker decorations) → verify: unit/integration tests pass
- [x] Step 2 — Virtualize Write & Read Markdown surfaces with `ListState` and add 200ms cubic ease-out smooth Outline scroll → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace` pass

### Handoff
- Branch: `GPUI`
- Base commit: `7b5ebd8`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (294/294 passed: 133 `collectives-gpui` including `smooth_scroll_interpolates_monotonically_and_lands_exactly_on_target`, plus 161 `tauri-app`).
- Commit: `7b5ebd8`.

### Log
- 2026-12-22 — Created from `USER_REVIEW.md` as follow-up to paused `TASK-156`.
- 2026-12-25 — Started (`On-Going`) after `TASK-158` (`b600ede`). Root causes confirmed in `gpui-component`/`gpui-base`: `EditorState` added code-editor gutter + scroll viewport, and non-virtualized `div().overflow_y_scroll()` re-ran `TextView` layout/update on all 150+ blocks per scroll/typing frame.
- 2026-12-25 — Switched active Write block to native auto-grow `TextareaState` (`auto_grow(1, 500)`, `Size::XSmall` with `-4px` offset for exact 0px left alignment, theme-derived live Markdown decorations), virtualized Write & Read Markdown surfaces with `gpui::list` (`ListState`), added 200ms cubic ease-out `smooth_scroll_to_line`, verified 294/294 tests + fmt/clippy green, committed `7b5ebd8`, and archived.
