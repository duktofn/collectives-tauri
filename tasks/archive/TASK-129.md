## TASK-129 — Direct Quick Note title editing and visible bottom pin control
**State:** Done
**Current Step:** Complete — implementation 78d8a55; UI verified.
### Scope
- src/components/quickNotes/QuickNoteEditor.tsx, QuickNotesPanel.tsx, QuickNotes.css
- e2e/quick-notes-in-app.spec.ts; task/archive, CHANGELOG.md, codebase.md.
### Requirements
- [x] Clicking the displayed title edits it in place; Enter/blur save, Escape cancels without closing companion.
- [x] Always on top remains visible at bottom right; remove settings popup/button.
- [x] Existing persistence/failure/keyboard behavior passes. Global shortcut question answered: not implemented.
### Steps
- [x] Implement UI → focused browser checks/screenshots.
- [x] Type/lint/build and focused regressions → commit and archive.
### Handoff
- Base 17a4850. Preserve unrelated .vscode/extensions.json; next edit compact title/footer and focused specs.
### Verification
Windows TypeScript 5.6.3 / Node 24.20.0: typecheck, zero-warning lint and production frontend build pass. All 12 Quick Notes browser cases pass, including Enter/blur save, one native rename write, Escape cancel, composition Escape containment, empty title fallback, visible bottom-right pin geometry, persistence and failed-pin rollback. The inline-title case was rerun after composition handling. Dark/light screenshots visually reviewed under artifacts/task129. No native gateway, capability or Rust change; existing large-chunk build warning remains. Global shortcut is not implemented.
### Log
- 2026-10-27 — Started from explicit UI refinements; global shortcut is a status question, not a request to implement it.

- 2026-10-27 — Implemented click-to-edit title and persistent visible footer pin; verified focused browser workflows/screenshots. No global shortcut added in this UI task.

- 2026-10-27 — Focused implementation commit `78d8a55`; archived complete. No push.
