## TASK-176 — Add Settings auto-apply vs manual Apply mode and simplify Apply button

**State:** Done
**Current Step:** Completed — committed as `244a20e`

### Description
Address `USER_REVIEW.md` Improvement 2: allow users to choose between instant auto-save on every setting change and manual Apply mode via a persisted setting in Settings; rename `"Apply changes"` to `"Apply"` and remove its checkmark icon.

### Scope
- `src-tauri/src/settings.rs`
- `src-tauri/src/ipc/dto.rs`
- `crates/collectives-gpui/src/theme/settings_view.rs`

### Related
- `USER_REVIEW.md` (Improvement 2), `TASK-164`, `TASK-171`

### Requirements
- [x] Persisted setting toggles between Instant save (immediate apply on every change) and Manual Apply mode
- [x] Settings UI exposes the save-mode option cleanly and applies changes immediately when Instant save is enabled
- [x] Manual apply button reads `"Apply"` with no checkmark (`V`) icon

### Steps
- [x] Step 1 — Implement changes via parallel subagent and add unit tests → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`
- [x] Step 2 — Integrate onto `GPUI`, verify workspace checks, commit and archive → verify: commit hash recorded

### Handoff
- Branch: `GPUI`
- Base commit: recorded in `task.md`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p tauri-app`: PASS (`165` passed, `0` failed).
- `cargo test -p collectives-gpui --lib`: PASS (`142` passed, `0` failed, including 3 new Settings save-mode & Apply button tests).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Improvement 2) and started in parallel subagent wave.
- 2026-12-28 — Verified on `GPUI`, committed, and archived.
