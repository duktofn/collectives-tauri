## TASK-120 — Phase C plan TASK-017: Template editor and Settings workflow

**State:** Done
**Current Step:** Complete — feature acceptance verified; implementation committed as a5c45ec.

### Description
Implement the Custom Templates UX from plan TASK-017, using the audited TASK-118 backend.

### Scope
- `src/components/editor/EditorSurface.tsx`: existing context-menu owner, required for the selection action; `e2e/editor-settings.spec.ts`: include Templates in exact tab-list expectation; `e2e/editor-floating-controls.spec.ts`: update exact context-menu expectation for the newly requested action; `playwright.config.ts`: include custom-template browser coverage in default discovery.
- Plan TASK-017 editor, command, slash completion, builtin registry, ThemePanel, new TemplateManager and tests.
- Isolated native/browser evidence under `artifacts/task120/`, supporting template application API, `docs/rebuild/custom-template-workflow-audit-2026-10-26.md`, context documentation and English changelog as needed for integration.

### Requirements
- [x] Capture nonempty Markdown selection literally without editing the document.
- [x] Global Settings CRUD with explicit overwrite/rename/delete confirmations and stale rejection.
- [x] Case-insensitive custom slash suggestions, exact insertion, isolated Undo/Redo, read-only/code/session guards.
- [x] Focused UI/browser regressions and Windows frontend gates pass; report native limits honestly.

### Steps
- [x] Step 1 — Implement integration → verify: typecheck and focused regressions.
- [x] Step 2 — Test races, confirmations, history and existing commands → verify: browser and unit suites.
- [x] Step 3 — Audit, update context and commit → verify: required gates and clean task scope.

### Handoff
- Branch: codex/phase-b-08-11; base: 7802758.
- Next action: none for feature scope. Seven pre-existing heading browser failures remain documented outside this task.
- Blockers: none.

### Verification
- See `docs/rebuild/custom-template-workflow-audit-2026-10-26.md` for complete commands, evidence, native binary hash and limitations.
- Final Windows typecheck, lint, production/native build and contracts passed. Unit tests: 58 files, 360/360 passed. Eleven template workflow tests include a late-fence parse regression; custom insertion refuses unknown parser context.
- Custom Templates + chart browser regressions: 23/23. Custom Templates + workspace: 14/14. Updated menu/Settings assertions: 10/10. Final selection test also verifies anchor/head preservation. Phase 6: 5/5.
- Windows fmt, Clippy and all Rust test targets (-j 1) passed, including 13 template-store tests. rustc 1.99.0 (b940084d7 2026-09-28), x86_64-pc-windows-msvc.
- Real native Windows validation passed two launches for selection capture, cross-collection sharing, edit/rename, literal insertion, Undo/Redo, physical save/reopen, stable ID/content after process restart, and permanent-delete cancel/confirm. Zero page errors. Uses isolated identifier/profile and the unmodified native bridge.
- Phase 0 smoke and artifact validation passed; its native benchmark was explicitly skipped. No performance claim.
- Full default browser run was NOT green: 125/135 passed initially. Three expected action/tab-list changes were fixed and their full files reran 10/10. The remaining seven heading failures all reproduce on pre-implementation snapshot 7802758 (H1-H6 typing and first-open/file-switch); heading code/tests remain unchanged. These are an explicitly documented pre-existing full-gate limitation, not failed template acceptance.
- No remote CI, push/merge, or non-Windows validation.

### Log
- 2026-10-26 — Started after TASK-119 audit (commit 7802758); user directly authorized implementation.


- 2026-10-26 — Steps 1–2 verified including two-launch real Windows native persistence. Final gates running.

- 2026-10-26 — Final audit added bounded parser-context verification for late fenced blocks; all 360 unit tests, focused browsers and rebuilt native restart validation passed. Feature complete with pre-existing heading gate limitation recorded.
- 2026-10-26 — Final whitespace check: remove trailing blank lines from the two new source/test files before recording the implementation commit.
- 2026-10-26 — Focused implementation commit `a5c45ec`; archived with feature verification complete and the pre-existing browser gate limitation retained.
