# Session Handoff

- **Date:** 2026-12-22
- **Branch:** `GPUI`
- **Last code commit:** `85af3ff` (this file is committed directly on top of `85af3ff`; run `git log -n 1 --oneline` for current `HEAD`)
- **Compiler verified:** Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC
- **Latest workspace test result:** `290/290` passed (`129` `collectives-gpui` + `161` `tauri-app`), `cargo fmt --all -- --check` PASS, `cargo clippy --workspace --all-targets -- -D warnings` PASS, `cargo build -p collectives-gpui` PASS.

## Completed This Session
- `TASK-152` (`3f66fda`, archived) — Fixed Windows MSVC 1 MiB main-thread stack overflow (`build.rs` `/STACK:8388608`, `DEC-027`), startup fallback collection selection when `lastActiveCollectionId` is `None`, guaranteed shell release on error, `Window::defer` on child-to-root callbacks, `CollectionPicker` click-swallowing, and CRLF code fences.
- `TASK-153` (`8445fdf`, archived) — Polished Write/Read/Source interaction, task-checkbox WikiLink offset mapping, hyphenated block IDs, CRLF table ghost-column fix & inline Markdown cells, multi-series Bar/Line charts & legends, standalone HTML light style/tag stripping, hover-reveal z-order, focus-isolated tree keyboard nav, and live inline group input.
- `TASK-154` (`ae0f375`, archived) — Audited and hardened all 8 modal dialogs, `ModalLayerView`, `SettingsView`/`TemplateManagerView`, and `QuickNotesCompanionView` against `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md`.
- `TASK-156` (`924d257`, **Paused**) — Third-party dev `opt-level = 2`, granular `ListItem` segmentation + borderless auto-grow prose editor, `gpui_component` table + `highlight_theme` gutter parity across all 21 themes, rich inline Markdown in table cells, shared `MarkdownExtensions` + block cache + widget guards, explicit hover-reveal hitbox, and 200ms cubic ease-out sidebar animations. Left `Paused` because [USER_REVIEW.md](USER_REVIEW.md) still reports low FPS and Write-mode active-line indentation/scroll issues (`TASK-159`).
- `TASK-157` (`85af3ff`, **Paused**) — Full Lucide `AllAssets`, seamless borderless Quick Notes with visible header/footer buttons, `ModalPlacement::RightDrawer` (`deferred` priority 50 + `occlude()`), redesigned `SettingsView`, `TASK-154` `app.rs` wiring fixes, `app.rs` `ContentChanged` repaint guard, and fix for the `hover style already set` panic (removed duplicate `.hover()` on `Button::new("qn-close")`, `Button::new("qn-delete")`, `Button::new("settings-reset-all")`). Left `Paused` pending visual user confirmation that Settings drawer and Quick Notes open without crash.

## Current Task States
| ID | Summary | State | Tier |
|---|---|---|---|
| TASK-155 | Windows `.exe` icon, `--release` build & smoke, cleanup, `CHANGELOG.md` & `codebase.md` | Not Started | Helium High |
| TASK-156 | FPS lag, Live Preview, themed tables, gutter parity, hover-reveal & sidebar animations | Paused | Neon High |
| TASK-157 | Lucide icons, Quick Notes canvas, right Settings drawer, hover crash fix (`app.rs` wiring) | Paused | Helium High |
| TASK-158 | Sidebar (`Group 3.png`), remove duplicate search/star & peeking open button, dynamic right sidebar, icons | Not Started | Neon High (layout) / Helium High (icons) |
| TASK-159 | Write-mode active line indentation/non-scroll (Obsidian parity), smooth Outline scroll, low-FPS profiling | Not Started | Neon High |
| TASK-160 | Clarify `"let theme type manual"` for centered column / tab width in Settings | Not Started | Helium High |
| TASK-014 | Required CI and 3 green pushes (archived) | Paused | — |
| TASK-022 | Clean orphaned app temp files >24h (archived) | Paused | — |
| TASK-086 | Linux/macOS verification (paused per `AGENTS.md`) | Paused | — |

Source of truth for `TASK-158`..`TASK-160`: [USER_REVIEW.md](USER_REVIEW.md) and its referenced screenshots (`Group 3.png`, `Pasted image 20261221*.png`).

## Recommended Next Order
1. **User check on `TASK-157`**: Open Settings drawer and Quick Notes live to confirm the `hover style already set` crash is gone and icons/layout look right; then mark `TASK-157` `Done` and archive it.
2. **Ask user to clarify `TASK-160`**: `"When user changing the centered collumn width, or the tab width, let theme type manual"` (likely manual numeric input alongside the sliders, but confirm before coding).
3. **Run `TASK-159` and `TASK-158` in parallel** with disjoint file ownership:
   - `TASK-159` (`Gemini Neon (High)`) owns `crates/collectives-gpui/src/editor/`.
   - `TASK-158` (`Gemini Neon (High)` for layout/dynamic right sidebar, `Gemini Helium (High)` for straightforward icon swaps) owns `crates/collectives-gpui/src/shell/`, `crates/collectives-gpui/src/sidebar/`, and Quick Notes icon refs.
   - Coordinate shared edits to `crates/collectives-gpui/src/app.rs`, editor mode-switcher icons, and table toolbar icons so the two tasks do not collide.
4. **Run `TASK-160`** (`Gemini Helium (High)`) once clarified.
5. **Run `TASK-155` last** (`Gemini Helium (High)`): embed `src-tauri/icons/icon.ico` on Windows (`build.rs`), verify `cargo build --release -p collectives-gpui` and live smoke launch, clean unused code/files (e.g. `TreeCallbacks::on_inline_input_change`, duplicate `quick_note_display_title`, placeholder `let _ = app_weak_*` bindings in `app.rs`), and update `CHANGELOG.md` and `codebase.md`.

## Canonical Checks (Windows)
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p collectives-gpui
```

## Pitfalls & Conventions
- **Temp `%APPDATA%` testing**: NEVER mutate real `%APPDATA%\com.collection.note`. Copy it to `$env:TEMP\...` and delete **both** `.collections\.collectives-transactions` and `.collections\.collectives-metadata` inside the temp copy first (they embed absolute paths and `import_transaction::recover` will fail closed). Delete the temp copy afterward.
- **Never chain `.hover(...)` on `gpui_component::button::Button`**: `Button` already installs a hover style; chaining `.hover(...)` panics at runtime with `gpui-pre-0.3.12/src/elements/div.rs:867: hover style already set`. (`TableRow::hover` stores an optional style field and is safe.)
- **Use `Window::defer` for child-to-root callbacks (`DEC-027`)**: Calling `entity.update(...)` synchronously inside a child view's `cx.listener(...)` triggers GPUI entity double-lease panics.
- **Windows 8 MiB stack (`DEC-027`)**: `crates/collectives-gpui/build.rs` sets `/STACK:8388608` on Windows MSVC only (no-op on Linux/macOS) because unoptimized debug frames of GPUI layout + `TextView` + `syntect`/`fancy_regex` reach ~995 KiB.
- **Close running `collectives-gpui.exe` before building**: Otherwise Windows returns `os error 5: Access is denied` when replacing `target\debug\collectives-gpui.exe`.
- **Docs still pending for `TASK-155`**: `CHANGELOG.md` and `codebase.md` have NOT yet been updated for `TASK-152`..`TASK-157`.
- **Do NOT commit or delete these user files**: `.vscode/extensions.json` (stray `y` edit), `.obsidian/`, `USER_REVIEW.md`, `Group 3.png`, `Pasted image *.png`.
- **Harmless warning**: `warning: profile package spec libz-ng-sys in profile dev did not match any packages` is pre-existing (kept for `DEC-009` CRT compatibility when `libz-ng-sys` is resolved).
