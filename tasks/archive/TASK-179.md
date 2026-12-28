## TASK-179 — Add native PDF rendering and text selection/copy for PDF and HTML views

**State:** Done
**Current Step:** Completed — committed as `8698803`

### Description
Address `USER_REVIEW.md` Feature 2 and Feature 3: render `.pdf` files natively in-app with multi-page navigation and zoom, and add text selection + copy (`Ctrl+C`, `Ctrl+A`, drag select, right-click `Copy`/`Search`) for both rendered PDF pages and rendered standalone HTML previews.

### Scope
- `Cargo.lock`, `crates/collectives-gpui/Cargo.toml`
- `src-tauri/src/file_capabilities_generated.rs`, `src-tauri/src/repositories/documents.rs`
- `crates/collectives-gpui/src/editor/pdf_view.rs`, `html_preview.rs`, `media.rs`, `slash_menu.rs`, `view.rs`, `mod.rs`
- `crates/collectives-gpui/src/shell/app_shell.rs`, `state/app_state.rs`, `state/document_session.rs`, `state/file_cache.rs`, `types.rs`

### Related
- `USER_REVIEW.md` (Feature 2, Feature 3), `TASK-165`, `DEC-026`

### Requirements
- [x] `.pdf` files open and render natively inside Collectives with multi-page display, scrolling, page navigation, and zoom controls
- [x] Users can highlight/select and copy (`Ctrl+C` / context menu) text directly inside rendered PDF pages
- [x] Users can highlight/select and copy (`Ctrl+C` / context menu) text directly inside rendered HTML previews

### Steps
- [x] Step 1 — Implement changes via parallel subagent and add unit tests → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`
- [x] Step 2 — Integrate onto `GPUI`, resolve `FileKind`/`DocumentFileKind` overlap with `TASK-178`, verify workspace checks, commit and archive → verify: commit hash recorded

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
- `cargo test -p tauri-app`: PASS (`62` unit + all integration suites passed, `0` failed).
- `cargo test -p collectives-gpui --lib`: PASS (`167` passed, `0` failed, including 6 new PDF rasterization, `pdf_oxide` text extraction/selection, and HTML multi-block selection tests).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Feature 2, Feature 3) and started in parallel subagent wave.
- 2026-12-28 — Integrated onto `GPUI`, fixed 4 clippy lints, verified `fmt`/`clippy`/`test`, committed, and archived.
