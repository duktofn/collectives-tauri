# TASK-141 — Remove topbar logo, float tabs and top-right icon island in editor, and fix HTML hover-sidebar hide

**State:** Done
**Commit:** `c512cea`
**Date:** 2026-12-20

## Description
- Removed both the app logo and `"Collectives"` brand text from the top-left of `WindowFrame` so the prominent Collection switcher pill leads cleanly on the top bar.
- Turned the editor tab strip and top-right controls into compact floating islands inside the full-height editor canvas, matching the bottom-left Refresh and bottom-right Mode Switcher islands.
- Removed the breadcrumb path; converted Quick Notes into a compact icon-only button matching Outline & Backlinks, placed to the left of Outline & Backlinks (`[Quick Notes, Outline]`).
- Fixed the collapsed hover-reveal sidebar failing to auto-retract over standalone HTML previews (`iframe`) by disabling pointer capture on `.editor-html-preview-frame` while `is-hover-open`, resetting stale pre-iframe coordinates on sidebar `pointerleave`, and retracting immediately on outside `pointerdown`.

## Verification (Windows)
- Toolchain: Windows, Node `v24.20.0`, TypeScript `5.6.2`, ESLint `9.39.4`, Vitest `4.1.9`, Vite `6.4.3`, Playwright `1.62.1`.
- `npm run typecheck`, `npm run lint`, `npm run check:contracts`, `npm run build` — passed.
- `npm run test -- --run` — passed (67 test files / 462 tests).
- Playwright E2E — 46/46 passed across `editor-tabs-and-sidebar.spec.ts`, `editor-html-and-bullets.spec.ts` (including new HTML hover-sidebar auto-retract test), `editor-source-wrapping.spec.ts`, `editor-floating-controls.spec.ts`, `editor-behavior.spec.ts`, `workspace-ux.spec.ts`, `quick-notes-in-app.spec.ts`, and `editor-builtin-themes.spec.ts`.
- Visually verified rendered dark & light screenshots (`outline-dark.png`, `outline-light.png`, `sidebar-focus-source.png`, `collection-picker.png`).
- Non-Windows platforms were not tested (Windows-only scope, `DEC-013`).
