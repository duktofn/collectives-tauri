## TASK-178 — Add Obsidian-style media paste, collection registration, and in-app image/GIF/audio/video playback

**State:** Done
**Current Step:** Completed — committed as `5e16dd6`

### Description
Address `USER_REVIEW.md` Feature 1: support Obsidian-style pasting of images, videos, and audio files into notes (saving files locally, inserting embed syntax, and registering pasted files into the active Collection), inline rendering of images/GIFs/media in Markdown, and native in-app viewers/players for `.png`, `.webp`, `.jpeg`, `.jpg`, `.gif`, `.mp4`, `.mp3`, and `.wav`.

### Scope
- `Cargo.lock`, `crates/collectives-gpui/Cargo.toml`
- `src-tauri/src/file_capabilities_generated.rs`, `src-tauri/src/repositories/documents.rs`, `src-tauri/src/application/services.rs`
- `crates/collectives-gpui/src/editor/media.rs`, `media_paste.rs`, `media_playback.rs`, `markdown.rs`, `wikilink.rs`, `view.rs`, `mod.rs`
- `crates/collectives-gpui/src/types.rs`, `platform.rs`, `shell/icons.rs`, `sidebar/file_tree.rs`, `state/app_state.rs`, `state/document_session.rs`, `state/file_cache.rs`, `app.rs`

### Related
- `USER_REVIEW.md` (Feature 1), `DEC-026`

### Requirements
- [x] Pasting clipboard images or copied media files in a Markdown note saves the file, embeds it so it displays immediately, and adds the file to the active Collection
- [x] Inline images and animated GIFs (`.png`, `.webp`, `.jpeg`, `.jpg`, `.gif`) render in Markdown notes alongside embedded audio/video controls
- [x] Standalone media files (`.png`, `.webp`, `.jpeg`, `.jpg`, `.gif`, `.mp4`, `.mp3`, `.wav`) open in-app with image/GIF display, audio playback (`mp3`/`wav`), and video+audio playback (`mp4`)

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
- `cargo test -p tauri-app`: PASS (`61` unit + all integration suites passed, `0` failed).
- `cargo test -p collectives-gpui --lib`: PASS (`161` passed, `0` failed, including 10 new media classification, GIF decode, clipboard paste, and collection registration tests).

### Log
- 2026-12-27 — Created from `USER_REVIEW.md` (Feature 1) and started in parallel subagent wave.
- 2026-12-28 — Integrated onto `GPUI`, verified `fmt`/`clippy`/`test`, committed, and archived.
