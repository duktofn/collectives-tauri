## TASK-135 — Add bullet list spacing and standalone HTML View/Source modes

**State:** Done
**Current Step:** Completed

### Description
Add visual indentation and spacing to bullet/ordered list items in Markdown Write and Read modes, and add a sandboxed View (Read) mode alongside Source mode exclusively for standalone `.html`/`.htm` files (skipping Write mode and keeping HTML unrendered inside Markdown notes).

### Scope
- `src/lib/cm-extensions/render-decorations.ts`
- `src/components/editor/Editor.css`
- `src/shared/htmlPreview.ts`
- `src/features/editor/documentSession.ts`
- `src/components/editor/HtmlPreview.tsx`
- `src/components/editor/EditorModeSwitcher.tsx`
- `src/components/editor/EditorToolbar.tsx`
- `src/components/editor/EditorSurface.tsx`
- `src/components/editor/Editor.tsx`
- `src/lib/cm-extensions/render-decorations.test.ts`
- `src/components/editor/HtmlPreview.test.tsx`
- `e2e/editor-html-and-bullets.spec.ts`
- `CHANGELOG.md`, `codebase.md`, `task.md`, `tasks/archive/TASK-135.md`

### Related
- `codebase.md → Editor`, `decisions.md → DEC-001`

### Requirements
- [x] Bullet and ordered list lines render with clear visual left indentation, depth progression, marker spacing, and vertical breathing room in Write and Read modes without altering Markdown source
- [x] Standalone `.html` and `.htm` files support exactly two modes: Read (`view`, sandboxed rendered HTML) and Source (`edit-source`), skipping Write (`edit-render`)
- [x] HTML written inside Markdown (`.md` / `.markdown`) files is NOT rendered
- [x] Switching an `.html` file between Source and Read reflects live edits and preserves CodeMirror undo history and save state; read-only HTML stays in Read mode
- [x] Other `text-source` files remain Source-only
- [x] Sandboxed HTML iframe prevents script execution and parent/Tauri access (`sandbox=""`, `referrerpolicy="no-referrer"`)
- [x] Unit tests, browser E2E tests, typecheck, lint, contracts, and production build pass on Windows

### Steps
- [x] Step 1 — Decorate list items and style bullet/ordered spacing in `render-decorations.ts` and `Editor.css` → verify: render decoration tests pass
- [x] Step 2 — Implement `isHtmlFilePath`, documentSession HTML mode handling, `HtmlPreview`, and mode switcher/toolbar/editor wiring → verify: compiles cleanly with `npm run typecheck`
- [x] Step 3 — Add unit tests and Playwright E2E regressions for bullet spacing and standalone HTML View/Source modes → verify: all new and existing tests pass
- [x] Step 4 — Run full Windows validation gates (`typecheck`, `lint`, `check:contracts`, `test`, `build`, Playwright) → verify: all gates pass
- [x] Step 5 — Update `CHANGELOG.md`, `codebase.md`, archive `TASK-135`, and commit cleanly → verify: clean git status and recorded commit hash

### Verification
- Windows environment (frontend-only change, no Rust edits): Node v24.20.0, TypeScript 5.6.2, ESLint 9.39.4, Vitest 4.1.9, Vite 6.0.3, Playwright 1.62.1 (Chromium headless shell 151.0.7922.34).
- `npm run typecheck`: passed (0 errors).
- `npm run lint`: passed (0 errors, 0 warnings).
- `npm run check:contracts`: passed.
- `npm run test -- --run`: passed (65 test files, 452 tests, including 4 new tests in `src/components/editor/HtmlPreview.test.tsx` and list-spacing/Markdown-HTML tests in `src/lib/cm-extensions/render-decorations.test.ts`).
- `npm run build`: passed (`vite build` succeeded in 9.21s).
- Playwright browser regressions (26/26 passed):
  - `e2e/editor-html-and-bullets.spec.ts`: 2/2 passed.
  - `e2e/editor-typing-qol.spec.ts`: 4/4 passed.
  - `e2e/editor-inline-formatting.spec.ts`: 12/12 passed.
  - `e2e/editor-source-wrapping.spec.ts`: 2/2 passed.
  - `e2e/editor-floating-controls.spec.ts`: 6/6 passed.
- Linux/macOS not verified (Windows-only scope per DEC-013).

### Log
- 2026-12-20 — Created and started TASK-135 per user request for bullet spacing and standalone HTML View/Source modes.
- 2026-12-20 — Implemented bullet list indentation/spacing and standalone HTML Read/Source modes; verified Windows typecheck/lint/contracts/unit/build/Playwright gates. Commit `2337457`.
- 2026-12-20 — Marked Done and archived.
