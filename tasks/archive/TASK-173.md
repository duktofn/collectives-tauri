## TASK-173 — Fix table/chart scroll, crowded chart labels, and horizontal overflow edge fades

**State:** Done
**Current Step:** Completed — committed as `9c7c57f`

### Description
Address `USER_REVIEW.md` Issue 1, Issue 3, and Improvement 1: plain wheel over Markdown tables scrolls the note vertically while `Shift+Scroll` scrolls the table horizontally; wide charts hide redundant overlapping x-axis names when a legend is shown and scroll horizontally like tables; tables, charts, and topbar tabs render edge-fade gradients on whichever horizontal side(s) have more scrollable content.

### Scope
- `crates/collectives-gpui/src/editor/hscroll.rs`
- `crates/collectives-gpui/src/editor/mod.rs`
- `crates/collectives-gpui/src/editor/table.rs`
- `crates/collectives-gpui/src/editor/chart.rs`
- `crates/collectives-gpui/src/shell/window_frame.rs`

### Related
- `USER_REVIEW.md` (Issue 1, Issue 3, Improvement 1), `TASK-142`, `TASK-168`

### Requirements
- [x] Plain scroll wheel over a Markdown table scrolls the note vertically without scrolling the table horizontally; `Shift+Scroll` scrolls wide tables horizontally
- [x] Charts with a legend or many columns do not overlap unreadable bar labels along the x-axis, and wide charts support horizontal scrolling
- [x] Horizontal edge-fade overlays appear on sides with remaining scrollable content for tables, charts, and topbar tabs

### Steps
- [x] Step 1 — Implement changes via parallel subagent and add unit tests → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`
- [x] Step 2 — Integrate onto `GPUI`, verify workspace checks, commit and archive → verify: commit `9c7c57f` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `9c7c57f`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui --lib`: PASS (`139` passed, `0` failed, including 14 new unit tests; `158/158` including all integration suites on clean worktree).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Issue 1, Issue 3, Improvement 1) and started in parallel subagent wave.
- 2026-12-27 — Implemented `hscroll.rs` Shift+Scroll gating & gradient edge fades, table/chart/tab-strip fade integration, and chart X-axis de-cluttering + horizontal scroll; verified and committed `9c7c57f`, archived.
