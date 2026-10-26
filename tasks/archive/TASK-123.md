## TASK-123 — Show recognizable file-type icons across file navigation
**State:** Done
**Current Step:** Complete — compact VS Code Seti icons verified; implementation committed as dc3e2ac.
### Description
Use the Seti icon set bundled with VS Code for collection files, FolderRef children, Quick Open, workspace overview and the active editor header. Cover JSON, Markdown and other supported formats; use a generic fallback and ship licensed local assets.
### Scope
- Shared file-type presentation, common icon/component styles, tree/search/shell/editor icon consumers, local VS Code Seti font/theme/provenance under `src/assets/file-types/`, shipped attribution under `public/third-party/`, and focused checks.
- Context/task records and English Unreleased changelog.
### Requirements
- [x] File types remain distinguishable in dark/light themes without changing file-opening behavior.
- [x] File, folder and broken-reference states preserve their existing meaning and accessibility.
### Steps
- [x] Implement shared type presentation → verify: representative extensions and UI consumers.
- [x] Verify, document and commit → verify: focused browser/type/lint checks and task hash.
### Handoff
- Branch: codex/phase-b-08-11; base: cf59015. Next: add shared file-type marks and integrate tree, Quick Open, overview and editor header.
### Verification
Windows typecheck, lint and production build passed; all 389 unit tests passed (61 files). Four icon and eleven workspace browser tests passed, covering actual dark/light Seti rendering, 16 px tree/18 px header/search sizes, JSON/Markdown/code types, FolderRef directories, Quick Open and overview. Visual screenshots were inspected. Font bytes match upstream Git blob 6a8a3da7cf05b57901a2d75bfc7acf7067438f07; source pinned to VS Code 9dc0872ed482e3b8d4f07f06568722a074381e9e. MIT/third-party notices are included in built assets. No file-opening policy changed and no Rust source changed.
### Log
- 2026-10-26 — Created from the user's explicit file-type icon request.


- 2026-10-26 — TASK-123 user rejected the small file-outline letter marks as hard to read. Revise this active task to recognizable SVG language/format icons, explicitly including JSON, Markdown and other file types; no icon implementation has been committed yet. TASK-124 remains authorized after the icon task.
- 2026-10-26 — TASK-123 user clarified the desired set is VS Code icons and requested smaller sizing. Replace the uncommitted Material artwork with VS Code's bundled Seti theme, using 16 px tree icons and 18 px Quick Open/header icons; cover language and format associations, including JSON/Markdown.
- 2026-10-26 — Final Seti design, compact sizes, dark/light associations and Windows/frontend checks passed; continuing TASK-124 after this commit.
- 2026-10-26 — Focused implementation commit `dc3e2ac` recorded; continuing TASK-124.
