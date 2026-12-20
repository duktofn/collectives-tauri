# Collectives — Complete Frontend Specification & GPUI Rewrite Blueprint

> **Branch:** `GPUI`  
> **Target Platforms:** Windows (DirectX 11 / DirectWrite / Win32) & Linux (Wayland / X11 / wgpu)  
> **Framework Stack:** Rust (`edition = "2024"`, `rustc 1.99.0`), `gpui-kit = "0.10.0"` (`gpui-pre = "0.3.12"`, `gpui-component = "0.10.0"`, `gpui-base = "0.10.0"` — pinned to 0.10.0 for clean stable `rustc 1.99.0` compilation without Rust 1.100+ nightly items), decoupled `tauri_app_lib` (`AppServices`, SQLite WAL repositories, BLAKE3 conditional document persistence, `notify` watcher v2), `rfd`, `open`, `pulldown-cmark`, `serde_yaml`.

---

## 1. Master Domain Specification Index

This master document indexes the exhaustive 4-part specification (~2,877 lines) audited directly from every file in `src/`, `contracts/`, and `src-tauri/`:

1. **[01 — Core State, Workflows, IPC & Backend Decoupling](./gpui-spec/01-state-workflows-ipc.md)** (`870 lines`)
   - Progressive `<1000ms` startup scheduler & safe-close `OperationLeaseRegistry` barrier.
   - `collectionsStore`, `editorStore`, `uiStore` schemas & invariants.
   - `DocumentSession` state machine (`WritePrecondition` Version/CreateNew/Overwrite, BLAKE3 tokens, serialized autosave queue, `saveNotice` warnings, external conflict vs own-write filtering, recovery drafts).
   - SQLite Metadata v2 revisioned mutations, bounded cursor feed, snapshot reconciliation, `FolderRef` readiness retry (`[0, 25, 75, 175]` ms), `FileIdentityCache` move prompts, and ZIP archive import/export transactions.
   - Serialized `NavigationWorkflow` selection queue, 50-entry two-phase back/forward history, and per-collection `editorTabs`.
   - Quick Notes WAL/CAS session, 200ms debounce, idempotent `writeId`, and non-evicting 32-entry `RecoveryJournal`.
   - Complete mapping of all **57 IPC commands**, **6 backend events**, and **9 WebView `localStorage` keys** to native in-process Rust `AppServices`, `BackendEventSink` channels, and `<app_data_dir>/ui-state/` JSON files for **Windows & Linux**.

2. **[02 — Editor & Markdown Engine](./gpui-spec/02-editor-engine.md)** (`748 lines`)
   - File capabilities (**94 canonical extensions** = 2 Markdown + 92 `text-source`, plus UTF-8 fallback) & mode matrix:
     - Markdown: `edit-render` (Write), `view` (Read), `edit-source` (Source).
     - Text/Code source: `edit-source` & `view` (Read).
     - Standalone `.html`/`.htm`: opens in `view` (Read rendered HTML preview) + `edit-source` (Source), skipping `edit-render`; HTML inside Markdown is **never** rendered.
   - Write-mode live Markdown rendering & cursor-intersection syntax reveal (`DEC-001`, `DEC-002`): inline `**bold**`, `*italic*`, `~~strikethrough~~`, `` `code` ``, `[label](url)`, empty `****`/`____` HR suppression, same-length trailing-whitespace draft projection & exit/Enter normalization, active `#` headings (`>= SemiBold`), depth `1..4` blockquotes (`>` hidden when inactive), depth `1..6` bullet/ordered/task lists.
   - Complete keyboard shortcut & input-rule matrix (`Mod-B/I/E/Shift-S/K/0..6/Enter/Shift-L/S`, `Enter` fence auto-close & draft finish & task continuation, `Shift-Enter`, `Tab`/`Shift-Tab`, `Alt-Up/Down`, `Shift-Alt-Up/Down`, asymmetric Markdown 9-pair `delimiter-pairs` vs symmetric 5-pair code `closeBrackets`, Smart URL Paste `[text](url)`).
   - Syntax highlighting across all 94 extensions + 17 custom language grammars (`Zig`, `HLSL`/ShaderLab/CG, `GLSL`, `WGSL`, `GDScript`, `Elixir`, `GraphQL`, `Terraform`/HCL, `Nix`, `Prisma`, `Solidity`, `Makefile`, `Batch`, `Dotenv`, `Svelte`, `Astro`, `JSONC`) + `CodeLanguageWidget` click-to-copy button (1500ms feedback).
   - Interactive GFM Tables (`DEC-018`: `1–4` col fit text width, `5+` col horizontal scroll, cell editing/Tab in Write, Read-mode mutation guard, hover `+`/`−` row/col controls with 160ms grace delay).
   - Fenced `chart` blocks (`bar`, `line`, `area`, `pie`, `doughnut`, YAML/JSON spec, interactive percentage legend, session-verified Edit/Delete).
   - Slash commands (10 builtin commands + case-insensitive `/name` & `/template[: ]name` custom template insertion with fence guard, revision revalidation, and single-step undo).
   - WikiLinks (`[[note]]`, `[[note#heading]]`, `[[note#^blockId]]`, `DEC-004`/`DEC-019` ranking, 260ms hover / `F1` preview popover, `NoteLinkCandidates` picker) & `^blockId` references.

3. **[03 — Shell, Sidebar & Navigation](./gpui-spec/03-shell-sidebar-navigation.md)** (`664 lines`)
   - Custom frameless `WindowFrame` & unified `40px` topbar: left `[Left Sidebar toggle, conditional Refresh render]`, center horizontally scrollable equal-fixed-width open-file tab strip (`tab_width` `100–280px`, default `160px`, 12px Seti icon, dirty dot, middle-click / `×` / `Ctrl+W` close), right `[conditional Format, Quick Notes, conditional Outline/Backlinks, Settings]` + window controls.
   - `AppShell` island layout (`12px`/`8px` gap), `14px` collapsed left-sidebar hover-reveal trigger (`65ms` open / `200ms` hide, auto-retracting cleanly over editor and HTML preview), right `260px` Outline (`H1–H6` <= 500) & Backlinks (`<= 100`) island.
   - Workspace surfaces: `StartupSplash`, `EmptyWorkspace` (Collectives logo card), `WorkspaceHome` / `SelectedEntryOverview` (aligned 12px icon + title + path ellipsis), `FolderRefReadinessNotice`, floating `ActivityStatus`.
   - Resizable Left Sidebar (`180–480px`): compact top action bar (`New note`, `Quick Open`, `Search in notes`, unpinned `Pin`), sticky `FILES` action bar (`Add Markdown files` with exclusive missing-`.md` file creation, `Add folder` `FolderRef`, `Create group`), recursive `FileTree` (`File`, `Group`, lazy `FolderRef` with strict single-child `is_open_selected` highlight, broken badges/relink, inline rename, keyboard nav, per-kind `ContextMenu`), and footer accent-tinted `CollectionPicker` pill with upward popover.
   - Bundled `seti.woff` + `vscode-seti.json` 12px file-type icon resolver + 30+ UI icons + `logo.svg`.

4. **[04 — Dialogs, Settings, Theme Engine & Quick Notes Companion](./gpui-spec/04-dialogs-settings-theme-quicknotes.md)** (`595 lines`)
   - Complete Theme Engine: Default Dark & Light token palettes, 18 inspired built-in theme seeds (21 total theme choices including Follow System) with WCAG 4.5:1 `readable()` derivation, 15 syntax tokens + 7 chrome tokens, custom theme JSON import/export, typography/layout scales (`lineHeight` min `0.1`/step `0.1`/default `1.6`, `fontScale` min `0.1`/step `0.05`/default `1.0`, `noteWidth` `480–1200` default `760`, `tabWidth` `100–280` default `160`), and `font_manager` custom font staging.
   - Settings Modal (`Appearance`, `Behavior`, `Templates`; no Shortcuts tab): draft-vs-baseline dirty check, `SettingsSelect`, `SettingsNumberInput` minus/plus controls, `ThemeManager`, `SettingsRecoveryDialog`, and immediate-save revision-CAS `TemplateManager` + `SaveSelectionTemplateDialog`.
   - Shared `ModalLayer` (`pointerStartedInside` backdrop guard, focus trap/restore, Escape, pending lock) & all dialogs: `QuickOpenDialog` (`Ctrl+P`), `ContentSearchDialog` (`Ctrl+Shift+F`), `NoteLinkCandidates`, `RecoveryDialog` (+ in-editor conflict banner), `ZipConflictDialog`, `ChartEditorDialog` (Visual + YAML tabs), `MoveTargetRadioGroup`, moved-file relink dialog.
   - Singleton native `QuickNotesCompanion` window (`DEC-025`: `1/4` work-area width × `1/2` height, clamped persisted outer position, bottom-right `Always on top` pin with rollback, top-left `New`, frameless drag bar, inline click-to-edit title, toggleable full-width library keeping editor state intact, 200ms autosave + `Ctrl+S` retry, bottom-left `Delete` confirmation + 7-state `QuickNoteSaveStatus`, safe-close flush barrier).
   - Live accessibility announcer & toast/banner status surfaces.

---

## 2. Target Rust + GPUI Workspace Architecture

### 2.1 Cargo Workspace Layout
```text
Collectives/
├── Cargo.toml                         # Workspace root: members = ["src-tauri", "crates/collectives-gpui"]
├── rust-toolchain.toml                # Rust 1.99.0 (supports edition 2024 required by gpui 0.3.0 / gpui-kit 1.0)
├── src-tauri/                         # Backend library (`tauri_app_lib`) + optional `tauri-runtime` feature
│   └── src/
│       ├── platform_paths.rs          # Cross-platform AppPaths (Windows %APPDATA%, Linux XDG_DATA_HOME / ~/.local/share)
│       ├── event_sink.rs              # Pure-Rust BackendEvent & EventSink trait (channel + optional Tauri adapter)
│       └── ...                        # Existing AppServices, SQLite metadata/templates/quick_notes, documents, watcher
└── crates/
    └── collectives-gpui/              # Native GPU-accelerated GPUI desktop frontend (Windows + Linux)
        ├── Cargo.toml
        └── src/
            ├── main.rs                # Entry point: gpui_kit::application() with bundled assets & fonts
            ├── lib.rs                 # Library root for integration & headless GPUI tests
            ├── assets.rs              # Bundled Lucide icons + Collectives logo.svg + seti.woff + vscode-seti.json
            ├── platform.rs            # Native file/folder dialogs (`rfd`), URL/file opener (`open`), UI state JSON store
            ├── state/                 # Owned by Core State Architect (Neon High)
            │   ├── mod.rs
            │   ├── app_state.rs       # Root AppStore coordinator, startup waves (<1000ms), OperationLeaseRegistry
            │   ├── collections.rs     # Collections, SQLite v2 feed reconciliation, FolderRef readiness, archive flows
            │   ├── document_session.rs# DocumentSession, BLAKE3 preconditions, save queue, conflicts, recovery drafts
            │   ├── navigation.rs      # Selection queue, 50-entry history, per-collection tabs, WikiLink resolution
            │   └── quick_notes.rs     # QuickNotesWorkspace, 200ms CAS session, 32-entry RecoveryJournal
            ├── editor/                # Owned by Editor Engine Architect (Neon High)
            │   ├── mod.rs
            │   ├── view.rs            # Main EditorView (Write / Read / Source + HTML Read preview + Refresh + Switcher)
            │   ├── markdown.rs        # Live Write-mode AST/span reveal, whitespace draft projection, headings/lists/quotes
            │   ├── commands.rs        # Formatting shortcuts, delimiter pairing, smart URL paste, list/fence Enter, Tab
            │   ├── highlight.rs       # 94 extensions + 17 custom lexers + syntect token highlighter + copy code button
            │   ├── table.rs           # Interactive GFM table model & GPUI widget (1-4 col fit, 5+ scroll, hover +/-)
            │   ├── chart.rs           # Fenced `chart` parser & GPUI canvas/plot renderer (bar/line/area/pie/doughnut)
            │   ├── html_preview.rs    # Sandboxed native GPUI HTML document renderer (never active inside Markdown)
            │   ├── slash_menu.rs      # Builtin slash commands + case-insensitive custom template autocomplete
            │   └── wikilink.rs        # [[note#heading|^block]] parser, decorations, 260ms hover preview, block refs
            ├── shell/                 # Owned by Shell & Sidebar Specialist (Helium High)
            │   ├── mod.rs
            │   ├── window_frame.rs    # Custom 40px topbar, scrollable fixed-width tabs, toolbar buttons, window controls
            │   ├── app_shell.rs       # Island layout, 14px hover-reveal left sidebar (65ms/200ms), right Outline/Backlinks
            │   ├── workspace_home.rs  # StartupSplash, EmptyWorkspace, CollectionOverview, ActivityStatus
            │   └── icons.rs           # Seti 12px icon glyph/color resolver + UI icon helper
            ├── sidebar/               # Owned by Shell & Sidebar Specialist (Helium High)
            │   ├── mod.rs
            │   ├── sidebar_view.rs    # Resizable sidebar, compact top bar, sticky FILES bar, exclusive .md creator
            │   ├── file_tree.rs       # Recursive File / Group / FolderRef tree, single-selection fix, inline rename, menus
            │   └── collection_picker.rs # Footer accent-tinted pill & upward collection switcher/actions popover
            ├── theme/                 # Owned by Dialogs, Theme & QuickNotes Specialist (Helium High)
            │   ├── mod.rs
            │   ├── engine.rs          # 21 built-in themes, WCAG contrast generator, custom JSON import/export, gpui_kit sync
            │   └── settings_view.rs   # Settings modal (Appearance, Behavior, Templates) + TemplateManager CRUD
            ├── dialogs/               # Owned by Dialogs, Theme & QuickNotes Specialist (Helium High)
            │   ├── mod.rs
            │   ├── modal_layer.rs     # Focus trap, Escape, pointerStartedInside backdrop guard, Announcer & toasts
            │   ├── search_dialogs.rs  # QuickOpenDialog (Ctrl+P) & ContentSearchDialog (Ctrl+Shift+F)
            │   ├── conflict_dialogs.rs# RecoveryDialog, ZipConflictDialog, NoteLinkCandidates, Move/Relink dialogs
            │   └── chart_dialog.rs    # ChartEditorDialog (Visual + YAML tabs, live preview)
            └── quick_notes/           # Owned by Dialogs, Theme & QuickNotes Specialist (Helium High)
                ├── mod.rs
                └── companion.rs       # Singleton native GPUI companion window (1/4×1/2 work area, pin, inline title, library)
```

---

## 3. Cross-Platform Windows & Linux Engineering Guarantees

1. **Zero WebView Dependency in GPUI Builds**:
   - `tauri`, `tauri-build`, and `tauri-plugin-*` are placed behind an optional Cargo feature (`tauri-runtime`) in `src-tauri/Cargo.toml`.
   - Building and running `collectives-gpui` on **Linux** (Ubuntu/Fedora/Arch under Wayland or X11) or **Windows** compiles 100% pure Rust + GPUI without needing `webkit2gtk` or `WebView2`.
2. **Standard OS Data Directories (`AppPaths`)**:
   - Windows: `%APPDATA%\com.collection.note` (fallback `%USERPROFILE%\AppData\Roaming\com.collection.note`).
   - Linux: `$XDG_DATA_HOME/com.collection.note` (fallback `$HOME/.local/share/com.collection.note`).
   - Preserves 100% database & settings compatibility with existing `collections/`, `metadata-v1.sqlite`, `custom-templates.sqlite`, `quick-notes.sqlite`, `settings.json`, and `fonts/`.
3. **Filesystem & Windowing Parity**:
   - Preserves `#[cfg(windows)]` (`ReplaceFileW` / atomic rename + `file-id`) and `#[cfg(unix)]` (POSIX atomic `rename` + `ino`/`dev` identity) in `repositories/documents.rs` and `fs_layer/`.
   - Uses `Path`/`PathBuf` normalization without assuming Windows drive letters or case-insensitivity on Linux ext4/btrfs.
   - Enables both `x11` and `wayland` platform support in `gpui-kit` on Linux and DirectX 11 + DirectWrite on Windows.
   - Uses `rfd` for native file/folder pickers (Win32 `IFileDialog` on Windows; XDG Desktop Portal / GTK on Linux) and `open` for external URLs/paths (`ShellExecuteW` on Windows; `xdg-open` on Linux).
