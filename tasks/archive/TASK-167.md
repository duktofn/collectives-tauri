## TASK-167 — Multi-threaded collection file preloading, bottom progress bar, and automatic memory release

**State:** Done
**Current Step:** Done — Commit `89e545f`

### Description
Preload full file contents for the active collection into an in-memory cache using background worker threads while prioritizing the currently opened file, show a bottom progress bar reporting the percentage of files loaded, evict closed-tab files from memory after ~1 minute if not reopened, and immediately release all cached contents when switching away from, closing, or deleting a collection.

### Scope
- `crates/collectives-gpui/src/types.rs`
- `crates/collectives-gpui/src/state/file_cache.rs`
- `crates/collectives-gpui/src/state/mod.rs`
- `crates/collectives-gpui/src/state/document_session.rs`
- `crates/collectives-gpui/src/state/app_state.rs`
- `crates/collectives-gpui/src/app.rs`
- `crates/collectives-gpui/src/shell/app_shell.rs`
- `crates/collectives-gpui/src/sidebar/collection_picker.rs`

### Related
- `codebase.md → Core State, Code Flow`, `decisions.md → DEC-005, DEC-014, DEC-017`

### Requirements
- [x] Opening or switching to a collection loads full file contents progressively across multiple background worker threads (`2..=4`) while prioritizing the currently active/opened file (and immediately prioritizing any file clicked before background preload reaches it)
- [x] Opening an already-cached file serves its `FileSnapshot` directly from memory while preserving save/watcher/rename/delete coherency and BLAKE3 write preconditions
- [x] Bottom status/progress bar displays the percentage of files loaded in the active collection (plus loaded/total file counts, worker thread count, and cached memory)
- [x] Closing a file tab marks it for memory release; if not reopened within 60 seconds (`TAB_CLOSE_EVICTION_TTL`), its cached content is freed from memory
- [x] Switching away from, closing (`Close collection`), or deleting a collection immediately cancels its background preload workers and releases all cached file contents for that collection

### Steps
- [x] Step 1 — Add `CollectionPreloadStatus` DTO and implement `CollectionFileCache` + multi-threaded worker preloader (`file_cache.rs`) with priority deduplication, cancellation, 60s closed-tab eviction, and collection release → verify: unit tests cover multi-threaded preload, priority skip, 60s eviction/reopen cancel, and collection release
- [x] Step 2 — Integrate `CollectionFileCache` into `DocumentSession`, `AppStore`, and `CollectivesApp` (startup, collection switch/close/delete, instant cache-hit open, save/watcher/rename/delete coherency, 50ms drain & eviction tick) → verify: `AppStore` integration tests pass
- [x] Step 3 — Render bottom preload progress bar in `CollectivesShellView` and add `Close collection` action in `CollectionPicker` → verify: compiles cleanly with zero clippy warnings
- [x] Step 4 — Run full Windows verification (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build -p collectives-gpui`) → verify: all checks pass

### Handoff
- Branch: `GPUI`
- Base commit: `89e545f`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (`301/301` passed: `140` `collectives-gpui` including `multithreaded_preload_caches_manifest_and_folder_ref_and_prioritizes_foreground_file`, `closed_tab_evicts_after_one_minute_unless_reopened_and_collection_release_frees_all`, and `app_store_preloads_collection_evicts_closed_tabs_after_60s_and_releases_on_switch_or_close`, plus `161` `tauri-app`).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Implemented `CollectionFileCache` multi-threaded preloader, `DocumentSession`/`AppStore`/`CollectivesApp` cache integration, bottom preload progress bar, and `Close collection` action; verified `fmt`, `clippy`, `301/301` workspace tests, and `cargo build -p collectives-gpui` on Windows; committed `89e545f`, marked Done.
