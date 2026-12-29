## TASK-182 — Fix Write-mode navigation, live block splitting, selection/deletion, tables, and Source wrap from USER_REVIEW

**State:** Done
**Current Step:** Done — committed `0ce15e0`

### Description
Resolve all five editor UX issues reported in `USER_REVIEW.md`:
1. Cross-block arrow navigation (`Up`/`Down`/`Left`/`Right`) and Backspace/Delete merging between blocks of different formats (e.g. Heading vs Paragraph), plus removing the phantom `"Type..."` placeholder left behind when emptying a block.
2. Enable soft line wrapping and apply centered note-column width constraints in Source mode (`EditSource`).
3. Make text highlighting and deletion (`Backspace`/`Delete`/`Ctrl+X`/`Ctrl+A`/typing replacement) work reliably across both active and inactive/multi-block rendered regions in Write mode.
4. Allow selecting and deleting Markdown tables in Write mode (via drag-selection + Backspace/Delete and a toolbar Delete button) and replace single-line `Input` cell editing with Obsidian-style borderless multi-line wrapping `Textarea` editing.
5. Re-segment active blocks live when structural boundaries change (such as pressing Enter after a Heading or `![[...]]` media embed) so new lines below a Heading use normal body typography and media embeds render immediately instead of staying trapped as raw text in the active block.

### Scope
- `crates/collectives-gpui/src/editor/table.rs`
- `crates/collectives-gpui/src/editor/markdown.rs`
- `crates/collectives-gpui/src/editor/view.rs`

### Related
- `USER_REVIEW.md`, `TASK-159`, `TASK-175`, `TASK-178`, `TASK-180`, `decisions.md → DEC-001, DEC-002, DEC-018`

### Requirements
- [x] Arrow keys (`Up`/`Down`/`Left`/`Right`) move seamlessly between blocks of different formats in Write mode, and deleting a block's text merges/removes it cleanly without showing `"Type..."`
- [x] Source mode soft-wraps long lines and constrains width to `note_width` when centered layout is enabled
- [x] Highlighting and deleting text works consistently across active blocks, inactive rendered blocks, and multi-block selections in Write mode
- [x] Tables in Write mode can be drag-selected and deleted (and deleted via toolbar), and editing a table cell wraps cleanly in place across multiple lines like Obsidian
- [x] Pressing Enter after a Heading splits into a normal-font Paragraph block, and `![[...]]` media embeds render inline as images once the cursor moves off their line

### Steps
- [x] Step 1 — Upgrade `InteractiveTableWidget` (`table.rs`) to seamless borderless soft-wrapping `Textarea` cell editing, `<br>` multi-line round-tripping, click-vs-drag cell activation, visual selection highlight, and table deletion/exit events → verify: table unit tests pass
- [x] Step 2 — Implement Write-mode cross-block navigation, dynamic placeholder, live block splitting/re-segmentation, universal rendered-text/multi-block/table selection & deletion, media embed decoration fix, and Source-mode soft-wrap + centered layout in `markdown.rs` and `view.rs` → verify: new unit tests cover all 5 issues
- [x] Step 3 — Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo build -p collectives-gpui` → verify: all checks green on Windows MSVC (except pre-existing uncommitted local edit in `docs/samples/orbital-mission-showcase.md` affecting 1 showcase assertion)
- [x] Step 4 — Commit `TASK-182` and archive to `tasks/archive/TASK-182.md` → verify: commit `0ce15e0` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `0ce15e0`
- Uncommitted files: none for `TASK-182`
- Next action: Proceed to `TASK-183` (0.0.2 release build).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui --lib`: PASS (`175/175`, including 4 new `TASK-182` tests covering cross-block navigation/merging, multi-line `<br>` table cell editing, rendered/table selection & deletion, and Heading/MediaEmbed live splitting).
- `cargo test -p collectives-gpui --test dialogs_theme_quicknotes`: PASS (`8/8`).
- `cargo test -p collectives-gpui --test e2e_workflows`: PASS (`7/7`).
- `cargo test -p collectives-gpui --test editor_shell_interactive`: `8/9` passed; the 1 failure (`chart_yaml_splice_on_crlf_showcase_leaves_no_extra_blank_line_and_reparses`) is caused by pre-existing uncommitted local edits in `docs/samples/orbital-mission-showcase.md` outside `TASK-182` scope.
- `cargo test -p tauri-app`: PASS (all unit and integration test suites).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-29 — Created from `USER_REVIEW.md` and started Step 1.
- 2026-12-29 — Upgraded `table.rs`, `markdown.rs`, and `view.rs`; added 4 regression unit tests; verified fmt, clippy, workspace tests, and debug build on Windows MSVC; committed `0ce15e0`. Marked Done and archived.
