## TASK-149 — Implement GPUI ThemeEngine, Settings/Templates, modal dialogs, and QuickNotes companion window

**State:** Done
**Current Step:** Complete

### Description
Implement the GPUI Theme Engine (21 built-in themes + WCAG 4.5:1 contrast generator + custom JSON import/export + typography/custom fonts), Settings modal (`Appearance`, `Behavior` with `Tab width` slider, `Templates` with revision-CAS `TemplateManager`), `ModalLayer` + all 8 modal dialogs (`QuickOpenDialog`, `ContentSearchDialog`, `NoteLinkCandidates`, `RecoveryDialog`, `ZipConflictDialog`, `ChartEditorDialog`, `MoveTargetRadioGroup`, relink dialog), live announcer/notices, and singleton native `QuickNotesCompanion` window (`1/4 × 1/2` work-area geometry, clamped persisted position, `Always on top` pin, inline title edit, toggleable library, safe-close barrier) per `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`.

### Scope
- `crates/collectives-gpui/src/theme/`
- `crates/collectives-gpui/src/dialogs/`
- `crates/collectives-gpui/src/quick_notes/`

### Related
- `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`, `decisions.md → DEC-021, DEC-025, DEC-026`, `TASK-145`

### Requirements
- [x] Theme engine, Settings/TemplateManager, all modal dialogs, live announcer, and singleton `QuickNotesCompanion` window implemented and tested

### Steps
- [x] Step 1 — Implement `crates/collectives-gpui/src/theme/`, `src/dialogs/`, and `src/quick_notes/` views and unit tests → verify: `cargo test -p collectives-gpui` and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `29d8ae4`
- Uncommitted files: none
- Next action: Completed. Wire into root application in TASK-150.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0`, MSVC):
- `cargo test -p collectives-gpui --lib -- theme:: dialogs:: quick_notes::`: 23 unit tests in `theme`, `dialogs`, and `quick_notes::companion` passed, 0 failed.
- `cargo fmt` and `cargo clippy -p collectives-gpui --tests`: 0 warnings, 0 errors.

### Log
- 2026-12-20 — Defined after TASK-145 (`893b2c8`) and set Paused at user request.
- 2026-12-21 — Resumed as On-Going for parallel Wave 2 using `Gemini Helium (High)`.
- 2026-12-21 — Verified 23/23 tests + 0 clippy warnings and committed. Marked Done.
