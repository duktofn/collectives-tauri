## TASK-154 — Audit and verify all 8 GPUI modal dialogs, 21 themes/Settings/Templates, and QuickNotes companion window against spec

**State:** Done
**Current Step:** Completed

### Description
Perform deterministic, spec-driven verification and polish of all secondary surfaces against `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`: `ModalLayerView` backdrop/Escape/focus guards, `QuickOpenDialog` (`Ctrl+P`), `ContentSearchDialog` (`Ctrl+Shift+F`), `ChartEditorDialog` (Visual + YAML live preview), `NoteLinkCandidatesDialog`, `RecoveryDialog`, `ZipConflictDialog`, `MoveEntryDialog`, `MoveRelinkPromptDialog`, `SettingsView` (21 built-in themes + WCAG contrast + custom font/theme JSON + `tab_width` slider + revision-CAS `TemplateManagerView`), and singleton `QuickNotesCompanionView` window. **Assigned tier:** `Gemini Helium (High)`.

### Scope
- `crates/collectives-gpui/src/dialogs/`
- `crates/collectives-gpui/src/theme/`
- `crates/collectives-gpui/src/quick_notes/`
- `crates/collectives-gpui/tests/dialogs_theme_quicknotes.rs`

### Related
- `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`, `TASK-149`, `TASK-152`, `decisions.md → DEC-021, DEC-022, DEC-025, DEC-026, DEC-027`

### Requirements
- [x] All 8 modal dialogs and `SimpleDialogView` open, focus inputs, handle keyboard (`Enter` / `Escape` / arrow navigation) and backdrop pointer guards per `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`
- [x] `SettingsView` (`Appearance`, `Behavior`, `Templates` — no `Shortcuts`) applies all 21 themes, typography steppers, `tab_width` (100–280 px), and revision-CAS template CRUD live
- [x] `QuickNotesCompanionView` opens/focuses as an independent native GPUI window with 200ms debounced WAL/CAS save, inline title edit, library overlay, pin toggle, and safe-close flush barrier

### Steps
- [x] Step 1 — Audit `src/dialogs/`, `src/theme/`, and `src/quick_notes/` against `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`, fixing any UI interaction/focus/callback discrepancies and adding tests → verify: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `ae0f375`
- Uncommitted files: none
- Next action: Completed and archived; cross-boundary `app.rs` wiring items and Settings/Quick Notes visual UX overhaul tracked in `TASK-157`.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (283/283 passed: 123 `collectives-gpui` including 7 new spec-compliance tests in `tests/dialogs_theme_quicknotes.rs`, plus 160 `tauri-app`).

### Log
- 2026-12-21 — Created as part of GPUI frontend migration handoff.
- 2026-12-21 — Started (`On-Going`) after `TASK-152` committed (`3f66fda`) via Helium High subagent `62158b63-f7f3-4dfb-a66b-11f6baca14f8`.
- 2026-12-21 — Verified across workspace checks; committed as `ae0f375`. Marked `Done` and archived.
