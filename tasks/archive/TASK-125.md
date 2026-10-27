## TASK-125 — Plan TASK-019: Quick Notes list and in-app editing
**State:** Done
**Current Step:** Complete — verified on Windows; implementation f3f7927.
### Description
Expose the task-018 persistence/recovery foundation as a global Quick Notes panel with create/list/open/edit, derived/manual titles, visible save safety and confirmed revision-checked deletion. Preserve the main document editor and collection independence.
### Scope
- Plan TASK-019 App/header, QuickNotes application/recovery, repository and new panel/editor/CSS/browser files.
- Necessary supporting changes: QuickNoteSummary displayTitle in the typed IPC client; frontend/native tests; current AppLifecycleWorkflow close barrier hook so a newly editable Quick Note cannot be dropped by the existing window close path; default browser test discovery.
- Task/context/decision records, English Unreleased changelog, docs/rebuild and isolated artifacts/task125 evidence.
### Requirements
- [x] Every panel opening creates a fresh blank note and focuses the editor immediately; global list/create/read/edit independent from collections; first nonempty line or Untitled, with persistent manual title override.
- [x] Immediate journal/debounced native save, safe switching/closing, recovery/conflict review and explicit unsafe/error state.
- [x] Delete only after confirmation/current revision, with matching journal cleanup after committed deletion and no recovery resurrection.
- [x] Main editor content/selection/history remain intact; keyboard/accessible UI and Windows/browser/native acceptance pass.
### Steps
- [x] Step 1 — Controller, titles and standalone source editor → verify: focused unit/native tests and typecheck.
- [x] Step 2 — Wire panel/header/current close barrier and recovery/deletion UI → verify: real browser workflows and failure cases.
- [x] Step 3 — Native restart/audit, required Windows gates and commit → verify: scoped evidence and recorded commit hash.
### Handoff
- Branch: codex/phase-b-08-11; next: commit this verified scope, then TASK-126.
- Blockers: none. User explicitly requested completing task 019 before TASK-126.
### Verification
Windows Rust 1.99.0 x86_64-pc-windows-msvc: Cargo all-targets, Clippy warnings denied, Quick Notes storage 10/10. Frontend 412/412, typecheck/lint/contracts/build pass. Browser 19/19 (8 Quick Notes + 11 workspace), default discovery 8/8. Native isolated UI/restart/SQLite-fault window-close veto/retry and pre-debounce crash recovery (123ms) pass. See docs/rebuild/quick-notes-ui-audit-2026-10-27.md. Existing seven heading browser failures remain outside scope; no hosted CI/other platform claims.
### Log
- 2026-10-27 — Started at user request. Preserve paused 014/022/086; previously established heading browser limitations remain outside scope.

- 2026-10-27 — Completed UI, journal/review/delete safety, main-editor isolation and native close integration; all scoped Windows checks passed. Tab focus containment and completion Escape verified.

- 2026-10-27 — Implementation commit `f3f7927`; archived completed entry before starting TASK-126.
