## TASK-133 — Left new-note control and seamless library with clear cursors
**State:** Done
**Current Step:** Complete — implementation 6332424; verified.
### Scope
- src/components/quickNotes/QuickNotesPanel.tsx, QuickNotes.css
- e2e/quick-notes-in-app.spec.ts; codebase.md, CHANGELOG.md, task/archive.
### Requirements
- [x] Plus at top-left; blank drag region remains usable, library/close on right.
- [x] Full-width seamless same-background library without separate sidebar/shadow/title; active note remains mounted but inert while hidden.
- [x] Clear mouse cursors for drag/buttons/text and visible CodeMirror caret in both themes.
- [x] Note selection/new/recovery/delete/focus behavior remains safe.
### Steps
- [x] Implement presentation → focused browser geometry/cursor/caret and dark/light screenshots.
- [x] Type/lint/build and scoped regressions → commit/archive.
### Handoff
- Base da5c0cf; preserve unrelated .vscode/extensions.json.
### Verification
Windows TypeScript 5.6.3 / Node 24.20.0: typecheck, zero-warning lint and frontend production build pass (existing bundle-size warning). All 12 Quick Notes browser cases passed; the two dark/light visual cases were then rerun with eight persisted-note fixtures. Checks verify left Plus geometry, full-width same-background library/no shadow, hidden source view and focus restoration, pointer/grab/text cursor styles, and actual CodeMirror cursor border color/width against theme text color. Dark/light library and editor screenshots visually reviewed under artifacts/task133. No native gateway, capability or Rust change.
### Log
- 2026-10-27 — Started from two screenshots and explicit plus/library/cursor request. Cover both pointer affordances and text caret contrast.

- 2026-10-27 — Moved New left, flattened full-width library and subdued selection/scrollbar; hidden source stays mounted/inert. Added explicit cursor affordances and theme-aware drawn caret contrast. Scoped checks passed.

- 2026-10-27 — Focused implementation commit `6332424`; archived complete. No push.
