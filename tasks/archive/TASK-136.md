## TASK-136 — Add Markdown and HTML formatting showcase sample files

**State:** Done
**Current Step:** Completed

### Description
Add a comprehensive Markdown sample note covering every special format supported by Collectives (headings, inline formatting, links, wikilinks, block refs, footnotes, nested/ordered/task lists, blockquotes, horizontal rules, tables, multi-language code blocks, all 5 chart kinds, and unrendered raw HTML check) plus a matching standalone HTML sample file for verifying Read/Source HTML rendering and sandbox isolation.

### Scope
- `docs/samples/orbital-mission-showcase.md`
- `docs/samples/orbital-mission-dashboard.html`
- `task.md`, `tasks/archive/TASK-136.md`

### Related
- `TASK-134`, `TASK-135`

### Requirements
- [x] Markdown showcase file exercises all Collectives special formats (H1–H6, inline styles/nesting, inline links, wikilinks, block IDs, footnotes, nested bullets/ordered/task lists, blockquotes, rules, aligned tables with inline markdown and escaped pipes, multi-language/tilde code blocks, bar/line/area/pie/doughnut charts, and raw HTML staying unrendered in `.md`)
- [x] Standalone HTML showcase file exercises HTML5/CSS3 layout, typography, tables, SVG, `<details>`, `<kbd>`, and a harmless script sandbox-verification probe
- [x] Repo checks (`typecheck`, `lint`, YAML chart parsing validation) pass cleanly

### Steps
- [x] Step 1 — Create `docs/samples/orbital-mission-showcase.md` and `docs/samples/orbital-mission-dashboard.html` → verify: files exist and all 5 chart blocks parse cleanly
- [x] Step 2 — Run `npm run typecheck` and `npm run lint`, archive `TASK-136`, and commit cleanly → verify: gates pass and commit recorded

### Verification
- Windows (Node v24.20.0, TypeScript 5.6.2, ESLint 9.39.4):
  - All 5 `chart` YAML blocks in `docs/samples/orbital-mission-showcase.md` validated with `js-yaml`.
  - `npm run typecheck`: passed (0 errors).
  - `npm run lint`: passed (0 errors, 0 warnings).

### Log
- 2026-12-20 — Created TASK-136 per user request for comprehensive `.md` and `.html` showcase files.
- 2026-12-20 — Added sample `.md` and `.html` showcase files and verified chart YAML, typecheck, and lint. Commit `2a36563`.
- 2026-12-20 — Marked Done and archived.
