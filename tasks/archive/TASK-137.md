## TASK-137 — Implement Obsidian-style progressive startup within 1s budget

**State:** Done
**Current Step:** Completed

### Description
Redesign app startup to open immediately like Obsidian and progressively load subsystems in staged waves with a hard 1000 ms maximum delay ceiling: instant CSP-safe boot splash with cached theme, parallel critical-path settings + collections load, single-read last-note restore without flashing EmptyWorkspace, and non-blocking progressive hydration for IPC listeners, custom fonts, identity cache/watcher, entry validation, and recovery drafts.

### Scope
- `index.html`
- `src/index.tsx`
- `src/lib/startupThemeCache.ts`
- `src/lib/themeEngine.ts`
- `src/workflows/startupScheduler.ts`
- `src/workflows/AppLifecycleWorkflow.ts`
- `src/stores/collections.ts`
- `src/App.tsx`
- `src/components/shell/AppShell.css`
- `src/workflows/startupScheduler.test.ts`
- `e2e/editor-startup.spec.ts`
- `CHANGELOG.md`, `codebase.md`, `task.md`, `tasks/archive/TASK-137.md`

### Related
- `codebase.md → Stores and workflow coordination`, `codebase.md → Code Flow`, `decisions.md → DEC-016`

### Requirements
- [x] Window displays an instant, CSP-safe branded boot screen (no inline script) matching the cached theme (`dark`/`light`/accent) before the main JS bundle finishes parsing
- [x] Critical startup path runs settings load, collections metadata load, and close-listener registration in parallel instead of serially
- [x] Restoring a prior collection opens metadata immediately (`deferBackgroundWork: true`) and opens the last note with a single `readFile` call while showing a sleek workspace loading stage instead of flashing EmptyWorkspace
- [x] Non-critical subsystems (collection event listeners, custom fonts, identity cache & filesystem watcher, entry validation, and recovery drafts) hydrate progressively in yielded waves clamped to a 1000 ms maximum startup budget
- [x] Hard 1000 ms deadline guarantees the workspace shell never stays in a startup-blocking state past 1s even if IPC or disk is slow, and cleans up all scheduled timers on unmount
- [x] All existing E2E contracts (including accessibility live-region rules and immediate dialog loading) remain green
- [x] Unit tests, browser E2E startup tests, typecheck, lint, contracts, and production build pass on Windows

### Steps
- [x] Step 1 — Add instant CSP-safe boot splash in `index.html`, `src/lib/startupThemeCache.ts`, and `src/index.tsx` + cache hook in `themeEngine.ts` → verify: compiles cleanly and applies cached theme synchronously
- [x] Step 2 — Create `src/workflows/startupScheduler.ts` with 1000 ms budget ceiling and add deferred hydration support in `src/stores/collections.ts` → verify: scheduler unit tests pass
- [x] Step 3 — Refactor `AppLifecycleWorkflow.ts`, `App.tsx`, and `AppShell.css` for parallel critical startup + progressive background waves + Obsidian-style startup shell/status → verify: `npm run typecheck` and `npm run lint` pass
- [x] Step 4 — Add unit tests (`startupScheduler.test.ts`) and Playwright browser E2E startup test (`e2e/editor-startup.spec.ts`) → verify: all unit and Playwright suites pass
- [x] Step 5 — Run full Windows gates (`typecheck`, `lint`, `check:contracts`, `test`, `build`, Playwright), update `CHANGELOG.md` and `codebase.md`, archive `TASK-137`, and commit cleanly → verify: all gates exit 0 and commit hash recorded

### Verification
- Windows environment (frontend-only change, no Rust edits): Node v24.20.0, TypeScript 5.6.2, ESLint 9.39.4, Vitest 4.1.9, Vite 6.0.3, Playwright 1.62.1 (Chromium headless shell 151.0.7922.34).
- `npm run typecheck`: passed (0 errors).
- `npm run lint`: passed (0 errors, 0 warnings).
- `npm run check:contracts`: passed.
- `npm run test -- --run`: passed (66 test files, 456 tests, including 4 new tests in `src/workflows/startupScheduler.test.ts`).
- `npm run build`: passed (`vite build` succeeded in 5.92s).
- Playwright browser regressions:
  - `e2e/editor-startup.spec.ts`: 1/1 passed (single `read_file`, active note rendered before slow watcher/validation finishes, `< 1000 ms`, theme cached).
  - `e2e/editor-floating-controls.spec.ts`: 6/6 passed.
  - `e2e/editor-missing-file.spec.ts`: 2/2 passed.
  - `e2e/workspace-ux.spec.ts`: 15/15 passed.
  - `e2e/phase6.accessibility.spec.ts` (`playwright.phase6.config.ts`): 2/2 passed.
- Linux/macOS not verified (Windows-only scope per DEC-013).

### Log
- 2026-12-20 — Created and started TASK-137 for Obsidian-style progressive startup within 1s budget.
- 2026-12-20 — Implemented instant boot splash, theme cache, 1000 ms progressive startup scheduler, deferred collection hydration, and single-read note restore; verified all Windows gates. Commit `8b20100`.
- 2026-12-20 — Marked Done and archived.
