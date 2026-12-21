## TASK-150 — Wire end-to-end collectives-gpui application, run Windows/Linux cross-platform checks and UI tests

**State:** Done
**Current Step:** Done

### Description
Connect all completed Wave 2 GPUI subsystems (`state` `b64efa6`, `editor` `c3048ad`, `shell`+`sidebar` `ea1ef1e`, `theme`+`dialogs`+`quick_notes` `29d8ae4`) end-to-end inside `crates/collectives-gpui`, wire global keyboard `actions!`, background `ChannelEventSink` polling + `<1000ms` progressive startup timer waves + autosave debounce + native `rfd` dialogs + `QuickNotesCompanion` window launcher, add end-to-end integration/UI tests, verify `cargo fmt`, `cargo clippy`, `cargo test`, and `cargo build` on Windows (`rustc 1.99.0`) plus Linux cross-platform cfg hygiene, and update `codebase.md` and `CHANGELOG.md`.

### Scope
- `crates/collectives-gpui/src/` (`main.rs`, `lib.rs`, `app.rs`, `assets.rs`, `shell/`, `state/`)
- `crates/collectives-gpui/assets/` (relocated `logo.svg`, `seti.woff`, `vscode-seti.json`, `vscode-seti-LICENSE.txt`, `README.md`)
- `crates/collectives-gpui/tests/e2e_workflows.rs`
- `codebase.md`
- `CHANGELOG.md`

### Related
- `docs/gpui-frontend-spec.md`, `TASK-146..TASK-149`, `TASK-151`, `decisions.md → DEC-026`

### Requirements
- [x] All user workflows in `docs/gpui-frontend-spec.md` (`ShellCallbacks`, `EditorViewEvent`s, `SettingsCallbacks`, `TemplateCallbacks`, `ModalLayerView` dialogs, `QuickNotesCallbacks`, global shortcuts, progressive startup, and safe-close barrier) wired end-to-end in `crates/collectives-gpui`
- [x] `logo.svg`, `seti.woff`, and `vscode-seti.json` relocated into `crates/collectives-gpui/assets/` and `crates/collectives-gpui/src/assets.rs` updated accordingly so `src/` can be completely deleted by `TASK-151` Step 2
- [x] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build -p collectives-gpui` pass cleanly

### Steps
- [x] Step 1 — Create `crates/collectives-gpui/src/app.rs` & wire `main.rs` connecting `AppStore` (`state/`), `CollectivesShellView` (`shell/`+`sidebar/`), `EditorView` (`editor/`), `SettingsView`/`ModalLayerView` (`theme/`+`dialogs/`), and `open_or_focus_quick_notes_window` (`quick_notes/`), plus relocate `src/assets/*` into `crates/collectives-gpui/assets/` → verify: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [x] Step 2 — Perform native Windows smoke launch verification and update `codebase.md` and `CHANGELOG.md` → verify: `collectives-gpui` binary launches cleanly and docs reflect final GPUI architecture

### Handoff
- Branch: `GPUI`
- Base commit: `f105163`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0 (b940084d7 2026-09-28)` MSVC; native Linux/macOS runner tests not executed per `AGENTS.md` / `TASK-086` `Paused`):
- `cargo fmt --all -- --check`: passed (`exit 0`).
- `cargo clippy --workspace --all-targets -- -D warnings`: passed with 0 warnings and 0 errors (`exit 0`).
- `cargo test --workspace`: 270/270 tests passed, 0 failed (`102` `collectives-gpui` unit tests + `7` `collectives-gpui` E2E integration tests in `tests/e2e_workflows.rs` + `56` `tauri-app` unit tests + `105` `tauri-app` integration tests).
- `cargo build -p collectives-gpui` + native Windows binary smoke launch (`target\debug\collectives-gpui.exe` with isolated `%APPDATA%`): stayed alive cleanly past all `<1000ms` progressive startup waves (`SMOKE_ALIVE_AFTER_2500MS=True`, zero stderr) and closed cleanly on `CloseMainWindow()`.

### Log
- 2026-12-20 — Defined after TASK-145 (`893b2c8`).
- 2026-12-21 — All 4 Wave 2 prerequisite tasks (`TASK-146` `b64efa6`, `TASK-147` `c3048ad`, `TASK-148` `ea1ef1e`, `TASK-149` `29d8ae4`) verified (102/102 GPUI unit tests + 161/161 backend tests, 0 clippy warnings); paused before Wave 3 integration at user request.
- 2026-12-21 — Resumed (`On-Going`) at `2b8c310` to execute Step 1 & Step 2 end-to-end GPUI application wiring and verification.
- 2026-12-21 — Step 1 & Step 2 completed (`CollectivesController`, `CollectivesApp`, relocated assets, 7 E2E workflow integration tests, 270/270 workspace tests, 0 clippy warnings, native Windows 2500ms smoke launch passed). Commit `f105163`. Marked `Done`.
