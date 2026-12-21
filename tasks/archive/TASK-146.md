## TASK-146 — Implement GPUI core state, workflows, DocumentSession, Watcher v2, and QuickNotes session

**State:** Done
**Current Step:** Complete

### Description
Implement the complete in-process GPUI application state and workflow layer in `crates/collectives-gpui/src/state/` per `docs/gpui-spec/01-state-workflows-ipc.md`: `<1000ms` progressive startup waves, `OperationLeaseRegistry` safe-close barrier, `CollectionsState` (SQLite v2 revisioned mutations, cursor/epoch feed reconciliation, `FolderRef` `[0,25,75,175]ms` readiness retry, `FileIdentityCache` move detection, archive ZIP workflows), `DocumentSessionState` (BLAKE3 `WritePrecondition`, serialized autosave queue, receipt warnings/`saveNotice`, own-write vs external conflict & recovery drafts), `NavigationState` (serialized selection queue, 50-entry history, per-collection tabs, WikiLink resolution), and `QuickNotesWorkspace` (200ms CAS debounce + 32-entry `RecoveryJournal` replay).

### Scope
- `crates/collectives-gpui/src/state/`

### Related
- `docs/gpui-spec/01-state-workflows-ipc.md`, `decisions.md → DEC-014..DEC-026`, `TASK-145`

### Requirements
- [x] All state machines, leases, startup waves, and recovery flows in `01-state-workflows-ipc.md` implemented and unit-tested against `AppServices::from_paths` and `ChannelEventSink`

### Steps
- [x] Step 1 — Build full `crates/collectives-gpui/src/state/` controllers over `BackendRuntime` and `UiStateStore` → verify: `cargo test -p collectives-gpui state::` and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `b64efa6`
- Uncommitted files: none
- Next action: Completed. Wire with `editor`, `shell`, `sidebar`, `theme`, `dialogs`, and `quick_notes` in TASK-150.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0`, MSVC):
- `cargo test -p collectives-gpui state::`: 20 passed, 0 failed (`app_state`, `collections`, `document_session`, `navigation`, `quick_notes`, `BackendRuntime`).
- `cargo fmt` and `cargo clippy`: 0 warnings, 0 errors across all 6 files in `crates/collectives-gpui/src/state/`.
- Committed in `b64efa6`.

### Log
- 2026-12-20 — Defined after TASK-145 (`893b2c8`) and set Paused at user request.
- 2026-12-21 — Resumed as On-Going for parallel Wave 2 using `Gemini Neon (High)`.
- 2026-12-21 — Verified 20/20 tests + 0 clippy warnings and committed in `b64efa6`. Marked Done.
