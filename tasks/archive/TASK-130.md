## TASK-130 — Repair collection overview file alignment and visual hierarchy
**State:** Done
**Current Step:** Complete — implementation d3ee62c; verified.
### Description
The screenshot shows Seti icons taking half the row width because the generic direct-span text rule also styles FileTypeIcon's span. Keep icons compact, align file text beside them, and improve the overview list's spacing and hierarchy.
### Scope
- src/components/shell/WorkspaceHome.tsx, src/styles/workspace-polish.css
- e2e/workspace-ux.spec.ts, CHANGELOG.md, task/archive.
### Requirements
- [x] Compact fixed icon, adjacent filename/path, trailing chevron; long paths do not distort layout.
- [x] Polished dark/light and compact-window overview; keyboard/click navigation preserved.
### Steps
- [x] Repair scoped layout and list presentation → browser geometry/screenshots.
- [x] Type/lint/build and focused workspace regressions → commit/archive.
### Handoff
- Base 56dbe65; preserve unrelated .vscode/extensions.json. Next: explicit text-wrapper class and three-column file rows.
### Verification
Windows TypeScript 5.6.3 / Node 24.20.0: typecheck, zero-warning lint and frontend production build pass. All 11 existing workspace browser cases passed; four new dark/light × 1280/820px geometry cases passed after correcting the fixture to five Markdown notes (the overview intentionally filters out JSON). Checks verify 18px icons, adjacent text, trailing arrows, compact row heights, long-title/path ellipsis and keyboard opening. Screenshots visually reviewed under artifacts/task130. No Rust/native/CI change; existing bundle warning remains.
### Log
- 2026-10-27 — Created from collection overview screenshot; confirmed `.workspace-home-note > span` incorrectly targets Seti icon wrapper.

- 2026-10-27 — Replaced generic span styling with an explicit text wrapper and three-column rows; refined bounded list spacing, surface and focus state. Scoped checks passed.

- 2026-10-27 — Focused implementation commit `d3ee62c`; archived complete before TASK-131.
