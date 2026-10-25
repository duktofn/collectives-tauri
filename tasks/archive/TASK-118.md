## TASK-118 — Define versioned custom-template store and validation

**State:** Done
**Source ID:** Phase C v1.5 TASK-016; follows TASK-117 and Phase B.
**Current Step:** Complete — implementation committed as a699802.

### Description
Add a durable application-global custom Markdown template repository with stable IDs, schema migration, validation, case-insensitive name uniqueness and revision-checked CRUD. Preserve source text literally and require explicit confirmation before replacing or permanently deleting user data.

### Scope
- `src-tauri/src/settings.rs`, `src-tauri/src/ipc/commands/settings.rs`, `src-tauri/src/ipc/commands/mod.rs`, `src-tauri/src/repositories/mod.rs`, `src-tauri/src/application/services.rs`, `src-tauri/src/lib.rs`
- `contracts/ipc.v1.json`, `src/shared/ipc/client.ts`, `src/shared/ipc/generated.ts`, `src-tauri/src/ipc/generated.rs`
- New `src-tauri/src/repositories/templates.rs`, `src-tauri/tests/templates_store.rs`, `src/features/templates/infrastructure/ipc.ts`, `src/features/templates/application.ts`
- Task ledger/archive bookkeeping required by AGENTS.md

### Related
- `Collectives_Main_Architecture_Audit_Refactor_Plan_2026-10-19_v1.5_Model_Assignments.md → TASK-016, DEC-TPL-01–04`
- `codebase.md → Backend persistence`, `decisions.md → DEC-CORE-02`

### Requirements
- [x] Store templates globally across collections with stable IDs, schema migration, and atomic persistence.
- [x] Validate names, preserve original capitalization, enforce case-insensitive uniqueness, and round-trip Markdown bytes/text including multiline input exactly.
- [x] Create, update, rename, and permanently delete through typed IPC; detect duplicate-name conflicts and require explicit revision-checked overwrite confirmation.
- [x] Rename A over existing B atomically replaces B with A's content and removes A only after confirmation; cancel leaves both unchanged.
- [x] Reject stale source/target revisions and concurrent stale writes without mutation; corruption and rollback preserve existing settings and templates.
- [x] Preserve old settings and built-in slash commands; generated IPC contracts match.
- [x] Windows Rust and frontend gates, storage fault/concurrency regressions, and root audit pass before focused commit.

### Steps
- [x] Step 1 — Inspect persistence boundaries and implement versioned global storage / typed CRUD IPC → verify: SQLite schema migration and Windows atomic-transaction implementation.
- [x] Step 2 — Generate IPC types and add fault, concurrency, migration and round-trip regressions → verify: 13 focused template-store tests and all IPC boundary checks pass.
- [x] Step 3 — Run required Windows gates, audit the allowlist and commit → verify: acceptance evidence passed; commit a699802 recorded.

### Handoff
- Branch: `codex/phase-b-08-11`; base: `78ebf3d`.
- Next action: none. TASK-118 is complete and archived; Phase C TASK-017 may start.
- Blockers: none.

### Verification
- Windows: `npm run typecheck`, `npm run lint`, `npm run check:contracts`, `npm run build`, `cargo fmt --all -- --check`, and `cargo clippy --locked --all-targets -- -D warnings` passed. Vite reported its existing large-chunk advisory.
- Backend: `cargo test --locked --all-targets -j 1` passed all test targets; `cargo test --locked --test templates_store -j 1` passed 13/13, including IPC serialization and confirmation coverage.
- Rust compiler: `rustc 1.99.0 (b940084d7 2026-09-28)`, x86_64-pc-windows-msvc.
- Root audited the implementation and all changed files against the TASK-016 allowlist. No codebase, changelog or unrelated files were changed. Implementation commit: a699802.

### Log
- 2026-10-25 — Created and started from Phase C v1.5 TASK-016. DEC-TPL-01–04 are approved in the supplied plan. No source edits yet.
- 2026-10-25 — Implemented the global SQLite repository, typed IPC CRUD/conflict operations, schema v1 initialization, and revision-CAS confirmation endpoints. Added migration, corruption, rollback, concurrency, exact-source, case-folding, stale revision and IPC serialization regressions.
- 2026-10-25 — Windows typecheck, lint, contracts, production build, fmt, Clippy and all backend targets passed. Final focused template-store suite passed 13/13; root scope/source audit passed. Committed as a699802 and archived after verification.
