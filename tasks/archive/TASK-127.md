## TASK-127 — Compact resizable Quick Notes
**State:** Done
**Current Step:** Complete — implementation efc48a1; verified.
### Description
Use approximately one-quarter available width and half height for Quick Notes, with user resizing. The existing in-app panel is implemented here; record the same native work-area sizing requirement for the future companion (plan TASK-021), which does not exist yet.
### Scope
- src/components/quickNotes/QuickNotesPanel.tsx, QuickNoteEditor.tsx, QuickNotes.css
- src/components/common/ModalLayer.tsx: supporting backdrop drag-origin guard required by real resize test.
- e2e/quick-notes-in-app.spec.ts; task/archive, decisions.md, codebase.md, CHANGELOG.md.
### Related
- decisions.md → DEC-024.
### Requirements
- [x] Compact quarter-width/half-height defaults, bounded to fit small viewports; grow/shrink by dragging.
- [x] Fresh-note focus, note list/recovery/delete/rename remain reachable at compact size.
- [x] Record future companion default of quarter monitor work-area width and half height, with native resize.
### Steps
- [x] Implement compact layout/resizing → verify real browser geometry and pointer resize.
- [x] Run focused Quick Notes regressions/type/lint/build, visually inspect dark/light → commit.
### Handoff
- Base 0cb04e8; preserve unrelated .vscode/extensions.json. Paused TASK-014/022/086 stay paused.
- Complete. Companion work remains plan TASK-021 with geometry specified in DEC-024.
### Verification
Windows TypeScript 5.6.3 / Node 24.20.0: typecheck, zero-warning lint and production build pass (existing bundle-size warning). Full unit suite 63 files / 418 tests passed. Browser checks: 27 existing template/Quick Notes/workspace cases passed; two new dark/light pointer-resize cases passed after correcting test backdrop coordinates and restoring desktop viewport before launcher reopen. Default discovery lists all 10 Quick Notes cases. Real drag grows/shrinks, retains text, avoids accidental backdrop dismissal, supports ordinary backdrop close, fits 360×520 and resets to 320×400 at 1280×800 on reopen. Dark/light default/resized screenshots visually reviewed under artifacts/task127. No native companion, Rust changes, hosted CI or other-platform result claimed.
### Log
- 2026-10-27 — Created from user compact/resizable sizing request; future companion sizing recorded without expanding into plan TASK-021 implementation.

- 2026-10-27 — Pointer resize reproduced unintended backdrop dismissal after release outside the old bounds; extend ModalLayer scope to require a backdrop-origin click for dismissal, preserving ordinary clicks.

- 2026-10-27 — Compact defaults, corner resizing, on-demand library and backdrop drag safety verified. Future companion sizing recorded in DEC-024.

- 2026-10-27 — Focused implementation commit `efc48a1`; archived completed task. No push.
