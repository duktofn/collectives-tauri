## TASK-166 — Prevent dynamic sidebar auto-hide over popups and add file Rename/Delete to context menu

**State:** Done
**Current Step:** Done — Commit `72d25d4`

### Description
Fix the dynamic hover-reveal sidebar collapsing unexpectedly when the pointer moves onto floating child popups (context menus, collection picker) within the sidebar region, and add `Rename` and permanent `Delete file` (from disk) actions to the right-click context menu on files.

### Scope
- `crates/collectives-gpui/src/shell/app_shell.rs`
- `crates/collectives-gpui/src/sidebar/file_tree.rs`
- `crates/collectives-gpui/src/state/collections.rs`
- `crates/collectives-gpui/src/state/app_state.rs`
- `crates/collectives-gpui/src/app.rs`

### Related
- `TASK-158`, `TASK-161`

### Requirements
- [x] Dynamic left/right hover-reveal sidebars never auto-hide while the pointer remains inside the sidebar bounds (even when hovering deferred context menus or popups) or while a sidebar context menu / picker / inline edit is open
- [x] Right-click context menu on file entries (collection files and folder-ref files) includes `Rename` (renames file on disk and updates collection entry/tabs/active session) and `Delete file` (permanently deletes file from disk after explicit confirmation and removes entry/tabs)
- [x] Windows `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test -p collectives-gpui` pass

### Steps
- [x] Step 1 — Fix dynamic hover-reveal pointer tracking in `app_shell.rs` to inspect live `window.mouse_position()` in `.on_hover(false)` and hide timers instead of fabricating outside coordinates → verify: unit test `hover_reveal_never_hides_when_live_pointer_remains_inside_sidebar_bounds` passes
- [x] Step 2 — Add `Rename…` and `Delete file` actions to file context menus, `relink_entry_deferred_watch` / `refresh_cached_folder_ref_dir` in `collections.rs`, and `open_rename_file_modal` / `open_delete_file_modal` / `resolve_renamed_file_path` in `app.rs` → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test -p collectives-gpui` (135/135) pass

### Handoff
- Branch: `GPUI`
- Base commit: `72d25d4`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (135/135 passed, including 2 new unit tests).

### Log
- 2026-12-25 — Created from user request and screenshot.
- 2026-12-25 — Implemented live `window.mouse_position()` checks for left/right dynamic hover-reveal overlays & timers and added `Rename…` + permanent `Delete file` to file context menus (`F2` rename support included); verified fmt/clippy/135 tests; committed `72d25d4`, marked Done.
