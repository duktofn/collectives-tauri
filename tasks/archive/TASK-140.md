# TASK-140 — Refine minimal topbar, prominent collection pill, aligned tabs, distinct icons, and remove browser focus rings

**State:** Done
**Commit:** `0b35c93`
**Date:** 2026-12-20

## Description
Simplify and align the workspace chrome in response to user visual review:
- Replace ambiguous three-bar icons with distinct `panel-left` (Collapse/Expand sidebar), `panel-right` (Outline & backlinks), and `file-search` (Search note contents).
- Highlight the topbar Collection picker with an accent-tinted pill, `COLLECTION` label, and bold collection name inside a 40px title bar.
- Unify the workspace header and editor card (0px seam, exact 40px header matching the 40px sidebar top bar) with minimal pixel-aligned pill tabs and calm borderless icon buttons.
- Remove browser-style keyboard focus outline rectangles across UI controls and prevent mouse-click focus bouncing on sidebar collapse/peek.

## Verification (Windows)
- Toolchain: Windows, Node `v24.20.0`, TypeScript `5.6.2`, ESLint `9.39.4`, Vitest `4.1.9`, Vite `6.4.3`, Playwright `1.62.1`.
- `npm run typecheck`, `npm run lint`, `npm run check:contracts`, `npm run build` — passed.
- `npm run test -- --run` — passed (67 test files / 462 tests).
- Playwright E2E — passed across `editor-tabs-and-sidebar.spec.ts`, `editor-source-wrapping.spec.ts`, `editor-floating-controls.spec.ts`, `editor-behavior.spec.ts`, `workspace-ux.spec.ts`, `editor-builtin-themes.spec.ts`, and `render-selection-history-table-fix.spec.ts` (33/33 passed).
- Visually verified rendered dark & light screenshots (`outline-dark.png`, `outline-light.png`, `collection-picker.png`, `sidebar-focus-source.png`).
- Non-Windows platforms were not tested (Windows-only scope, `DEC-013`).
