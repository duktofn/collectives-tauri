## TASK-161 — Fix UI freeze when deleting a file entry or collection

**State:** Done
**Current Step:** Completed

### Description
`USER_REVIEW.md` reports: `"When i delete a files/collection, the app stop a while before delete the files and continue working"`. Deleting an entry or collection previously ran synchronous Windows `notify` watcher `unwatch`/`clear_all` loops (while holding inner `watched_files`/`watched_folders` mutexes) and redundant snapshot + full validation + `detect_moved_entry` filesystem scans on the GPUI main thread before closing the dialog and repainting.

### Scope
- `src-tauri/src/fs_layer/watcher.rs`
- `crates/collectives-gpui/src/state/collections.rs`
- `crates/collectives-gpui/src/app.rs`

### Related
- `USER_REVIEW.md`, `TASK-146`, `TASK-152`

### Requirements
- [x] Deleting a collection or removing a file/group entry updates UI state and closes the confirmation modal immediately without freezing the UI thread
- [x] Watcher unwatch/sync and post-delete updates run without blocking the main thread and without lock contention or stale watches

### Steps
- [x] Step 1 — Release inner watcher maps before `watcher.unwatch(...)`, eliminate redundant post-delete validation/double-sync in `collections.rs`, and dispatch OS watch clear/sync to `cx.background_executor()` in `app.rs` → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace`, `cargo build -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `fa380d7`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (294/294 passed: 133 `collectives-gpui` including deferred-watch delete & remove assertions in `folder_ref_readiness_and_moved_file_detection_work`, plus 161 `tauri-app` including `phase3_watcher` & `phase6_watcher_stress`).
- `cargo build -p collectives-gpui`: PASS.
- Commit: `fa380d7`.

### Log
- 2026-12-25 — Created from newly reported delete-freeze issue in `USER_REVIEW.md`.
- 2026-12-25 — Started (`On-Going`) after `TASK-160` (`d9e654c`).
- 2026-12-25 — Released inner `watched_files`/`watched_folders` mutexes before calling `watcher.unwatch(...)` in `watcher.rs`, added metadata-only snapshot reconciliation + `delete_collection_deferred_watch` / `remove_entry_deferred_watch` / `delete_group_deferred_watch` in `collections.rs` (skipping redundant full filesystem validation walks), and dispatched OS watch clear/sync to `cx.background_executor()` after closing modals in `app.rs`; verified 294/294 workspace tests + fmt/clippy + build green, committed `fa380d7`, and archived.
