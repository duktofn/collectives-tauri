## TASK-164 — Reorganize and redesign Settings UI

**State:** Done
**Current Step:** Done — Commit `ec1a237`

### Description
Reorganize and redesign the Settings UI to eliminate nested sub-tabs and hidden color controls, replacing the narrow stacked layout with a clean two-pane Settings drawer featuring a left category navigation rail (`Theme & Colors`, `Typography`, `Behavior & Layout`, `Templates`), live visual previews, structured setting cards, and clear footer status.

### Scope
- `crates/collectives-gpui/src/theme/settings_view.rs`
- `crates/collectives-gpui/src/app.rs`

### Related
- `TASK-157`, `TASK-160`, `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`

### Requirements
- [x] Two-pane layout with left navigation rail (`Theme & Colors`, `Typography`, `Behavior & Layout`, `Templates`) in a spacious right-anchored drawer (`720px`) while keeping `SettingsTab::ALL` (`Appearance`, `Behavior`, `Templates`) and excluding Shortcuts
- [x] Live mini-workspace preview in Theme & Colors and live typography sample card in Typography reflecting draft settings immediately
- [x] Direct Light/Dark/System mode toggle, quick accent swatches + hex input, segmented Layout mode (`Centered` / `Full width`), and manual `px` inputs alongside sliders
- [x] No duplicate `.hover(...)` on `Button` builders; Windows `cargo fmt`, `cargo clippy`, and `cargo test -p collectives-gpui` pass

### Steps
- [x] Step 1 — Redesign `SettingsView` and `TemplateManagerView` layout & styling in `settings_view.rs` and widen drawer to `720px` in `app.rs` → verify: `cargo fmt`, `cargo clippy`, `cargo test -p collectives-gpui` (135/135) pass

### Handoff
- Branch: `GPUI`
- Base commit: `ec1a237`
- Uncommitted files: none
- Next action: None (Done).
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui`: PASS (135/135 passed).

### Log
- 2026-12-25 — Created from user request.
- 2026-12-25 — Implemented two-pane Settings drawer (`720px`) with left navigation rail, live mini-workspace & typography previews, direct Light/Dark/Auto mode segmented toggle, 8 quick accent swatches, collapsible Custom Themes & Sharing card, segmented Reading Width toggle, and polished Templates cards; verified fmt/clippy/135 tests; committed `ec1a237`, marked Done.
