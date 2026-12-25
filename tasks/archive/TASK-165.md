## TASK-165 — Implement standalone HTML renderer with embedded CSS styling

**State:** Done
**Current Step:** Done — Commits `0e1c8ea`, `48be8d5`

### Description
Replace the plain unstyled `TextView::html` preview for standalone `.html`/`.htm` files with a cached HTML5 + embedded CSS rendering engine supporting `<style>` blocks, inline `style="..."` attributes, CSS custom properties (`var(--...)`), CSS selectors & specificity cascade, flex/grid/block layout, colors & linear gradients, borders/radius/shadows, typography, tables, interactive `<details>`/`<summary>`, and inline `<svg>` rendering while preserving strict script-free sandboxing.

### Scope
- `crates/collectives-gpui/Cargo.toml`
- `crates/collectives-gpui/src/editor/html_preview.rs`
- `crates/collectives-gpui/src/editor/mod.rs`
- `crates/collectives-gpui/src/editor/view.rs`

### Related
- `TASK-135`, `TASK-139`, `TASK-147`, `TASK-153`, `docs/samples/orbital-mission-dashboard.html`

### Requirements
- [x] Standalone `.html`/`.htm` in Read (`View`) mode parses HTML5 (`html5ever`) and embedded CSS (`<style>` blocks + inline `style="..."`), resolving CSS custom properties (`var(--...)`), selectors (tag, class, id, attribute, descendant/child/sibling combinators, `:root`, `:first-child`, `:last-child`, `:nth-child`, `:not`), specificity, and inheritance
- [x] Renders styled GPUI layout & visuals: block/flex/inline-flex/inline-block/grid (`repeat(auto-fit/auto-fill, minmax(...))` & explicit columns), padding/margin/`margin: 0 auto`, colors (`#hex`, `rgb`/`rgba`, `hsl`/`hsla`, named colors) & `linear-gradient(...)`, borders/radius/box-shadow, typography, styled tables, clickable safe links, interactive `<details>`/`<summary>`, and canonicalized inline `<svg>` via GPUI `ImageFormat::Svg`
- [x] Strict sandbox security preserved: `<script>`, `<noscript>`, `<iframe>`, `<object>`, `<embed>`, inline `on*=` handlers, and `javascript:` URLs are stripped/never executed; HTML inside `.md` files is never rendered
- [x] Parsed/styled `HtmlPreviewDocument` is cached in `EditorView` keyed by `(render_version, source_hash)` with interactive `<details>` state; comprehensive unit & `orbital-mission-dashboard.html` showcase tests pass on Windows

### Steps
- [x] Step 1 — Add `html5ever = "0.27"` and `markup5ever_rcdom = "0.3.0"` (already in `Cargo.lock`) to `crates/collectives-gpui/Cargo.toml` and build CSS parser, selector matcher, cascade, and GPUI styled renderer in `html_preview.rs` → verify: `cargo fmt`, `cargo clippy`, `cargo test` pass
- [x] Step 2 — Wire cached `HtmlPreviewDocument` and interactive `<details>` toggle state into `EditorView` and verify full `orbital-mission-dashboard.html` CSS/Grid/SVG/sandbox coverage → verify: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (298/298), and `cargo build -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `48be8d5`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test --workspace`: PASS (298/298 passed: 137 `collectives-gpui` including `parses_embedded_css_vars_gradients_selectors_inline_styles_and_blocks_scripts` and `parses_orbital_mission_dashboard_sample_with_full_embedded_css`, plus 161 `tauri-app`).
- `cargo build -p collectives-gpui`: PASS.

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Implemented initial HTML5 + embedded CSS renderer (`0e1c8ea`).
- 2026-12-25 — Upgraded to cached `HtmlPreviewDocument` in `EditorView` with interactive `<details>` toggles, full combinators/`:nth-child`/`:not`, `auto-fit` vs `auto-fill` CSS Grid track capping, `hsl()`/named colors, SVG tag/attr canonicalization, and full `orbital-mission-dashboard.html` showcase tests; verified 298/298 workspace tests + fmt/clippy + build; committed `48be8d5`, marked Done.
