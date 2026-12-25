## TASK-172 — Write detailed Windows CPU, RAM, GPU, and IO benchmark reports (MD + HTML)

**State:** Done
**Current Step:** Done — Commit `817c131`

### Description
Document the 5-scenario Windows benchmark of `collectives-gpui.exe` (Empty Baseline, Markdown Showcase with 5 charts, HTML5+CSS+SVG Dashboard, 500-file Preload stress, and Debug vs Release comparison) with full CPU, RAM, GPU, VRAM, Thread/Handle, IO, and startup timelines plus visual charts in both Markdown (`chart` blocks) and standalone HTML5+CSS+SVG.

### Scope
- `docs/samples/collectives-benchmark-report.md`
- `docs/samples/collectives-benchmark-report.html`

### Related
- `TASK-165`, `TASK-167`, `TASK-169`, `TASK-170`, `decisions.md → DEC-005, DEC-026`

### Requirements
- [x] Markdown report includes all 5 scenarios, full tables, startup timelines, engineering analysis, and native Collectives `chart` blocks (`bar`, `line`, `area`, `pie`, `doughnut`)
- [x] HTML report renders cleanly in Collectives' standalone HTML5+CSS+SVG preview with KPI cards, comparison tables, and crisp inline `<svg>` charts
- [x] All temporary benchmark sandboxes (`%TEMP%\collectives-bench*`) and scratch files are deleted after generating the reports
- [x] Real `%APPDATA%\com.collection.note` is never modified

### Steps
- [x] Step 1 — Write `docs/samples/collectives-benchmark-report.md` and `docs/samples/collectives-benchmark-report.html` using exact measured data → verify: 7 native `chart` blocks in MD, 6 inline `<svg>` + 5 `<details>` + zero `<script>` in HTML
- [x] Step 2 — Clean up temporary benchmark directories & scratch files, verify git status, commit `TASK-172` and archive → verify: `VERIFY_LEFT: 0` and commit `817c131` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `817c131`
- Uncommitted files: none
- Next action: None (Done). User can add both files into collection `heheh` via `+` / Add Files.
- Blockers: none

### Verification
- Measured on Windows (`rustc 1.99.0` MSVC), Intel i7-9750H (6C/12T), 15.8 GB RAM, Intel UHD Graphics 630 + GTX 1660 Ti Max-Q, commit `7453415`.
- All 5 scenarios ran sequentially to exit code 0 in isolated `%TEMP%\collectives-bench-*` sandboxes (real `%APPDATA%\com.collection.note` untouched).
- Report validation: MD has 7 `chart` blocks; HTML is 39,616 bytes with 6 inline `<svg>` charts, 5 `<details>` panels, and zero `<script>` tags.
- Cleanup verified: `VERIFY_LEFT: 0` across all 5 `%TEMP%\collectives-bench*` folders and `scratch/`.

### Log
- 2026-12-26 — Created from user request.
- 2026-12-26 — Ran 5-scenario Windows benchmark, generated `collectives-benchmark-report.md` and `collectives-benchmark-report.html`, cleaned up all temp/scratch artifacts, committed `817c131`, marked Done.
