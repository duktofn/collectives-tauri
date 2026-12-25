## TASK-162 — Remove left-sidebar search note content button

**State:** Done
**Current Step:** Done — Commit `92ca103`

### Description
Remove the left-sidebar "search note content" (`FileSearch`) icon button from the `FILES` header row because in-document search is now in the right sidebar (`TASK-158`). Keep `Ctrl+Shift+F` (`ContentSearch` action) working globally.

### Scope
- `crates/collectives-gpui/src/sidebar/sidebar_view.rs`
- `crates/collectives-gpui/src/shell/app_shell.rs`

### Related
- `TASK-158`

### Requirements
- [x] Left sidebar `FILES` header no longer renders the `sidebar-content-search-btn` icon button
- [x] `Ctrl+Shift+F` (`ContentSearch`) shortcut remains intact
- [x] Windows `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass

### Steps
- [x] Step 1 — Remove `sidebar-content-search-btn` and `SidebarRenderProps::on_content_search` from `sidebar_view.rs` and `app_shell.rs` → verify: `cargo fmt`, `cargo clippy`, `cargo test -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `92ca103`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (133/133 passed).

### Log
- 2026-12-25 — Created and started from user request.
- 2026-12-25 — Removed `sidebar-content-search-btn` and `SidebarRenderProps::on_content_search`, verified fmt/clippy/133 tests, committed `92ca103`, marked Done.
