## TASK-165 — Implement standalone HTML renderer with embedded CSS styling

**State:** Done
**Current Step:** Done — Commit `0e1c8ea`

### Description
Replace the plain unstyled `TextView::html` preview for standalone `.html`/`.htm` files with an HTML5 + embedded CSS rendering engine supporting `<style>` blocks, inline `style="..."` attributes, CSS custom properties (`var(--...)`), CSS selectors & specificity cascade, flex/grid/block layout, colors & linear gradients, borders/radius/shadows, typography, tables, `<details>`/`<summary>`, and inline `<svg>` rendering while preserving strict script-free sandboxing.

### Scope
- `crates/collectives-gpui/Cargo.toml`
- `crates/collectives-gpui/src/editor/html_preview.rs`

### Related
- `TASK-135`, `TASK-139`, `TASK-147`, `TASK-153`, `docs/samples/orbital-mission-dashboard.html`

### Requirements
- [x] Standalone `.html`/`.htm` in Read (`View`) mode parses HTML5 (`html5ever`) and embedded CSS (`<style>` blocks + inline `style="..."`), resolving CSS custom properties (`var(--...)`), selectors (tag, class, id, attribute, descendant/child/sibling combinators, `:root`, `:first-child`, `:last-child`), specificity, and inheritance
- [x] Renders styled GPUI layout & visuals: block/flex/inline-flex/inline-block/grid (`repeat(auto-fit, minmax(...))` & explicit columns), padding/margin/`margin: 0 auto`, colors & `linear-gradient(...)`, borders/radius/box-shadow, typography, styled tables, `<details>`/`<summary>`, and inline `<svg>` via GPUI `ImageFormat::Svg`
- [x] Strict sandbox security preserved: `<script>`, `<iframe>`, `<object>`, `<embed>`, inline `on*=` handlers, and `javascript:` URLs are stripped/never executed; HTML inside `.md` files is never rendered
- [x] Unit test `parses_embedded_css_variables_gradients_and_specificity` and all existing showcase tests pass on Windows

### Steps
- [x] Step 1 — Add `html5ever = "0.27"` and `markup5ever_rcdom = "0.3.0"` (already in `Cargo.lock`) to `crates/collectives-gpui/Cargo.toml` and build CSS parser, selector matcher, cascade, and GPUI styled renderer in `html_preview.rs` → verify: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test -p collectives-gpui` (136/136) pass

### Handoff
- Branch: `GPUI`
- Base commit: `0e1c8ea`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (136/136 passed, including `parses_embedded_css_variables_gradients_and_specificity`).

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Implemented HTML5 + embedded CSS parser/cascade engine and GPUI styled renderer (`var()`, specificity, `linear-gradient`, `box-shadow`, flex/grid, tables, `<details>`, inline `<svg>`) preserving sandbox security; verified fmt/clippy/136 tests; committed `0e1c8ea`, marked Done.
