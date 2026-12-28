## TASK-181 — Fix PDF infinite loading and broken scrolling in PdfView

**State:** Done
**Current Step:** Completed — committed as `94dde6c`

### Description
User testing revealed that PDFs stayed stuck loading and already-loaded pages could not be scrolled. Root causes in `crates/collectives-gpui/src/editor/pdf_view.rs`: (1) non-flex/unconstrained body wrappers let `scroll_viewport` expand to full content height (`max_offset = 0`, blocking scrolling); (2) `ScrollHandle` wheel/drag scrolling did not notify `PdfView` to schedule newly visible pages; (3) per-page `Pdf::new` + `PdfDocument::from_bytes` re-parsed the entire PDF 3× per page concurrently without prioritizing visible bitmaps; and (4) failed/panicking page renders were never recorded in a terminal error state, causing infinite retry loops on `"Rendering page X…"`.

### Scope
- `crates/collectives-gpui/src/editor/pdf_view.rs`
- `crates/collectives-gpui/src/editor/view.rs`

### Related
- `TASK-179`

### Requirements
- [x] PDF viewport scrolls smoothly via mouse wheel, scrollbar drag, PageUp/PageDown, and toolbar Prev/Next/Jump across all loaded and unloaded pages
- [x] Scrolling updates `current_page` and immediately schedules rendering for newly visible pages
- [x] PDF parses once per document (reusing `hayro::Pdf` + `RenderCache` and `pdf_oxide::PdfDocument`), prioritizing visible page bitmaps over text extraction and prefetch so pages appear quickly and finish loading cleanly
- [x] Render/parse errors and parser panics terminate cleanly with per-page/document error UI instead of retrying infinitely

### Steps
- [x] Step 1 — Fix scroll viewport layout (`absolute().inset_0()` inside constrained `flex_1().min_h_0().overflow_hidden()`), add `PdfScrollObserver` + `on_scroll` notifications, build 8 MiB-stack single-parse background PDF worker with bitmap-first priority + `catch_unwind` + `failed_pages` state → verify: new unit tests pass
- [x] Step 2 — Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p collectives-gpui --lib`, and `cargo build -p collectives-gpui`, then commit and archive `TASK-181` → verify: commit `94dde6c` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `94dde6c`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui --lib`: PASS (`171` passed, `0` failed, including 2 new PDF scroll-window and single-parse worker priority tests).
- `cargo build -p collectives-gpui`: PASS (`target\debug\collectives-gpui.exe` built cleanly).

### Log
- 2026-12-28 — Created from user report ("pdf load mãi không xong, không cuộn được các phần đã load").
- 2026-12-28 — Fixed PdfView viewport scroll constraints, added `PdfScrollObserver`, replaced per-page re-parsing with a single-parse prioritized worker thread + `catch_unwind` + `failed_pages` retry state; verified `fmt`/`clippy`/`test`, committed `94dde6c`, and archived.
