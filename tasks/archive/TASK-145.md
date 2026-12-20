## TASK-145 — Decouple backend from Tauri for Windows and Linux and scaffold collectives-gpui workspace

**State:** Done
**Current Step:** Complete

### Description
Decouple `src-tauri` (`tauri_app_lib`) from unconditional Tauri/WebView dependencies using cross-platform `AppPaths` (Windows `%APPDATA%` and Linux `$XDG_DATA_HOME` / `~/.local/share`) and a pure-Rust `EventSink`, and scaffold the root Cargo workspace and `crates/collectives-gpui` foundation (`gpui-kit = "0.10.0"`, bundled assets, platform helpers, shared types/actions, and clean module boundaries for parallel Wave 2 implementation).

### Scope
- `.gitignore`
- `Cargo.toml`, `Cargo.lock`
- `rust-toolchain.toml`
- `src-tauri/`
- `crates/collectives-gpui/`
- `docs/gpui-frontend-spec.md`, `decisions.md`

### Related
- `docs/gpui-frontend-spec.md`, `docs/gpui-spec/01-state-workflows-ipc.md`, `decisions.md → DEC-009, DEC-026`, `TASK-144`

### Requirements
- [x] `tauri_app_lib` compiles and passes all backend tests without requiring `tauri-runtime` / WebView dependencies on Windows and Linux
- [x] `AppPaths` resolves `%APPDATA%\com.collection.note` on Windows and `$XDG_DATA_HOME/com.collection.note` (fallback `~/.local/share/com.collection.note`) on Linux, preserving full database and settings compatibility
- [x] `AppServices` and `WatchManager` emit all backend events through a pure-Rust `EventSink` (`ChannelEventSink`) while preserving optional `tauri-runtime` compatibility
- [x] Root Cargo workspace (`src-tauri` + `crates/collectives-gpui`) compiles cleanly with `gpui-kit = "0.10.0"` on Windows (`rustc 1.99.0`) without `LNK4098`

### Steps
- [x] Step 1 — Gate Tauri runtime, add cross-platform AppPaths and EventSink, and scaffold Cargo workspace with `crates/collectives-gpui` → verify: `cargo check --workspace` and `cargo test --workspace` pass on Windows (`rustc 1.99.0`)
- [x] Step 2 — Run fmt, clippy, and cross-platform cfg audit for Linux & Windows → verify: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `893b2c8`
- Uncommitted files: none
- Next action: Completed. Wave 2 GPUI parallel tasks (`TASK-146`..`TASK-149`) and Wave 3 integration (`TASK-150`) are Paused at user request to preserve quota.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0 (b940084d7 2026-09-28)`, MSVC):
- `cargo test -p tauri-app`: 161 passed, 0 failed (56 unit + 105 integration tests across 16 test binaries, including new `src-tauri/tests/decoupled_backend.rs` covering `AppPaths` Windows/Linux/Unix resolution, `AppServices::from_paths`, `ChannelEventSink`, and `WatchManager::init_with_sink`).
- `cargo test -p collectives-gpui`: 6 passed, 0 failed (`CollectivesAssets`, `UiStateStore` atomic persistence & non-evicting 32-entry Quick Notes recovery journal, `BackendRuntime::initialize`).
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`: passed with 0 warnings, 0 errors, and 0 `LNK4098`.
- Pinned `gpui-kit = "0.10.0"` (`gpui-pre 0.3.12`) for stable `rustc 1.99.0` compatibility (`gpui-kit 1.0.0` requires Rust 1.100+ unstable stdlib items).

### Log
- 2026-12-20 — Created and started Step 1 after TASK-144 (`2727dbb`), reusing Core State & Workflows Architect (`Neon High`).
- 2026-12-20 — Step 1 and Step 2 verified and committed in `893b2c8`. Marked Done.
