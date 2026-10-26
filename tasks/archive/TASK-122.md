## TASK-122 — Share slash commands and named templates with code files
**State:** Done
**Current Step:** Complete — shared code/Markdown slash workflow verified; implementation committed as cf59015.
### Description
Support saving/inserting custom templates in text-source/code files, and show saved names alongside builtin slash commands. Recognize /name, /template, /template:name and /template name. Include /chart and its chart-kind suggestions.
### Scope
- Editor template context/commands, markdown-mode and builtin contributions, EditorSurface, TemplateManager and focused template/browser tests.
- Task/decision/context records and English Unreleased changelog.
### Requirements
- [x] Writable Markdown and code-file views offer named custom templates and builtin slash suggestions, including chart choices.
- [x] Case-insensitive shorthand and template namespace preserve exact source, isolated Undo/Redo and stale/session/read-only guards.
- [x] Code-file selection can be saved as a template; Markdown code-fence insertion protections remain explicit.
- [x] Focused Windows checks and review pass before commit.
### Steps
- [x] Step 1 — Implement shared completion/template context → verify: typecheck and focused unit regressions.
- [x] Step 2 — Exercise real code/Markdown file flows and review → verify: browser regressions and frontend checks.
- [x] Step 3 — Update context/changelog and commit → verify: focused commit and task hash.
### Handoff
- Branch: codex/phase-b-08-11; base: 8d8fedb; next: continue TASK-123 file icons.
- Blockers: none. Code mode means text-source files such as .cs/.js, in addition to Markdown Source.
### Verification
Windows: typecheck, lint, production build and IPC/boundary checks passed. All 385 unit tests passed (59 files); 24 template/chart browser tests passed, including code-file literal selection capture, combined menu discovery, aliases, chart variants and Undo/Redo. Existing Markdown code-context and read-only/stale guards remain covered. The earlier source-mode extension-count assertion was replaced with behavioral file-kind/mode assertions because completion is now intentionally installed. No native/global performance claim; no Rust source changed.
### Log
- 2026-10-26 — Started at user request; TASK-123/124 record the remaining authorized scopes. Existing paused tasks 014/022/086 unchanged.


- 2026-10-26 — TASK-122 shared slash/template implementation passed typecheck, 28 focused unit tests and 24 browser tests (including real code-file selection save, aliases, names, history and chart variants). Full frontend checks running.
- 2026-10-26 — Completed Windows frontend verification and review; ready for focused commit.
- 2026-10-26 — Focused implementation commit `cf59015` recorded; continuing TASK-123.
