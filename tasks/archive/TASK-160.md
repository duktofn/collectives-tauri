## TASK-160 — Add manual numeric input for centered column width and tab width in Settings

**State:** Done
**Current Step:** Completed

### Description
`USER_REVIEW.md` requests: `"When user changing the centered collumn width, or the tab width, let theme type manual"` ("let them type manually"). Add editable numeric inputs synchronized with the `Column width` (`480–1200 px`) and `Tab width` (`100–280 px`) sliders in `SettingsView` so users can either drag the slider or type a pixel value directly.

### Scope
- `crates/collectives-gpui/src/theme/settings_view.rs`

### Related
- `USER_REVIEW.md`, `TASK-157`

### Requirements
- [x] Users can type a numeric pixel value manually for centered column width (`480–1200 px`) and tab width (`100–280 px`), staying synchronized with the sliders and validation/Apply flow

### Steps
- [x] Step 1 — Wire two-way synchronized numeric `InputState` controls alongside `note_width_slider` and `tab_width_slider` and add unit tests → verify: `cargo fmt`, `cargo clippy -D warnings`, `cargo test -p collectives-gpui` pass

### Handoff
- Branch: `GPUI`
- Base commit: `d9e654c`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (133/133 passed including `parse_size_input_accepts_comma_and_dot` covering `parse_px_input`).
- Commit: `d9e654c`.

### Log
- 2026-12-22 — Created from `USER_REVIEW.md`.
- 2026-12-25 — Clarified typo (`"let theme type manual"` → `"let them type manually"`) as manual numeric input alongside sliders.
- 2026-12-25 — Started (`On-Going`) after `TASK-159` (`7b5ebd8`).
- 2026-12-25 — Added two-way synchronized `note_width_input` and `tab_width_input` with `px` suffix, live in-range sync, blur/Enter clamping, and `Reset defaults` sync; verified 133/133 GPUI tests + fmt/clippy green, committed `d9e654c`, and archived.
