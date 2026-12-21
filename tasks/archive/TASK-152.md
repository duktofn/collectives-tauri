## TASK-152 — Investigate and fix GPUI startup skeleton, hit-testing, and Windows stack overflow with real APPDATA

**State:** Done
**Current Step:** Completed

### Description
When launching `collectives-gpui` against real user `%APPDATA%\com.collection.note`, the window displays an unresponsive skeleton UI and crashes with `thread 'main' has overflowed its stack`. In addition, when migrating from the old WebView frontend, `ui-state/ui-state.json` starts with `lastActiveCollectionId: null` even when `metadata-v1.sqlite` already contains user collections (`heheh`, `Gear`). **Assigned tier:** `Gemini Neon (High)`.

### Scope
- `docs/gpui-known-issues.md`
- `crates/collectives-gpui/build.rs`
- `crates/collectives-gpui/src/app.rs`
- `crates/collectives-gpui/src/state/app_state.rs`
- `crates/collectives-gpui/src/shell/app_shell.rs`
- `crates/collectives-gpui/src/sidebar/collection_picker.rs`
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/editor/markdown.rs`
- `crates/collectives-gpui/src/editor/commands.rs`
- `decisions.md` (`DEC-027`)

### Related
- `docs/gpui-known-issues.md`, `docs/gpui-frontend-spec.md`, `TASK-150`, `decisions.md → DEC-026, DEC-027`

### Requirements
- [x] Read `docs/gpui-known-issues.md` first and isolate the exact root cause(s) of `thread 'main' has overflowed its stack` and the unresponsive skeleton UI on real `%APPDATA%` data
- [x] Eliminate any recursive render/notify/event loop or oversized debug stack frames, ensure Windows MSVC main-thread stack parity with Linux (8 MB `/STACK:8388608`), and auto-select an existing collection on startup when `lastActiveCollectionId` is `None` and `collections` is non-empty
- [x] Verify launching `collectives-gpui` cleanly and interactively against both empty `%APPDATA%` and a sanitized temporary copy of real `%APPDATA%\com.collection.note` (removing stale `.collections/.collectives-transactions/` and `.collections/.collectives-metadata/` in the temp copy; never mutating real `%APPDATA%`)

### Steps
- [x] Step 1 — Read `docs/gpui-known-issues.md` and capture exact backtrace / root cause on a sanitized temp copy of real `%APPDATA%` → verify: exact overflowing 472-frame native stack trace (~995.2 KiB across GPUI layout, `gpui_base::TextView`, and `syntect`/`fancy_regex`/`regex_automata`), double-lease click panic, `lastActiveCollectionId: null` gap, CollectionPicker mouse-down swallowing, and CRLF fence bug identified
- [x] Step 2 — Fix stack overflow, startup collection fallback, hit-testing/double-lease panics, and CRLF fence parsing + add regression tests → verify: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass
- [x] Step 3 — Run dual live binary smoke verification (empty `%APPDATA%` + sanitized real-copy `%APPDATA%` opening real collections/showcase notes) and update `docs/gpui-known-issues.md` and `decisions.md` → verify: window renders real workspace interactively and stays alive without crash

### Handoff
- Branch: `GPUI`
- Base commit: `3f66fda`
- Uncommitted files: none
- Next action: Completed and archived; proceed to `TASK-153` and `TASK-154`.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (271/271 passed: 111 `collectives-gpui` including `app_store_startup_falls_back_to_existing_collection_when_last_active_missing_or_null` and `segments_orbital_mission_showcase_with_code_blocks_table_and_five_charts`, plus 160 `tauri-app`).
- `cargo build -p collectives-gpui`: PASS; PE header verified `SizeOfStackReserve=8388608` (8.0 MiB).
- Live binary smoke launches (4 scenarios, all `exit=RUNNING`, `has_window=True`, `stderr=0`, temp copies cleaned afterward):
  1. Empty `%APPDATA%`
  2. Sanitized real `%APPDATA%` copy (`lastActiveCollectionId: null`) + interactive Win32 mouse clicks (confirmed fallback persisted `heheh` `645eaf90-9e33-442a-9172-ee727c8a7284`)
  3. Sanitized real `%APPDATA%` copy with `orbital-mission-showcase.md` pre-selected + Win32 clicks
  4. Sanitized real `%APPDATA%` copy with `orbital-mission-dashboard.html` pre-selected

### Log
- 2026-12-21 — Created after user reported skeleton-only UI and crash; quick repro confirmed `thread 'main' has overflowed its stack` on real `%APPDATA%` vs no crash on empty `%APPDATA%`. Details recorded in `docs/gpui-known-issues.md`.
- 2026-12-21 — Started `TASK-152` in `5840c3f9-c8ac-4cf9-a488-195576650493` via Neon High subagent `94255575-2195-48ab-8463-b41fcf230e86`.
- 2026-12-21 — Updated handoff diagnostics in `docs/gpui-known-issues.md` and paused cleanly for full GPUI completion handoff (`TASK-152`..`TASK-155`).
- 2026-12-21 — Resumed `TASK-152` (`On-Going`) with Neon High subagent `94255575-2195-48ab-8463-b41fcf230e86`.
- 2026-12-21 — All steps verified and committed as `3f66fda` (`DEC-027`). Marked `Done` and archived.
