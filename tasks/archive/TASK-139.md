# TASK-139 — Polish topbar collection picker, Obsidian tabs, quotes, tables, refresh, and HTML initial render

**State:** Done
**Commit:** `d55b065`
**Date:** 2026-12-20

## Description
Move the Collectives brand and collection switcher into the custom `WindowFrame` top title bar (freeing sidebar space), remove Back/Forward arrows and restyle editor tabs in an Obsidian-inspired rounded-tab style, fix tab switching across non-Markdown FolderRef files, fix immediate initial rendering of standalone `.html`/`.htm` files, hide inactive Markdown blockquote `>` markers in Write/Read modes, expand Markdown tables horizontally with smoother hover `+`/`−` row/column controls, and add a floating bottom-left Refresh render button in render modes.

## Requirements
- [x] Collection name and switcher dropdown live inside the `WindowFrame` top title bar; `Sidebar` removes duplicated brand and collection picker
- [x] Blockquote `>` markers (`QuoteMark`) are hidden when inactive in Write mode and in Read mode, and revealed on the active line in Write mode
- [x] Back/Forward buttons are removed from the editor tab bar; tabs use Obsidian-style rounded active surfaces and clean separators
- [x] Tab switching works reliably across collection files AND non-Markdown FolderRef children (e.g., `.html`, `.ts`, `.json`) without closing the editor
- [x] Standalone `.html` / `.htm` files render immediately on open without needing to toggle Source → Read
- [x] Markdown tables expand wider to show more columns/data, with smoother hover-grace `+`/`−` row/column controls, tooltips, and active row/column highlight
- [x] A floating Refresh render button appears at the bottom-left of the editor pane in render modes (Markdown Write/Read and HTML Read; hidden in Source) and re-renders cleanly
- [x] Unit tests, browser E2E tests, typecheck, lint, contracts, and production build pass on Windows

## Verification (Windows)
- Toolchain: Windows, Node `v24.20.0`, TypeScript `5.6.2`, ESLint `9.39.4`, Vitest `4.1.9`, Vite `6.4.3`, Playwright `1.62.1` (Chromium headless shell).
- `npm run typecheck` — passed (0 errors).
- `npm run lint` — passed (`eslint . --max-warnings 0`).
- `npm run check:contracts` — passed (39 commands, 4 events, 2 file capability kinds / 34 extensions, 0 boundary violations).
- `npm run test -- --run` — passed (67 test files / 462 tests).
- `npm run build` — passed (`vite build` cleanly bundled `dist/`).
- Playwright E2E — 42/42 passed across `editor-tabs-and-sidebar.spec.ts`, `editor-html-and-bullets.spec.ts`, `render-selection-history-table-fix.spec.ts`, `editor-table-interaction.spec.ts`, `workspace-ux.spec.ts`, `editor-floating-controls.spec.ts`, `editor-behavior.spec.ts`, `editor-startup.spec.ts`, and `editor-builtin-themes.spec.ts`.
- Non-Windows platforms were not tested (Windows-only rebuild scope, `DEC-013`).

## Log
- 2026-12-20 — Extracted `CollectionPicker.tsx` into `WindowFrame` topbar and consolidated `Sidebar.tsx` into a single compact top action bar.
- 2026-12-20 — Fixed non-Markdown FolderRef tab misclassification (`App.tsx`, `editorTabs.ts`, `NavigationWorkflow.ts`) and immediate initial HTML preview rendering (`Editor.tsx`, `HtmlPreview.tsx`, `documentSession.ts`).
- 2026-12-20 — Hid inactive `QuoteMark` (`>`) tokens with nested blockquote depth styling (`render-decorations.ts`, `Editor.css`), removed tab-bar Back/Forward arrows (`EditorToolbar.tsx`), and styled tabs in Obsidian style (`workspace-polish.css`).
- 2026-12-20 — Widened workspace Markdown tables, refined hover `+`/`−` controls (`table-widget.ts`, `Editor.css`), and added the bottom-left Refresh render button (`EditorSurface.tsx`, `Editor.tsx`).
- 2026-12-20 — Verified on Windows and committed `d55b065`.
