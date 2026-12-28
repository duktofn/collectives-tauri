## TASK-175 — Fix click-to-caret placement, Outline no-overshoot heading highlight, selection contrast, and editor context menu

**State:** Done
**Current Step:** Completed — committed as `0e5401a`

### Description
Address `USER_REVIEW.md` Issue 4, Improvement 6, and Improvement 8: clicking an inactive rendered line/block in Write mode places the caret at the clicked character on the first click; improve text selection contrast across themes so selected text remains legible; show `Search`, `Cut`, `Copy`, `Paste` in the right-click context menu when text is selected; and scroll directly to Outline headings without overshoot/snap-back while highlighting/selecting the target heading text.

### Scope
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/theme/engine.rs`

### Related
- `USER_REVIEW.md` (Issue 4, Improvement 6, Improvement 8), `TASK-159`

### Requirements
- [x] Clicking an inactive Markdown block in Write mode places the caret at the clicked character position on the first click rather than jumping to line end
- [x] Selected text remains clearly readable across dark and light themes
- [x] Right-clicking selected text opens a context menu with `Search`, `Cut`, `Copy`, `Paste`
- [x] Clicking an Outline heading scrolls smoothly directly to the heading with no overshoot/snap-back and highlights/selects that heading text

### Steps
- [x] Step 1 — Implement changes via parallel subagent and add unit tests → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`
- [x] Step 2 — Integrate onto `GPUI`, verify workspace checks, commit and archive → verify: commit hash recorded

### Handoff
- Branch: `GPUI`
- Base commit: recorded in `task.md`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui --lib`: PASS (`151` passed, `0` failed, including 4 new unit tests for click-caret mapping, WCAG selection contrast, context menu spec, and monotonic outline scroll).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Issue 4, Improvement 6, Improvement 8) and started in parallel subagent wave.
- 2026-12-28 — Cherry-picked cleanly onto `GPUI`, verified `fmt`/`clippy`/`test`, committed, and archived.
