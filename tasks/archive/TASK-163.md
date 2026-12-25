## TASK-163 — Make Quick Notes companion window movable on Windows

**State:** Done
**Current Step:** Done — Commit `dde7c73`

### Description
Fix Quick Notes companion window so it can be dragged freely to any screen position on Windows (and Linux), resized natively, toggle `Always on top` live, and accurately save/restore its outer screen position.

### Scope
- `crates/collectives-gpui/Cargo.toml`
- `crates/collectives-gpui/src/quick_notes/companion.rs`

### Related
- `TASK-157`, `decisions.md → DEC-025`

### Requirements
- [x] Quick Notes header drag region sets `.window_control_area(WindowControlArea::Drag)` (enabling Windows `WM_NCHITTEST` -> `HTCAPTION` drag) alongside `start_window_move()` on non-Windows
- [x] Quick Notes opens with `WindowKind::Normal` + transparent `TitlebarOptions` so Windows enables `WS_SYSMENU | WS_THICKFRAME` move and resize, while applying `HWND_TOPMOST`/`HWND_NOTOPMOST` via Win32 `SetWindowPos` on open and live toggle
- [x] Screen position persists accurately via `window.window_bounds().get_bounds().origin` on move (`observe_window_bounds`) and close
- [x] Windows `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test -p collectives-gpui` pass

### Steps
- [x] Step 1 — Update `QuickNotesCompanionView` header drag region, window creation options, Win32 topmost helper, and bounds persistence → verify: `cargo fmt`, `cargo clippy`, `cargo test -p collectives-gpui` (135/135) pass

### Handoff
- Branch: `GPUI`
- Base commit: `dde7c73`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (135/135 passed).

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Added `WindowControlArea::Drag` header bar with drag grip pill, switched Windows Quick Notes to `WindowKind::Normal` + transparent `TitlebarOptions` + live Win32 `SetWindowPos` topmost toggle (`raw-window-handle`), and fixed outer screen position saving via `window.window_bounds().get_bounds()` + `observe_window_bounds`; verified fmt/clippy/135 tests; committed `dde7c73`, marked Done.
