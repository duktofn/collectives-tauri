## TASK-131 — Use 12px file-type icons consistently
**State:** Done
**Current Step:** Complete — implementation d272534; verified.
### Scope
- FileTypeIcon.tsx/test; QuickOpenDialog.tsx, EditorToolbar.tsx, WorkspaceHome.tsx, workspace-polish.css
- e2e/workspace-ux.spec.ts; codebase.md (icon-size contract), CHANGELOG.md and task/archive.
### Requirements
- [x] All file-type icon slots use 12px, including tree, overview, Quick Open and editor header.
- [x] Keep recognizable Seti glyphs and adjacent text alignment.
### Steps
- [x] Apply default/overrides and overview column → focused icon/browser/type/lint/build checks.
- [x] Commit and archive.
### Handoff
- Base d3ee62c; preserve unrelated .vscode/extensions.json.
### Verification
Windows TypeScript 5.6.3 / Node 24.20.0: focused FileTypeIcon test passes; eight hierarchy/Quick Open/overview browser cases pass. Additional geometry assertions in three hierarchy/Quick Open cases confirm 12px slots across the tree, editor header and search results; overview cases measure 12px and preserved text spacing in both themes/viewport widths. Typecheck, zero-warning lint and production build pass. Initial lint traversal raced Playwright test-results cleanup (ENOENT); sequential rerun passed without configuration changes. Screenshot reviewed. Existing Vite bundle warning remains.
### Log
- 2026-10-27 — Started from user request to reduce file-type icons to 12px. TASK-130 is committed first.

- 2026-10-27 — Applied shared 12px default, removed 18px overrides and adjusted overview icon column; focused checks passed.

- 2026-10-27 — Focused implementation commit `d272534`; archived complete. No push.
