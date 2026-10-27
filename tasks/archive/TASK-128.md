## TASK-128 — Always use a movable Quick Notes companion with pin setting
**State:** Done
**Current Step:** Complete — implementation 6b4dec0; verified on Windows.
### Description
The user explicitly requires Quick Notes always be a companion window, movable and resizable, with an Always on top setting. Replace the in-app modal launcher, retain isolated source editing/recovery and safe-close guarantees. Global hotkey/tray/autostart and port are separate future tasks.
### Scope
- src/index.tsx, src/App.tsx, src/components/shell/WorkspaceHeader.tsx (companion launcher semantics), src/platform/quickNotesWindow.ts, src/platform/index.ts
- src/components/quickNotes/{QuickNotesPanel.tsx,QuickNoteEditor.tsx,QuickNotes.css,QuickNotesCompanion.tsx}
- src-tauri/capabilities/default.json and companion-specific capability
- e2e/workspace.html, helpers/workspaceMock.ts, quick-notes-in-app.spec.ts, focused native artifacts/task128
- task/archive, codebase.md, decisions.md, English CHANGELOG.md, docs/rebuild/quick-notes-companion-audit-2026-10-27.md.
### Requirements
- [x] Header opens only a single independent native companion; main editor remains intact, no in-app modal fallback.
- [x] Custom titlebar can move/minimize/close companion; native resizing, compact monitor-work-area default and remembered on-screen reopen position.
- [x] Always on top setting applies to native window and persists between launches; visible failures.
- [x] Fresh note/focus per new opening; confirmed delete/recovery retained; native close flushes and vetoes on failure.
### Steps
- [x] Implement dedicated companion composition/window gateway/preferences → type/lint/contracts.
- [x] Browser regressions and actual Windows multiwindow/geometry/topmost/close/restart checks → commit.
### Related
- DEC-023/024; supersede in-app-modal surface with companion ownership.
### Handoff
- Base 85c3b7a on codex/phase-b-08-11. Preserve unrelated .vscode/extensions.json and paused TASK-014/022/086.
- Complete. Global hotkey/tray/autostart and port remain future plan work.
### Verification
Windows Rust 1.99.0 x86_64-pc-windows-msvc / TypeScript 5.6.3: typecheck/lint/contracts/frontend build pass; full frontend 418/418. Default browser discovery lists 11 companion cases; 30 companion/template/workspace cases passed. Isolated native two-window, 125% DPI compact geometry, actual OS titlebar drag and resize, pin on/off with WS_EX_TOPMOST readback, singleton focus, save-failure close veto/retry, remembered position/pin across full restart and companion editing after main closed pass. See docs/rebuild/quick-notes-companion-audit-2026-10-27.md. Existing heading-suite baseline remains outside scope; global shortcut/tray/autostart not implemented.
### Log
- 2026-10-27 — Started from explicit user requirement that Quick Notes always be companion. This authorizes the standalone window portion of plan TASK-021; no hotkey/tray/autostart is included yet.

- 2026-10-27 — User added remembered reopen position and a polished custom title bar. Extend current scope with position persistence/clamping and custom drag/minimize/close controls; keep default size compact. Existing user-owned debug executable is running, so native verification will link an isolated candidate without stopping it.

- 2026-10-27 — Completed native companion and titlebar, persisted pin/position, safe close and independent main lifetime. OS helper DPI/title-selection probes corrected; scoped native and browser verification passed. DEC-025 supersedes prior modal/geometry surface decisions.

- 2026-10-27 — Focused implementation commit `6b4dec0`; recorded and archived. No push.
