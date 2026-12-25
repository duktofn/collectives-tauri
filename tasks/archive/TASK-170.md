## TASK-170 — Replace preload footer bar with auto-hiding floating island

**State:** Done
**Current Step:** Done — Commit `9540320`

### Description
Remove the permanent 24px bottom footer bar added in `TASK-167` and display active collection file preloading progress as a compact floating island inside the main workspace that automatically hides once preloading finishes.

### Scope
- `crates/collectives-gpui/src/shell/app_shell.rs`

### Related
- `TASK-167`

### Requirements
- [x] No permanent bottom footer bar is rendered in the window frame
- [x] While collection file preloading is active, a floating island displays the `%` progress bar and loaded/total count
- [x] Once preloading finishes (`!preload_status.active`), the floating island disappears automatically

### Steps
- [x] Step 1 — Replace `build_shell_bottom_bar` with `build_preload_floating_island` anchored cleanly inside `main_island` only while `preload_status.active` → verify: `cargo fmt`, `cargo clippy`, `cargo test --workspace`, and `cargo build -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `9540320`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (`305/305` passed: `144` `collectives-gpui`, `161` `tauri-app`).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Removed permanent 24px bottom footer bar and replaced with auto-hiding `build_preload_floating_island` pill at bottom-left of `main_island` shown only while `preload_status.active` (suppresses redundant `ActivityStatus` pill while loading); verified `fmt`, `clippy`, `305/305` tests, and `cargo build -p collectives-gpui`; committed `9540320`, marked Done.
