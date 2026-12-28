## TASK-174 — Isolate sidebar scroll, toggle Settings/Quick Notes, update shortcuts, and focus sidebar Search/Replace

**State:** Done
**Current Step:** Completed — committed as `26fbc91`

### Description
Address `USER_REVIEW.md` Issue 2, Improvement 4, Improvement 5, and Improvement 7: isolate File Tree and Outline/Backlinks scroll events from the underlying note; make topbar Settings and Quick Notes buttons toggle open/close with active visual states; make `Ctrl+P` open and highlight the left sidebar file search bar instead of a modal popup; make `Ctrl+F` and `Ctrl+Shift+F` open and highlight the right sidebar Search / Search-and-Replace in file controls; and update shortcuts (`Ctrl+R` Reload, `Ctrl+F` Search in file, `Ctrl+Shift+F` Search and Replace in file, `Ctrl+\` toggle left sidebar, `Ctrl+Shift+\` toggle right sidebar).

### Scope
- `crates/collectives-gpui/src/actions.rs`
- `crates/collectives-gpui/src/app.rs`
- `crates/collectives-gpui/src/editor/view.rs`
- `crates/collectives-gpui/src/quick_notes/companion.rs`
- `crates/collectives-gpui/src/quick_notes/mod.rs`
- `crates/collectives-gpui/src/shell/app_shell.rs`
- `crates/collectives-gpui/src/shell/mod.rs`
- `crates/collectives-gpui/src/shell/window_frame.rs`
- `crates/collectives-gpui/src/sidebar/sidebar_view.rs`

### Related
- `USER_REVIEW.md` (Issue 2, Improvement 4, Improvement 5, Improvement 7), `TASK-158`

### Requirements
- [x] Scrolling in File Tree or Outline/Backlinks only scrolls that sidebar and never scrolls the open note
- [x] Topbar Settings and Quick Notes buttons toggle open/close like sidebar buttons with active state feedback
- [x] `Ctrl+P` opens/reveals the left sidebar and focuses `"Search Files…"` with a clear visual attention cue; `Ctrl+F` / `Ctrl+Shift+F` open/reveal the right sidebar and focus Search / Search & Replace in File with a clear attention cue
- [x] Shortcuts match spec: `Ctrl+R` Reload, `Ctrl+F` Search in file, `Ctrl+Shift+F` Search and Replace in File, `Ctrl+\` toggle left sidebar, `Ctrl+Shift+\` toggle right sidebar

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
- `cargo test -p collectives-gpui --lib`: PASS (`147` passed, `0` failed; `149/149` including integration tests on clean worktree).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Issue 2, Improvement 4, Improvement 5, Improvement 7) and started in parallel subagent wave.
- 2026-12-28 — Resolved 4 minor overlap hunks with `TASK-177`, verified on `GPUI`, committed, and archived.
