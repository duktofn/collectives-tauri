## TASK-158 — Sidebar, topbar, dynamic right sidebar, right search bar, and icon UX updates from USER_REVIEW

**State:** Done
**Current Step:** Completed

### Description
Apply the UI layout, search bar, dynamic right sidebar, and icon modifications requested in `USER_REVIEW.md` (with reference images `Group 3.png`, `Pasted image 20261221174915.png`, `Pasted image 20261221175008.png`, `Pasted image 20261221175548.png`, and `Pasted image 20261221181923.png`).

### Scope
- `crates/collectives-gpui/src/actions.rs`
- `crates/collectives-gpui/src/shell/`
- `crates/collectives-gpui/src/sidebar/`
- `crates/collectives-gpui/src/editor/view.rs` (mode switcher icons and `Ctrl+F` pass-through)
- `crates/collectives-gpui/src/editor/table.rs` (table toolbar icons)
- `crates/collectives-gpui/src/app.rs`

### Related
- `USER_REVIEW.md`, `Group 3.png`, `TASK-156`, `TASK-157`

### Requirements
- [x] Left sidebar matches `Group 3.png`: `"Search Files…"` input bar filtering collection files live in the file tree, with add-file / add-folder / `+` group icon buttons on the top row, and `FILES` header with content-search icon + `"+ Note"` accent pill on the second row
- [x] Remove the duplicate search icons and the star (`Pasted image 20261221174915.png`)
- [x] Remove the pin/open-sidebar button inside the peeking dynamic sidebar (the topbar already has one)
- [x] Replace the Quick Notes icon with the pen-line icon (`Pasted image 20261221181923.png`)
- [x] Make the right sidebar dynamic hover-reveal too, with the topbar right-sidebar toggle button behaving the same as the left one (for the right side)
- [x] Add an in-document search bar to the right sidebar (styled like the left sidebar search bar) that works like `Ctrl+F`, redirects `Ctrl+F` to open/focus it, and displays matching lines/snippets in the Outline area (clicking jumps to the match)
- [x] Replace the `Read` / `Write` / `Source` text switcher (`Pasted image 20261221175548.png`) with crisp icons + tooltips
- [x] Replace the table `+ Row − Row + Col − Col Align` text toolbar (`Pasted image 20261221175008.png`) with a friendlier icon toolbar with tooltips

### Steps
- [x] Step 1 — Implement left sidebar `Group 3.png` layout & live file tree filtering, remove duplicate search/star and peeking pin button, make right sidebar dynamic hover-reveal, and wire right-sidebar `Ctrl+F` search bar displaying matches in Outline → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace` pass
- [x] Step 2 — Swap Quick Notes, editor mode switcher, and table toolbar controls to clean Lucide icons with tooltips and add unit tests → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace` pass

### Handoff
- Branch: `GPUI`
- Base commit: `b600ede`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (293/293 passed: 132 `collectives-gpui` including `all_ui_icon_assets_exist_in_collectives_assets`, `flatten_matching_entries_finds_files_in_collapsed_groups_and_folder_refs`, `search_in_document_handles_unicode_and_multiple_matches`, and `right_hover_reveal_mirrors_viewport_right_edge`, plus 161 `tauri-app`).
- Commit: `b600ede`.

### Log
- 2026-12-22 — Created verbatim from `USER_REVIEW.md`.
- 2026-12-25 — Expanded with right-sidebar `Ctrl+F` search bar requirement added to `USER_REVIEW.md` and started (`On-Going`).
- 2026-12-25 — Completed all requirements, verified 293/293 workspace tests + fmt/clippy green, committed `b600ede`, and archived.
