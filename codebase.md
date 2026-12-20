# Codebase Context
Last Updated: 2026-12-20
Last Reviewed Commit: 893b2c8

The editor and settings sections describe the current SolidJS/CodeMirror frontend alongside the in-progress Rust GPUI rewrite on branch `GPUI` (`docs/gpui-frontend-spec.md`, `crates/collectives-gpui`). Source code takes precedence.

# Project Overview
Collectives is a local-first Markdown/text knowledge-management desktop app. Collections contain file entries, lazy external folder references, and virtual groups. On branch `GPUI`, the Rust backend (`tauri_app_lib` in `src-tauri/`) is decoupled from Tauri/WebView dependencies via cross-platform `AppPaths` (Windows `%APPDATA%\com.collection.note`, Linux `$XDG_DATA_HOME/com.collection.note` or `~/.local/share/com.collection.note`) and a pure-Rust `EventSink` (`ChannelEventSink`), and `crates/collectives-gpui/` implements the native GPU-accelerated GPUI desktop frontend for Windows and Linux (`DEC-026`). The legacy SolidJS frontend remains in `src/` as behavioral reference alongside `docs/gpui-frontend-spec.md`.

# Tech Stack
- App version: 0.4.0 (`Cargo.toml`, `package.json`).
- Rust workspace (`Cargo.toml`, `rust-toolchain.toml` pinned to `1.99.0`):
  - `crates/collectives-gpui`: `gpui-kit` 0.10.0 (`gpui-pre` 0.3.12, `gpui-component` 0.10.0, `gpui-base` 0.10.0, `syntect`, Wayland + X11 on Linux, DirectX 11 + DirectWrite on Windows), `rfd` 0.15, `open` 5, `pulldown-cmark` 0.12, `serde_yaml` 0.9.
  - `src-tauri` (`tauri_app_lib`): pure-Rust default build (`rusqlite` bundled SQLite WAL, `notify`, `blake3`, `zip`, `file-id`, `serde`, `tokio`, `uuid`); Tauri v2 (`tauri`, `tauri-plugin-*`, `tauri-build`) is gated behind optional feature `tauri-runtime`.
- Legacy reference WebView stack (`src/`): SolidJS ^1.9.3, TypeScript ~5.6.2, CodeMirror 6, Chart.js ^4.5.1, highlight.js ^11.11.1, Vitest ^4.1.9, Playwright 1.62.1.

# Project Structure
- `src/App.tsx`: application composition, modal/rendering state and workflow wiring. `workflows/AppLifecycleWorkflow.ts` and `workflows/startupScheduler.ts` own Obsidian-style progressive startup (capped at 1000 ms), global/close subscriptions and the lease/save close barrier; `lib/startupThemeCache.ts` caches theme variables in localStorage for instant first-paint hydration in `src/index.tsx` and `index.html`; `workflows/NavigationWorkflow.ts` owns the selection queue and search/history navigation.
- `src/components/`: shell (`WindowFrame` hosts `[Left Sidebar, Refresh]`, editor-aligned scrollable equal-fixed-width open-file tabs (`--tab-width`, configurable 100–280 px in Settings → Behavior) via `EditorToolbar.tsx` + `features/editor/editorTabs.ts`, and `[Format?, Quick Notes, Outline, Settings]` before window controls; `AppShell` coordinates hover-reveal sidebar retraction across both editor and HTML iframe previews), streamlined sidebar (single-row New note/Quick Open/Search top bar, sticky Files add/group bar, and upward-opening `CollectionPicker` in the footer) and file tree, common dialogs/menus, unobstructed editor canvas (`EditorSurface.tsx` + `lib/editorRefresh.ts`), and theme settings UI.
- `src/stores/`: Solid store singletons (`collections`, `editor`, `ui`).
- `src/features/`: application APIs and infrastructure IPC adapters for archive, collections, editor, filesystem, links, and settings.
- `src/workflows/`: composition boundaries and operation leases for archive/settings/navigation flows.
- `src/platform/`: Tauri dialog, window-lifecycle, and asset gateways.
- `src/shared/ipc/`: typed IPC client, errors, generated command/event types.
- `src/lib/cm-extensions/`: CodeMirror Markdown rendering, source presentation, input rules, tables/charts, links, selection, layout, and history integration.
- `src/lib/wikilink/`: parsing, resolution, and document/fragment navigation.
- `src/lib/themeEngine.ts`, `src/styles/`: theme variables, custom fonts, tokens, and application styles.
- `src/visual-fixtures/`, `e2e/`: editor/shell browser fixtures and regression specs.
- `docs/gpui-frontend-spec.md`, `docs/gpui-spec/01..04.md`: exhaustive 4-part behavioral specification of the frontend, IPC surface, and Windows/Linux GPUI rewrite blueprint (`TASK-144`).
- `Cargo.toml`, `crates/collectives-gpui/`: native GPUI desktop frontend crate (`assets.rs` embedding `logo.svg`/`seti.woff`/`vscode-seti.json`, `platform.rs` atomic `UiStateStore` + `rfd` + `open`, `actions.rs`, `types.rs`, and `state`, `editor`, `shell`, `sidebar`, `theme`, `dialogs`, `quick_notes` modules; `TASK-145`).
- `src-tauri/src/platform_paths.rs`, `src-tauri/src/event_sink.rs`: cross-platform `AppPaths` and pure-Rust `BackendEvent` / `EventSink` (`ChannelEventSink`, plus optional `TauriEventSink` under `tauri-runtime`).
- `src-tauri/src/application/`: application services and domain re-exports (`AppServices::from_paths` for native GPUI; `from_app` under `tauri-runtime`).
- `src-tauri/src/ipc/`: thin Tauri commands, DTO conversions, generated handler registration (compiled under `#[cfg(feature = "tauri-runtime")]`).
- `src-tauri/src/repositories/`: repository ports, adapters, safe document persistence.
- `src-tauri/src/metadata/`: SQLite schema, migration, revisioned repository, legacy conversion.
- `src-tauri/src/collection/`: collection model, JSON compatibility persistence, archives/import journals.
- `src-tauri/src/fs_layer/`: filesystem watching and file-identity tracking.
- `src-tauri/src/settings.rs`, `font_manager.rs`, `theme_io.rs`: persisted appearance/font settings.
- `contracts/`, `scripts/`: IPC/file-capability manifests, generators, quality checks, release builder.
- `.githooks/pre-push`, `scripts/git/`: versioned typecheck/lint guard, local installer and real Git push fixture checks (`npm run test:hooks`). `prepare` configures local hooks after dependency installation.
- `docs/rebuild/`: prior implementation/evidence reports; inspect source before treating reports as current behavior.

`shared/fileTypePresentation.ts` maps file extensions to labels and the bundled VS Code Seti theme definitions and font. `components/common/FileTypeIcon.tsx` renders VS Code Seti glyphs with upstream dark/light associations at 12 px consistently in tree files, FolderRef file children, Quick Open, the overview and editor header; it preserves existing filenames, opening policy, folder icons and broken-reference warnings.

# Architecture
Frontend dependency direction:
`App / components / workflows → stores / feature application APIs → feature infrastructure → shared/ipc/client → Tauri commands`.

Backend dependency direction:
`ipc/commands + DTOs → application/services::AppServices → repository ports → production adapters / SQLite / local files / notify`.

`src/lib/tauri.ts` is a compatibility facade; use feature indexes and platform/shared gateways for new production calls. Generated registry files come from contract manifests. UI workflow callbacks coordinate navigation rather than putting document switching in tree rows.

# Layers / Modules

## Editor
`components/editor/Editor.tsx` owns one EditorView, mode compartments, store synchronization, selection/navigation, measurement requests, render-mode refresh (force-reparse + mode compartment refresh for Markdown, iframe remount for HTML), and idle/force autosave. CSS presentation lives in `components/editor/Editor.css` and shared styles. Standalone `.html`/`.htm` files (`shared/htmlPreview.ts`) always open in `view` (Read, rendered immediately inside a strictly sandboxed `iframe[sandbox=""]` via `components/editor/HtmlPreview.tsx` synced with `viewSyncedKey` while keeping CodeMirror mounted for live edits and undo history) and support `edit-source` (Source), skipping `edit-render`; HTML inside Markdown files is never rendered.

`features/builtin/editorContributions.ts` is the internal static registry for trusted chart, note-link, block-reference, shared slash-template, and editor-command contributions. It selects extensions and completion sources by mode; `markdown-mode.ts` composes these with the base Markdown support. `Editor.tsx` installs per-view command handlers and disposes them with that view. `editor-session.ts` contributes the current session key to EditorState; chart widgets capture and verify it before edit/delete actions. Template and format commands verify the live view, session, and writable state before applying edits.

Code-file base extensions install CodeMirror `closeBrackets()`, its Backspace keymap, and `codeIndentKeymap` (`Tab`/`Shift-Tab` 2-space indent/outdent) before default editing commands. Language data controls bracket/quote pairing and tracked closer overtype; composition and read-only guards remain native CodeMirror behavior. Source presentation already supplies bracket-match highlighting. Markdown retains its separate delimiter rules.

Markdown parsing adds the local table extension and Lezer Strikethrough. Text-source files and Markdown fenced code blocks share `cm-extensions/code-languages.ts` (all `@codemirror/language-data` languages plus custom stream grammars for Zig, HLSL/ShaderLab/CG, GLSL, WGSL, GDScript, Elixir, GraphQL, Terraform/HCL, Nix, Prisma, Solidity, Makefile, Batch, Dotenv, Svelte, Astro, and JSONC) and `cm-extensions/code-presentation.ts` (full Lezer/StreamLanguage highlight tag mapping across 94 declared `contracts/file-capabilities.v1.json` extensions, with a read-only variant for Read mode).

`RenderPlugin` in `render-decorations.ts` owns inline/heading/link/list/blockquote/rule decorations and hidden atomic marker ranges. It refreshes on document, selection, viewport, syntax-tree, and configuration changes. List items receive visual indentation/depth classes (`cm-list-line`, `cm-list-depth-1..6`) and marker spacing (`cm-list-mark`) without mutating source text. Blockquote lines receive depth classes (`cm-blockquote-line`, `cm-blockquote-depth-2..4`) and hide `QuoteMark` (`>`) delimiters unless the caret intersects that line in Write mode. In Write mode, bold, italic, strikethrough, inline code, and inline Markdown links (`[label](url)`) retain their styles and expose parser delimiter/URL nodes for intersecting selections (empty-label links stay visible). The closing boundary stays exposed until the caret leaves, giving native input a DOM position after the marker. Active empty star/underscore formatting pairs are shown instead of a horizontal rule. In Read mode and inactive spans, delimiters are replaced and atomic.

`inline-formatting.ts` shares native/draft span discovery between rendering and keyboard handling. Active whitespace drafts are parsed using a temporary same-length projection; the document is unchanged during preview. Its Write-only transaction filter moves trailing whitespace outside closing markers when the caret leaves. The Write Enter binding in `formatting-keymap.ts` finishes terminal emphasis/strike markers and composes the existing Markdown/normal newline command into one undoable transaction; mid-content, code, and Source Enter retain normal behavior.

`delimiter-pairs.ts` supplies shared pure `getDelimiterEdit` rules to the editor and table cells: pairing, selection wrapping, closing-marker overtyping, and single closing input for unmatched marker runs. Literal code markers and list bullets do not create false pending spans. Its input handlers avoid paste/drop/composition. `smart-paste.ts` wraps single-line Markdown selections into `[selection](url)` when pasting an `http(s)://` URL outside code spans/blocks (shared with `EditorSurface` context-menu paste). `formatting-keymap.ts` and `formatting-utils.ts` own inline formatting (`Mod-b`/`i`/`e`/`Shift-s` with inner-selection preservation, outer-whitespace trimming, and marker-inclusive unwrap), link (`Mod-k`), heading (`Mod-0`..`Mod-6`), task-list toggle (`Mod-Enter`), task-list Enter continuation/exit, unclosed fenced-code Enter auto-close, `Shift-Enter` soft list/blockquote continuation, sequential/switching list prefixes, multi-line/fenced-code `Tab`/`Shift-Tab` indentation, line movement/duplication, and code-block toggles.

`code-block-widget.ts` renders code using source-backed line decorations and code-language/fence widgets. `table-model.ts` parses cells; `table-widget.ts` renders tables and manages cell input/history/controls. Widget equality includes read-only state, and mutation handlers recheck it so Write DOM cannot remain editable after switching to Read. Markdown Enter and user document transactions are guarded in Read mode. `chart-widget.ts` renders chart fences and invokes `ChartEditorDialog` for editing chart specs.

`table-model.ts` reuses source-verified parser subtree models through weak tree/state keys, shifts nested offsets when tables move, and refreshes on background syntax-tree changes. Table structural edits copy alignment arrays (DEC-018). The fenced-code scan skips table inline children. Write reveals an active heading's hash markers; all rendered heading levels inherit at least Semi Bold weight.

`CodeLanguageWidget` renders a native copy button styled as the language label. Its click handler resolves the live fenced block through `EditorView.posAtDOM`, copies the body using `navigator.clipboard.writeText`, and provides temporary success/failure feedback plus app announcements. It preserves code whitespace, omits fence lines, and clears feedback timers when its DOM is destroyed. Buttons work in Read and inactive Write blocks without changing document selection.

`editor-layout.ts` observes rendered blocks/fonts for measurement changes and installs `displayedTextPointerSelection` from `pointer-selection.ts`. Pointer selection resolves the displayed glyph before measurements can move the viewport. Wikilink and block-reference extensions resolve/navigation through the links feature and editor store.

`NoteLinkContext` is created for the EditorView and supplies current collection, source selection/session identity, link-index search, multi-candidate resolution, preview reads, cache access and navigation requests. `WikilinkDecorationPlugin`, autocomplete and preview use that context rather than collection/editor stores directly. `NoteLinkCandidates` in the App layer handles duplicate-name choices; unique targets pass through the existing navigation and FolderRef readiness flows, while missing and incomplete scans retain their separate outcomes. Candidate resolution checks all exact indexed files and bounded metadata-only FolderRef traversal before validating matching text snapshots (DEC-019).

## Settings UI
`components/theme/ThemePanel.tsx` owns a local settings draft, validation, Apply/reset, and pending-operation locks. Its top-level categories are Appearance, Behavior and Templates; Appearance contains Theme and Typography sections. `SettingsSelect` supplies the shared dropdown behavior. `SettingsNumberInput` wraps native number inputs for Line height and Font scale with themed minus/plus buttons, positive minimum bounds, and decimal increments; it reports changes to ThemePanel's draft and inherits the form fieldset's disabled state.

`theme/TemplateManager.tsx` owns global template CRUD and revision-bound overwrite, rename-replacement and permanent-delete confirmation dialogs. `EditorSurface.tsx` captures a nonempty source selection for its Save selection action without changing the document. The Templates panel persists immediately through `features/templates/application.ts`; Settings operations participate in its pending/close lease.

`slash-template-autocomplete.ts` supplies separate builtin and custom completion sources through the trusted registry. Custom `/name`, `/template`, `/template:name` and `/template name` matching is case-insensitive, reads the global library and revalidates candidate identity/revision on acceptance, rejecting changed documents, selections and sessions. `editor-template-context.ts` supplies `editorFileKindFacet` and a shared writable insertion guard. Code files use the same slash sources and accept literal templates; Markdown files ensure parsing reaches the insertion point within 30 ms and preserve code-fence exclusions. `editorCommands.ts::insertCustomTemplate` inserts literal source with isolated history. The shared menu includes saved names and explicit chart-kind commands; the template namespace disambiguates builtin-name collisions.

## Quick Notes workspace and persistence (plan TASK-018–019)
`repositories/quick_notes.rs::QuickNoteRepository` owns a lazy dedicated AppData `quick-notes.sqlite` connection with schema v1, WAL/FULL transactions and serialized revision-CAS CRUD. It persists each write operation ID for idempotent receipt recovery. List returns summaries; read returns content. Recovery updates never create missing/deleted IDs. `AppServices` owns the repository, and the generated Quick Notes IPC commands use blocking workers.

`features/quickNotes/application.ts::createQuickNoteSession` owns one note's accepted draft, 200 ms debounce, native read/write receipts, explicit conflict state and flush/close barrier. `recoveryJournal.ts::RecoveryJournal` writes the latest draft synchronously to a session-specific localStorage key before native debounce, with a durable-base revision and pending-write lineage. A namespace limit of 32 journals never evicts unsaved text or truncates bodies; quota/error states retain editable in-memory text and require durable flush before safe close. Recovered journals may replay only against the exact base or a proven immediately following own commit (DEC-021).

`src/index.tsx` selects `QuickNotesCompanion` for `?surface=quick-notes`; the main App only calls `platform/quickNotesWindow.ts::openQuickNotesWindow`. This singleton native window has independent `createQuickNotesWorkspace`/source EditorView ownership and its own close/flush listener. `QuickNotesPanel` fills the companion window, with a top-left New action, an unbranded blank drag area, an on-demand full-width library and native close; the footer holds Delete at the left, shared QuickNoteSaveStatus and Always on top at the right. Normal editing autosaves, with Ctrl+S retained for explicit retry. The source editor stays mounted but hidden/inert while the library is open. Pointer affordances and CodeMirror caret contrast are scoped by QuickNotes.css. The note title edits in place on click (Enter/blur commits, Escape cancels). Default native geometry is a quarter monitor work-area width and half height; versioned localStorage keys retain pin and logical outer position, with monitor bounds clamping on reopen (DEC-025). Closing/reopening creates a new blank note; focusing an existing companion preserves its current note. Main document content/history remain independent and the companion can outlive main. Revision-checked delete, conflict review and new-identity orphan recovery still use the same workspace/session. Global shortcut/tray/autostart remain plan TASK-021; port remains TASK-020.

## Stores and workflow coordination
`features/editor/documentSession.ts::createDocumentSession` owns open path/content, dirty/mode/file-kind state, generations/revisions, version tokens, the serialized save queue/barrier, conflicts and recovery lifecycle. `stores/editor.ts` exposes one session as `editorStore` and injects UI selection. Each session has independent request/queue/content-reader state; `sessionKey` identifies the current view lifetime. Editor owns the CodeMirror view and resets its history on a new session key.

`collectionsStore` owns collections, active selection, validation, watcher synchronization, CRUD/archive flows, metadata caches, and legacy/v2 event listeners. `uiStore` owns tree selection/expansion and sidebar state.

`operationLease.ts` registers pending work so close handling waits for archive/settings operations. Workflow components compose dialogs and callback boundaries. Common modal components own portal stacking, focus wrapping, Escape handling, and focus restoration. ModalLayer ignores backdrop clicks whose pointer press began inside the dialog, preserving resize/drag gestures.

## Backend persistence
`repositories/templates.rs::TemplateRepository` owns a separate application-global SQLite schema v1 (`custom-templates.sqlite`), stable IDs and revision-CAS CRUD. Immediate transactions enforce normalized-name uniqueness and atomic rename replacement; IPC returns typed conflict/stale/confirmation outcomes. Existing settings are separate.
`AppServices` is managed Tauri state and directly calls repository ports. Production adapters are composed in `AppServices::from_app`; tests can use `from_repositories`.

`SqliteMetadataRepository` implements collection/metadata repository behavior over `metadata-v1.sqlite`. Legacy collection JSON remains available for compatibility and migration. `MigrationService` stages and verifies migration output and maintains durable recovery/state markers. The revisioned mutation protocol includes expected revisions, mutation IDs, changes, bounded feed cursors, and snapshot fallback.

`repositories/documents.rs` reads UTF-8 snapshots, classifies file capabilities, checks folder-reference containment, preserves line-ending/BOM metadata, uses explicit `WritePrecondition` (Version/CreateNew/Overwrite) with BLAKE3 tokens for conditional writes, and replaces via temporary files. Missing parents return `parent_missing` without recreating folders. A staged-file RAII owner closes its handle and removes its temporary path on precommit failures. Committed saves return the new token plus cleanup/durability warnings; editorStore treats these as success and exposes a dismissible `saveNotice`. Preserve generation/revision and conflict checks in callers.

`collection/archive.rs` and `import_transaction.rs` own preflight, staged import/export publication, journals, and recovery. `WatchManager` wraps notify and emits compatibility events plus bounded v2 change batches; frontend cursor gaps/overflow require reconciliation.

# Key Classes / State Owners
- `EditorView` (CodeMirror): current document, selections, transactions, extensions, and rendered DOM.
- `RenderPlugin`: rendered Markdown marks/replacements and atomic marker ranges.
- `createDocumentSession`, `editorStore`, `collectionsStore`, `uiStore`: session and frontend state owners described above.
- `AppServices`: managed backend service composition using repository ports.
- `SqliteMetadataRepository`, `MigrationService`: metadata persistence and migration/recovery boundaries.
- `WatchManager`, `FileIdentityCache`: filesystem subscriptions/feed and identity tracking.
- `Collection` / recursive `Entry`: collection tree model (`File`, `FolderRef`, `Group`).
- `SafetyError`: structured backend error with code, message, and details.

# Code Flow
1. Native/frontend startup: `lib::run → import_transaction::recover → AppServices::from_app → generated_ipc_handler`; frontend renders a CSP-safe boot splash in `index.html`, applies cached theme variables synchronously in `src/index.tsx`, runs settings/collections/close-listener loads in parallel, opens the restored collection (`deferBackgroundWork: true`) and last note via a single read, and hydrates listeners, custom fonts, watcher/identity cache, entry validation, and recovery drafts in deferred waves bounded to 1000 ms.
2. Open file: tree/workflow callback → `editorStore.openFile` → editor feature IPC → document repository snapshot → store → EditorView document replacement.
3. Quick Open / overview / content search: selectEntry → await App selectionTransition → verify selection and collection still match → fallback openFile only if needed; avoid competing opens.
4. Edit/save: CodeMirror transaction → Editor store content/dirty update → autosave/flush → serialized conditional document write → snapshot/version-token update.
5. Inline editing: selection transaction → RenderPlugin rebuild → active marker text exposed / atomic ranges removed → ordinary keyboard or native input updates document; exiting span restores rendered delimiters.
6. Metadata/watch events: typed IPC listeners → revision/cursor validation → cache/store continuity update, or snapshot reconciliation on gaps/malformed data.
7. Close: AppLifecycleWorkflow close handler → wait for operation leases → flush/close editor → destroy after successful save; failures retain the draft. Lifecycle cleanup is registered synchronously and releases subscriptions that resolve after disposal.
8. WikiLink navigation: visible Markdown tokens use the per-view note-link context → typed multi-candidate IPC → exact indexed entries plus bounded, root-checked FolderRef traversal. The App navigates to a sole result or presents the keyboard picker for duplicates; FolderRef targets wait for the existing safe snapshot readiness before fragments are applied.

# Notes
- `npm run test -- --run src/lib/cm-extensions` runs editor unit regressions. `npx playwright test e2e/editor-inline-formatting.spec.ts` exercises actual typing, arrow navigation, list continuation, and pointer insertion.
- Full frontend commands: `npm run typecheck`, `npm run lint`, `npm run test -- --run`, `npm run build`.
- Releases use `npm run release:build`; English entries go under Unreleased in `CHANGELOG.md` unless a target version is requested.
- `AGENTS.md`, `task.md`, `codebase.md` and `decisions.md` are tracked. Existing ignore patterns still match context files/new task archives, so newly created archives may require explicit force-staging. `CHANGELOG.md` remains locally ignored.
- Frontend validation baseline (2026-10-18): `npm run typecheck` and `npm run lint` pass with zero warnings after TASK-006 corrected the two test-only diagnostics.
- Backend Windows baseline (2026-10-18, Rust 1.99.0): canonical backend fmt/clippy/test gates pass after TASK-008. Native Linux/macOS checks in TASK-086 are paused under DEC-013; Windows CI still uses pinned Rust 1.97.0. TASK-087 resolves LNK4098 with opt-level=1 only for libz-ng-sys in dev (also inherited by test); rebuilt native zlib-ng uses MSVCRT. The full backend gate rerun passes without LNK4098.


- TASK-089 / DEC-013: current implementation and CI scope is Windows-only. TASK-086 native Linux/macOS checks are paused. `.github/main-branch-protection.json` and `scripts/ci/verify-policy.mjs` keep the four Windows required jobs aligned; smoke commands use PowerShell.

- Branding: `src/assets/logo.svg` is the supplied Collectives logo for favicon/title bar/welcome. `src-tauri/icons` Windows PNG/ICO variants were regenerated; existing non-Windows icons unchanged.
- Sidebar Add Markdown files reads picked Markdown paths; missing paths are created exclusively before adding collection metadata. Existing files are never overwritten.

- `fs_layer/owned_artifacts.rs` recognizes the exact three document staging/backup filename forms with canonical UUID v4. Watcher filters these before queueing and delivery, retaining real rename endpoints as modified; `fs_ops::read_children` excludes owned files from folder trees.

- TASK-096 reimports the updated 27×27 logo from the same supplied path and regenerates Windows icons with reduced source padding. TASK-022 cleanup remains paused with no implementation retained; TASK-021 only filters owned artifact visibility/events.

- TASK-109 / DEC-017, TASK-110 and TASK-111 are accepted on Windows; their archives record document-session, metadata projection and watcher validation.
