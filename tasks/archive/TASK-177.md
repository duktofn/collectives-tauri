## TASK-177 — Add Quick Notes global Ctrl+Shift+Q hotkey, bulk delete, and empty-note cleanup on close

**State:** Done
**Current Step:** Completed — committed as `296b148`

### Description
Address `USER_REVIEW.md` Improvement 3: register a Windows system-wide `Ctrl+Shift+Q` global hotkey (plus in-app binding) to open/focus/toggle Quick Notes; add multi-select `Delete selected` and `Delete all` actions in the Quick Notes library; and automatically delete empty Quick Notes (both title and content blank) when Quick Notes is closed.

### Scope
- `crates/collectives-gpui/src/quick_notes/hotkey.rs`
- `crates/collectives-gpui/src/quick_notes/mod.rs`
- `crates/collectives-gpui/src/quick_notes/companion.rs`
- `crates/collectives-gpui/src/state/quick_notes.rs`
- `crates/collectives-gpui/src/state/mod.rs`
- `crates/collectives-gpui/src/actions.rs`
- `crates/collectives-gpui/src/app.rs`

### Related
- `USER_REVIEW.md` (Improvement 3), `DEC-021`, `DEC-025`, `TASK-163`

### Requirements
- [x] System-wide `Ctrl+Shift+Q` shortcut on Windows opens/focuses/toggles Quick Notes even when Collectives is not focused
- [x] Quick Notes library supports selecting multiple notes for `Delete selected` and a `Delete all` action with confirmation
- [x] Closing Quick Notes automatically deletes empty quick notes (empty/whitespace-only title and body)

### Steps
- [x] Step 1 — Implement changes via parallel subagent and add unit tests → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`
- [x] Step 2 — Integrate onto `GPUI`, verify full workspace tests, commit and archive → verify: commit `296b148` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `296b148`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p tauri-app`: PASS (`163` passed, `0` failed on clean worktree).
- `cargo test -p collectives-gpui --lib --tests`: PASS (`149` passed, `0` failed on clean worktree including 5 new tests; `148/149` on main workspace where 1 pre-existing showcase test fails only due to user's unstaged edit to `docs/samples/orbital-mission-showcase.md`).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Improvement 3) and started in parallel subagent wave.
- 2026-12-27 — Implemented Windows global `Ctrl+Shift+Q` hotkey, multi-select `Delete selected` / `Delete all`, and auto-prune of empty Quick Notes on close; committed `296b148` and archived.
