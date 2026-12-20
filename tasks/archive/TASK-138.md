## TASK-138 — Compact sidebar with sticky file actions and VS Code editor tabs

**State:** Done
**Current Step:** Completed

### Description
Compact the sidebar chrome so the file tree gets significantly more vertical room, keep the add-file / add-folder / create-group toolbar fixed while scrolling the file list, and convert the top editor bar into a VS Code-style multi-tab strip with click-to-switch, close buttons, middle-click close, active accent indicator, dirty dots, and safe save-guarded tab closing.

### Scope
- `src/components/sidebar/Sidebar.tsx`
- `src/styles/workspace-polish.css`
- `src/components/shell/AppShell.css`
- `src/features/editor/editorTabs.ts`
- `src/components/editor/EditorToolbar.tsx`
- `src/workflows/AppLifecycleWorkflow.ts`
- `src/App.tsx`
- `src/features/editor/editorTabs.test.ts`
- `e2e/editor-tabs-and-sidebar.spec.ts`
- `CHANGELOG.md`, `codebase.md`, `task.md`, `tasks/archive/TASK-138.md`

### Related
- `codebase.md → Project Structure`, `codebase.md → Stores and workflow coordination`

### Requirements
- [x] Sidebar top chrome (brand header, collection switcher, single-row New note / Quick Open / Search in notes bar, compact tree rows & footer) is tightened so the file tree displays substantially more vertical space
- [x] The `Files` action bar (`Add Markdown files`, `Add folder reference`, `Create virtual group`) stays pinned (`position: sticky`) and does NOT scroll away when scrolling the file list
- [x] Top editor header renders VS Code-style open document tabs per collection with file-type icon, filename, active top-accent indicator, unsaved dirty dot, close button, middle-click close, and horizontal scrolling
- [x] Switching tabs activates the target document; closing an inactive tab leaves the current document untouched; closing the active tab respects the save barrier and switches to the adjacent tab (or overview when last tab closes)
- [x] All existing sidebar/toolbar accessibility labels and E2E regressions pass on Windows
- [x] Unit tests, browser E2E tests, typecheck, lint, contracts, and production build pass on Windows

### Steps
- [x] Step 1 — Compact `Sidebar.tsx` and `workspace-polish.css` and pin `.active-col-actions` while scrolling → verify: file-action bar remains fixed on scroll and sidebar header height drops substantially
- [x] Step 2 — Create `src/features/editor/editorTabs.ts` and refactor `EditorToolbar.tsx`, `AppLifecycleWorkflow.ts`, `App.tsx`, and CSS into a VS Code-style tab bar → verify: compiles cleanly with `npm run typecheck`
- [x] Step 3 — Add unit tests (`editorTabs.test.ts`) and Playwright browser E2E tests (`e2e/editor-tabs-and-sidebar.spec.ts`) → verify: all new and existing tests pass
- [x] Step 4 — Run full Windows gates (`typecheck`, `lint`, `check:contracts`, `test`, `build`, Playwright), update `CHANGELOG.md` and `codebase.md`, archive `TASK-138`, and commit cleanly → verify: all gates exit 0 and commit hash recorded

### Verification
- Windows environment (frontend-only change, no Rust edits): Node v24.20.0, TypeScript 5.6.2, ESLint 9.39.4, Vitest 4.1.9, Vite 6.0.3, Playwright 1.62.1 (Chromium headless shell 151.0.7922.34).
- `npm run typecheck`: passed (0 errors).
- `npm run lint`: passed (0 errors, 0 warnings).
- `npm run check:contracts`: passed.
- `npm run test -- --run`: passed (67 test files, 458 tests, including `src/features/editor/editorTabs.test.ts`).
- `npm run build`: passed (`vite build` succeeded in 5.96s).
- Playwright browser regressions (30/30 passed):
  - `e2e/editor-tabs-and-sidebar.spec.ts`: 2/2 passed (compact sidebar, sticky Files actions on scroll, multi-tab switching, inactive/active close, `Ctrl+W`).
  - `e2e/workspace-ux.spec.ts`: 15/15 passed.
  - `e2e/editor-floating-controls.spec.ts`: 6/6 passed.
  - `e2e/editor-add-files.spec.ts`: 3/3 passed.
  - `e2e/editor-behavior.spec.ts`: 3/3 passed.
  - `e2e/editor-startup.spec.ts`: 1/1 passed.
- Linux/macOS not verified (Windows-only scope per DEC-013).

### Log
- 2026-12-20 — Created and started TASK-138 for compact sidebar, sticky file/group actions, and VS Code-style editor tabs.
- 2026-12-20 — Implemented compact sidebar, sticky Files toolbar, and VS Code-style editor tab strip; fixed tab entryId resolution and zero-layout-shift hydration pill; verified all Windows gates. Commit `7198312`.
- 2026-12-20 — Marked Done and archived.
