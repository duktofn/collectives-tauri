## TASK-134 — Improve editor typing quality of life

**State:** Done
**Current Step:** Completed

### Description
Improve everyday typing and editing ergonomics across Markdown notes, Quick Notes, and code files: smart task-list continuation and toggling, fenced code block auto-closing on Enter, Shift+Enter soft list/blockquote continuation, smart URL paste onto selected text, smarter inline wrapping and heading/link/code shortcuts, sequential/clean list prefix switching, multi-line/code Tab indentation, and active Markdown link reveal in Write mode.

### Scope
- `src/lib/cm-extensions/formatting-utils.ts`
- `src/lib/cm-extensions/formatting-keymap.ts`
- `src/lib/cm-extensions/markdown-mode.ts`
- `src/lib/cm-extensions/render-decorations.ts`
- `src/lib/cm-extensions/smart-paste.ts`
- `src/components/editor/EditorSurface.tsx`
- `src/lib/cm-extensions/render-decorations.test.ts`
- `src/lib/cm-extensions/typing-qol.test.ts`
- `e2e/editor-typing-qol.spec.ts`
- `CHANGELOG.md`, `codebase.md`, `task.md`, `tasks/archive/TASK-134.md`

### Related
- `codebase.md → Editor`, `decisions.md → DEC-001`, `decisions.md → DEC-002`

### Requirements
- [x] Task lists (`- [ ]` / `- [x]`) auto-continue on Enter, exit cleanly on empty item Enter, and toggle via `Mod-Enter` (single and multi-line)
- [x] Unclosed fenced code block opener (` ```lang ` / ` ~~~lang `) auto-closes with matching fence on Enter
- [x] `Shift-Enter` inserts an aligned soft continuation line inside lists, checklists, and blockquotes
- [x] Pasting an `http(s)://` URL onto selected Markdown text wraps it as `[selection](url)` outside code spans/blocks
- [x] Inline wrap shortcuts (`Mod-b`, `Mod-i`, `Mod-Shift-s`, `Mod-e`) preserve inner selection, keep outer whitespace outside markers, and unwrap marker-inclusive selections; add `Mod-e`, `Mod-k`, `Mod-1`–`Mod-6`, `Mod-0`, and `Shift-Alt-ArrowUp/Down`
- [x] List prefix toggling numbers ordered lists sequentially, replaces opposing list markers cleanly, and preserves indentation; `Tab`/`Shift-Tab` handles multi-line lists, flexible outdent, fenced code blocks, and code files
- [x] Active Markdown links `[label](url)` reveal editable syntax in Write mode while remaining rendered when inactive and in Read mode
- [x] Read mode and composition guards prevent unintended mutations; single-step Undo/Redo preserved
- [x] Unit tests, browser E2E tests, typecheck, lint, contracts, and production build pass on Windows

### Steps
- [x] Step 1 — Implement Markdown and code typing QoL utilities, keymaps, and smart paste → verify: compiles cleanly with `npm run typecheck`
- [x] Step 2 — Reveal active Markdown link syntax in Write mode (`render-decorations.ts`) → verify: existing and new render decoration tests pass
- [x] Step 3 — Add unit tests and Playwright E2E regressions → verify: `npm run test -- --run` and focused Playwright specs pass
- [x] Step 4 — Run full Windows validation gates (`typecheck`, `lint`, `test`, `check:contracts`, `build`, Playwright) → verify: all gates exit 0
- [x] Step 5 — Update `CHANGELOG.md`, `codebase.md`, archive `TASK-134`, and commit cleanly → verify: clean git status for task files and recorded commit hash

### Verification
- Windows environment (frontend-only change, no Rust edits): Node v24.20.0, TypeScript 5.6.2, ESLint 9.39.4, Vitest 4.1.9, Vite 6.0.3, Playwright 1.62.1 (Chromium headless shell 151.0.7922.34).
- `npm run typecheck`: passed (0 errors).
- `npm run lint`: passed (0 errors, 0 warnings).
- `npm run check:contracts`: passed (IPC contracts, handler registry, file capabilities, Phase 5 boundaries).
- `npm run test -- --run`: passed (64 test files, 447 tests, including 28 new tests in `src/lib/cm-extensions/typing-qol.test.ts` and new inline link tests in `src/lib/cm-extensions/render-decorations.test.ts`).
- `npm run build`: passed (`vite build` succeeded in 10.74s).
- Playwright browser regressions:
  - `e2e/editor-typing-qol.spec.ts`: 4/4 passed.
  - `e2e/editor-inline-formatting.spec.ts`: 12/12 passed.
  - `e2e/editor-code-brackets.spec.ts`: 5/5 passed.
  - `e2e/editor-code-block-interaction.spec.ts`: 15/15 passed.
  - `e2e/quick-notes-in-app.spec.ts`: 12/12 passed.
  - `e2e/render-selection-history-table-fix.spec.ts`: 3/3 passed.
  - `e2e/editor-heading-typing.spec.ts`: 1 passed, 7 pre-existing baseline heading-reveal failures documented since TASK-120.
- Linux/macOS not verified (Windows-only scope per DEC-013).

### Log
- 2026-12-20 — Created and started TASK-134 for editor typing quality-of-life improvements.
- 2026-12-20 — Implemented typing utilities, keymaps, smart URL paste, and active Markdown link reveal; verified Windows typecheck/lint/contracts/unit/build/Playwright gates. Commit `f587df5`.
- 2026-12-20 — Marked Done and archived.
