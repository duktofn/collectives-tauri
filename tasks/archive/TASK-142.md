# TASK-142 — Move tabs and workspace controls to topbar, collection picker to sidebar footer, and fit 1–4 column tables to text width

**State:** Done
**Commit:** `0b47f97`
**Date:** 2026-12-20

## Description
- Reorganized `WindowFrame` topbar left-to-right: `[Left Sidebar Toggle, Refresh Render]`, left-aligned open-file tabs aligned directly above the editor span between both sidebars (`calc(var(--sidebar-width, 260px) + 24px)` to editor right edge with non-shrinking horizontal scroll + active-tab `scrollIntoView`), draggable spacer, and right actions `[Format?, Quick Notes, Outline & Backlinks, Settings]` before native window controls (`-`, `□`, `×`).
- Moved the prominent `CollectionPicker` (opening upward) into the bottom footer of the left sidebar and removed Settings from the sidebar footer.
- Removed the floating top header overlay from the editor so Markdown, Code/JSON (with line-number gutters), and HTML render unobstructed from line 1.
- Constrained Markdown tables to the text column width: 1–4 column tables (`data-wide-columns="false"`) compact cleanly to fit without horizontal scrolling; 5+ column tables (`data-wide-columns="true"`) scroll horizontally.

## Verification (Windows)
- Toolchain: Windows, Node `v24.20.0`, TypeScript `5.6.2`, ESLint `9.39.4`, Vitest `4.1.9`, Vite `6.4.3`, Playwright `1.62.1`.
- `npm run typecheck`, `npm run lint`, `npm run check:contracts`, `npm run build` — passed.
- `npm run test -- --run` — passed (67 test files / 462 tests).
- Playwright E2E — passed across `workspace-ux.spec.ts`, `editor-tabs-and-sidebar.spec.ts`, `editor-source-wrapping.spec.ts`, `code-click-drift.spec.ts`, `editor-html-and-bullets.spec.ts`, `editor-floating-controls.spec.ts`, `editor-behavior.spec.ts`, `quick-notes-in-app.spec.ts`, `editor-builtin-themes.spec.ts`, `render-selection-history-table-fix.spec.ts`, and `editor-table-interaction.spec.ts`.
- Visually verified rendered dark & light screenshots (`outline-dark.png`, `outline-light.png`, `collection-picker.png`).
- Non-Windows platforms were not tested (Windows-only scope, `DEC-013`).
