## TASK-148 — Implement GPUI WindowFrame, topbar tabs, hover-reveal sidebar, FileTree, and Seti icons

**State:** Done
**Current Step:** Complete

### Description
Implement the GPUI shell, custom 40px `WindowFrame`, fixed-width horizontally scrollable open-file tabs (`tab_width` 100–280px), island `AppShell` with `14px` hover-reveal left sidebar (`65ms`/`200ms`) and right Outline/Backlinks island, `StartupSplash`/`EmptyWorkspace`/`WorkspaceHome`/`ActivityStatus`, resizable Left Sidebar with sticky `FILES` bar (including exclusive missing `.md` creation), recursive `uniform_list` `FileTree` (`File`/`Group`/`FolderRef` single-selection highlight, inline rename, context menus), upward footer `CollectionPicker`, and 12px Seti + Lucide icon resolvers per `docs/gpui-spec/03-shell-sidebar-navigation.md`.

### Scope
- `crates/collectives-gpui/src/shell/`
- `crates/collectives-gpui/src/sidebar/`

### Related
- `docs/gpui-spec/03-shell-sidebar-navigation.md`, `decisions.md → DEC-026`, `TASK-145`

### Requirements
- [x] Complete shell, topbar tabs, hover-reveal sidebar, FileTree, CollectionPicker, overview, Outline/Backlinks, menus, and 12px Seti icons implemented and tested

### Steps
- [x] Step 1 — Implement `crates/collectives-gpui/src/shell/` and `src/sidebar/` views and unit tests → verify: `cargo test -p collectives-gpui` (19/19 shell & sidebar tests pass) and `cargo clippy --workspace --all-targets -- -D warnings` pass

### Handoff
- Branch: `GPUI`
- Base commit: `ea1ef1e`
- Uncommitted files: none
- Next action: Completed. Wire into root application in TASK-150.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0`, MSVC):
- `cargo test -p collectives-gpui` (`shell::` and `sidebar::`): 19 passed, 0 failed (all 94+ file extensions & dotfiles in `vscode-seti.json`, all 33 `UiIcon` SVG assets in `CollectivesAssets`, 10,000-entry tree flattening, single-selection FolderRef invariant, hover-reveal state machine, and tab strip neighbor selection).
- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`: 0 warnings, 0 errors.

### Log
- 2026-12-20 — Defined after TASK-145 (`893b2c8`) and set Paused at user request.
- 2026-12-21 — Resumed as On-Going for parallel Wave 2 using `Gemini Helium (High)`.
- 2026-12-21 — Verified 19/19 tests + 0 clippy warnings and committed. Marked Done.
