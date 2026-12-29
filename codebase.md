# Codebase Context
Last Updated: 2026-12-29
Last Reviewed Commit: 9baceb8

# Project Overview
Collectives is a local-first Markdown, code, and HTML knowledge-management desktop application for Windows and Linux. Collections organize local file entries, lazy external folder references (`FolderRef`), and virtual groups (`Group`). On branch `GPUI`, the entire desktop frontend is native GPU-accelerated Rust (`crates/collectives-gpui`) communicating in-process with the Tauri-decoupled Rust backend (`src-tauri` / `tauri_app_lib`) without WebView dependencies (`DEC-026`).

# Tech Stack
- App version: `0.0.2` (`Cargo.toml`, `package.json`).
- Rust workspace (`Cargo.toml`, `rust-toolchain.toml` pinned to `1.99.0`, `[profile.dev.package.libz-ng-sys] opt-level = 1` per `DEC-009`):
  - `crates/collectives-gpui`: `gpui-kit` `0.10.0` (`gpui-pre` `0.3.12`, `gpui-component` `0.10.0`, `gpui-base` `0.10.0`, `gpui-kit-assets` `0.10.0`, `syntect`; DirectX 11 + DirectWrite on Windows, Wayland + X11 on Linux), `rfd` `0.15`, `open` `5`, `pulldown-cmark` `0.12`, `serde_yaml` `0.9`, `blake3` `1.5`, `regex` `1`, `html5ever` `0.27`, `markup5ever_rcdom` `0.3`, `image` `0.25`, `rodio` `0.23`, `hayro` `0.10.0`, `pdf_oxide` `0.3.82`, and `windows` `0.62` (Windows-only Media Foundation / clipboard / Win32 APIs).
  - `src-tauri` (`tauri_app_lib`): pure-Rust default build (`rusqlite` `0.32` bundled SQLite WAL, `notify` `6`, `blake3` `1.5`, `zip` `2.1`, `file-id` `0.2`, `serde` `1`, `tokio` `1`, `uuid` `1`). Legacy Tauri v2 (`tauri`, `tauri-plugin-*`, `tauri-build`, `src/ipc/`) is gated behind optional feature `tauri-runtime` (`default = []`).
- Auxiliary scripts (`package.json`, zero npm dependencies): Node `node:*` scripts for Git pre-push verification (`scripts/git/pre-push.mjs` running `cargo fmt` + `cargo clippy`) and release packaging (`scripts/build-release.mjs`).

# Project Structure
- `Cargo.toml`: workspace root (`members = ["src-tauri", "crates/collectives-gpui"]`).
- `crates/collectives-gpui/`:
  - `assets/`: embedded `logo.svg`, `file-types/seti.woff`, `file-types/vscode-seti.json`, `file-types/vscode-seti-LICENSE.txt`.
  - `src/main.rs`, `src/lib.rs`, `src/app.rs`: entry point and end-to-end coordinator (`CollectivesApp`, `CollectivesController`).
  - `src/assets.rs`, `src/platform.rs`, `src/actions.rs`, `src/types.rs`: `CollectivesAssets`, atomic JSON `UiStateStore`, `NativeDialogs` (`rfd`), `open_external`, global/editor GPUI `actions!`, and shared UI DTOs.
  - `src/state/`: `BackendRuntime`, `AppStore`, `StartupScheduler`, `OperationLeaseRegistry`, `CollectionsState`, `DocumentSession`, `NavigationState`, `QuickNotesWorkspace`.
  - `src/editor/`: `EditorView` (`TextView::markdown`, custom HTML5/CSS `html_preview` with interactive text selection, `pdf_view` using `hayro` + `pdf_oxide` selectable text, `media`/`media_paste`/`media_playback` for Obsidian-style paste & in-app image/GIF/audio/video playback, `hscroll` Shift+Scroll gating & edge-fade overlays, `InteractiveTableWidget`, `ChartBlockView`, `Editor`/`EditorState`, `collectives_highlighter_factory`, `slash_menu`, `wikilink`, `commands`).
  - `src/shell/` & `src/sidebar/`: `CollectivesShellView`, `WindowFrame` (`TabStripState` with horizontal edge fades and active toggle buttons), `HoverRevealState` (scroll-isolated left & right sidebars, in-file Search & Replace, `SearchAttentionPulse`), `WorkspaceHome`, `icons` (Seti 12px + 33 Lucide `UiIcon`s), `SidebarView`, virtualized `FileTree` (`uniform_list`), upward `CollectionPicker`.
  - `src/theme/`, `src/dialogs/`, `src/quick_notes/`: `ThemeEngine` (21 built-in themes + WCAG contrast incl. readable selection + custom fonts/JSON), `SettingsView` (`Manual Apply` vs `Save immediately` mode, `TemplateManagerView`), `ModalLayerView` + 8 dialogs + `Announcer`, and singleton `QuickNotesCompanionView` + Windows global `Ctrl+Shift+Q` `hotkey.rs` + bulk delete & empty-note auto-cleanup.
  - `tests/e2e_workflows.rs`: end-to-end cross-subsystem integration test suite.
- `src-tauri/src/`:
  - `platform_paths.rs` (`AppPaths`: Windows `%APPDATA%\com.collection.note`, Linux `$XDG_DATA_HOME/com.collection.note` or `~/.local/share/com.collection.note`), `event_sink.rs` (`BackendEvent`, `EventSink`, `ChannelEventSink`).
  - `application/` (`AppServices::from_paths`, service commands), `collection/` (`model.rs`, `archive.rs`, `import_transaction.rs`, `migration.rs`), `repositories/` (`documents.rs`, `sqlite_metadata.rs`, `templates.rs`, `quick_notes.rs`, `settings_store.rs`), `fs_layer/` (`watcher.rs`, `file_identity.rs`, `owned_artifacts.rs`), `settings.rs`, `font_manager.rs`, `theme_io.rs`.
- `docs/gpui-frontend-spec.md`, `docs/gpui-spec/01..04.md`: behavioral and architectural specification for the GPUI frontend.

# Architecture
Dependency direction:
`main.rs → CollectivesApp (GPUI Entity) → CollectivesController → AppStore (state/*) + UI Subsystems (shell, sidebar, editor, theme, dialogs, quick_notes) → BackendRuntime (AppServices + ChannelEventSink + WatchState + FileIdentityCache + UiStateStore) → Repository Ports → SQLite WAL / Filesystem / notify`.

UI views never write directly to SQLite or disk:
- Views emit typed callbacks (`ShellCallbacks`, `SettingsCallbacks`, `TemplateCallbacks`, `QuickNotesCallbacks`) or GPUI entity events (`EditorViewEvent`, `TableWidgetEvent`, `ChartWidgetEvent`).
- `CollectivesApp` / `CollectivesController` coordinates mutations through `AppStore` and `tauri_app_lib::application::services`, updates entity state, schedules debounced saves, acquires `OperationLease`s for multi-step archive/settings/template work, and triggers `cx.notify()`.
- Asynchronous backend notifications (`WatchManager` v2 filesystem batches, metadata deltas, settings warnings) flow into `ChannelEventSink` and are drained on a 50ms GPUI timer via `AppStore::poll_backend_events()`.

# Layers / Modules
- **Root Coordinator (`src/app.rs`)**: `CollectivesController` holds headless orchestration logic (startup waves, 600ms debounced autosave, `WikiLinkAction` disambiguation, `session_key`-guarded chart YAML splicing per `DEC-020`, custom template CRUD per `DEC-022`, external conflict & recovery draft actions, ZIP export/import, Quick Notes bridging, and `try_prepare_close`). `CollectivesApp` binds `CollectivesController` to `Entity<CollectivesShellView>`, `Entity<EditorView>`, `ModalLayerView`, `NativeDialogs`, global GPUI shortcuts, and `window.on_window_should_close`.
- **Core State (`src/state/`)**:
  - `AppStore` & `StartupScheduler`: `<1000ms` progressive startup (`Wave1` 16ms, `Wave2` 70ms, `Wave3` 150ms, 1000ms watchdog) and `OperationLeaseRegistry` close barrier (`DEC-016`).
  - `CollectionsState`: active collection tree, SQLite v2 revisioned delta application with snapshot fallback, `FolderRefReadiness` (`[0, 25, 75, 175]ms`), `FileIdentityCache` move prompts, and `add_markdown_files_exclusive`.
  - `DocumentSession`: open buffer, dirty tracking, `session_key`, BLAKE3 `WritePrecondition` (`DEC-014`), serialized save queue, post-commit warning receipts (`save_notice`, `DEC-015`), and external conflict / recovery drafts (`DEC-006`, `DEC-017`).
  - `NavigationState`: per-collection `EditorTabsState`, 50-entry back/forward history, `NoteLinkCache`, `Outline` (up to 500 headings) and `Backlinks` (up to 100 matches).
  - `QuickNotesWorkspace`: independent note session, 200ms debounced WAL/CAS persistence, and 32-entry lineage-checked `RecoveryJournal` (`DEC-021`).
- **Editor Engine (`src/editor/`)**: `EditorView` built on `gpui-component` (`TextView::markdown` with `raw_html(false)` and code-block copy actions, `TextView::html` sandboxed standalone `.html`/`.htm` Read preview, `InteractiveTableWidget` fitting 1–4 columns to text width and scrolling 5+ columns, `ChartBlockView` wrapping `BarChart`/`LineChart`/`AreaChart`/`PieChart`). Real-time `EditRender` (`Write`) mode renders inactive blocks live while editing the active block in place with `DEC-001` inline delimiter reveal and `DEC-002` whitespace draft projection. Includes `syntect` + 15 custom stream grammars across 94 file extensions, delimiter pairing, Smart URL Paste, and `/` + `/template:` slash autocomplete.
- **Shell & Sidebar (`src/shell/`, `src/sidebar/`)**: frameless 40px `WindowFrame` with configurable fixed-width scrollable tabs (`100–280px`), island `CollectivesShellView` with `14px` edge hover-reveal (`65ms` open / `200ms` hide), `260px` `Outline`/`Backlinks` panel, `180–480px` resizable `SidebarView`, virtualized 10k-row `FileTree` (`uniform_list`, strict single-child `FolderRef` highlight), upward `CollectionPicker`, and 12px Seti + Lucide icons.
- **Themes, Settings, Dialogs & Quick Notes (`src/theme/`, `src/dialogs/`, `src/quick_notes/`)**: `ThemeEngine` (21 built-in themes, WCAG 4.5:1 `readable()`, `apply_theme_to_gpui`, `load_custom_fonts_into_gpui`), `SettingsView` (`Appearance`, `Behavior`, `Templates`) + revision-CAS `TemplateManagerView`, `ModalLayerView` (`pointer_started_inside` backdrop guard) + 8 dialogs (`QuickOpenDialog`, `ContentSearchDialog`, `NoteLinkCandidatesDialog`, `RecoveryDialog`, `ZipConflictDialog`, `MoveEntryDialog`, `MoveRelinkPromptDialog`, `ChartEditorDialog`) + `Announcer`, and singleton `QuickNotesCompanionView` (`open_or_focus_quick_notes_window`, `DEC-025`).
- **Backend Persistence (`src-tauri/src/`)**: `AppServices::from_paths` composes `SqliteMetadataRepository` (`metadata-v1.sqlite`), conditional BLAKE3 `DocumentRepository` (with `owned_artifacts` temporary-file cleanup and watcher exclusion), `TemplateRepository` (`custom-templates.sqlite`), `QuickNoteRepository` (`quick-notes.sqlite`), `MigrationService`, `WatchManager`, and transactional ZIP archive import/export.

# Key Classes
- `CollectivesApp` & `CollectivesController` (`crates/collectives-gpui/src/app.rs`): root GPUI window entity and headless cross-subsystem coordinator.
- `BackendRuntime` & `AppStore` (`crates/collectives-gpui/src/state/`): shared backend handles and authoritative frontend state owner.
- `CollectionsState`, `DocumentSession`, `NavigationState`, `QuickNotesWorkspace` (`crates/collectives-gpui/src/state/`): domain state machines for collections/watcher reconciliation, conditional file saves, tabs/history/links, and Quick Notes WAL/CAS sessions.
- `EditorView` (`crates/collectives-gpui/src/editor/view.rs`): live-render Markdown, table, chart, code, and standalone HTML editor entity emitting `EditorViewEvent`.
- `CollectivesShellView` (`crates/collectives-gpui/src/shell/app_shell.rs`): custom topbar, hover-reveal sidebar, virtualized file tree, workspace home, and reference panel shell.
- `ThemeEngine`, `SettingsView`, `TemplateManagerView` (`crates/collectives-gpui/src/theme/`): theme token derivation, GPUI theme/font synchronization, and settings/template UI.
- `ModalLayerView`, `ModalStack`, `Announcer` (`crates/collectives-gpui/src/dialogs/modal_layer.rs`): modal stacking, backdrop pointer guard, and deduplicated status announcements.
- `QuickNotesCompanionView` (`crates/collectives-gpui/src/quick_notes/companion.rs`): independent singleton Quick Notes window entity.
- `AppServices`, `AppPaths`, `ChannelEventSink`, `WatchManager`, `SqliteMetadataRepository` (`src-tauri/src/`): Tauri-decoupled backend service root, cross-platform paths, event channel, filesystem watcher, and SQLite metadata adapter.

# Code Flow
1. **Progressive Startup (`<1000ms`)**: `main.rs` resolves `AppPaths`, runs `BackendRuntime::initialize` (including `import_transaction::recover`), loads cached startup theme from `UiStateStore`, applies `apply_theme_to_gpui` before first paint, and mounts `CollectivesApp::new`. Initial collection, settings, and last open note hydrate immediately; GPUI timers run `Wave1` (`16ms`, custom fonts + event loop), `Wave2` (`70ms`, watcher + `FileIdentityCache`), `Wave3` (`150ms`, entry validation + recovery drafts), and a `1000ms` completion watchdog.
2. **Open & Navigate**: `FileTree` / `QuickOpenDialog` / `ContentSearchDialog` / tab click invokes `CollectivesController` → `AppStore` serialized selection (`DEC-010`) → `DocumentSession` snapshot read → `EditorView` sync + tab/history/Outline/Backlinks refresh.
3. **Live Edit & Conditional Save**: user edits in `EditorView` (`EditRender` live Markdown blocks/tables/charts or `EditSource`) → `EditorViewEvent::ContentChanged` updates `DocumentSession` and dirty tab dot → 600ms idle debounce (or `Ctrl+S`) flushes via BLAKE3 `WritePrecondition::Version` → committed receipt advances version token and surfaces any `save_notice` warning.
4. **Watcher & External Conflicts**: `WatchManager` pushes `BackendEvent`s to `ChannelEventSink` → 50ms GPUI poll runs `AppStore::poll_backend_events` → applies SQLite v2 deltas (or snapshot fallback), filters own writes, prompts `MoveRelinkPromptDialog` via `FileIdentityCache`, and flags dirty-buffer external edits with the in-editor conflict banner / `RecoveryDialog`.
5. **WikiLink Resolution**: `EditorViewEvent::WikiLinkClicked` calls `services::resolve_note_link_candidates` (`DEC-004`, `DEC-019`) across indexed files and bounded `FolderRef` scans → unique target opens directly and jumps to `#heading` or `#^blockId`; duplicate targets open `NoteLinkCandidatesDialog`.
6. **Safe Close Barrier**: `window.on_window_should_close` / `Quit` calls `CollectivesController::try_prepare_close` → checks `OperationLeaseRegistry` and flushes dirty `DocumentSession` and `QuickNotesWorkspace`; failed saves or active leases block close and display an error notice.

# Notes
- Canonical workspace checks (Windows `rustc 1.99.0` MSVC): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build -p collectives-gpui`.
- Git pre-push hook (`.githooks/pre-push` → `scripts/git/pre-push.mjs`) runs `npm run fmt:check` and `npm run lint` (`cargo fmt` + `cargo clippy`); verify hook behavior with `node scripts/git/verify-pre-push.mjs`.
- Releases build via `npm run release:build` (`scripts/build-release.mjs`), producing `release/<version>/Collective-<version>[.exe]` and `release/<version>/changelog.md` from `CHANGELOG.md`.
- `AGENTS.md`, `task.md`, `codebase.md`, `decisions.md`, and `CHANGELOG.md` are tracked even though listed in `.gitignore`; staging new files under `tasks/archive/` requires `git add -f`.
- Current validation and CI focus is Windows (`DEC-013`; `TASK-086` native Linux/macOS runner verification remains `Paused`), while all Rust crates preserve clean Windows and Linux cross-platform support (`AppPaths`, `ChannelEventSink`, `gpui-kit` Wayland/X11/DirectX, `rfd`, `open`).
