# 01 — Core State, Workflows, IPC & Backend Decoupling Specification (GPUI Port)

> **Scope:** Exhaustive technical specification of Collectives' frontend state management, workflows, lifecycles, IPC contracts, and Rust backend (`src-tauri`) decoupling blueprint for the pure-Rust GPUI rewrite targeting **Windows** and **Linux**.
>
> **Source of truth audited:** `contracts/*`, `src/index.tsx`, `src/App.tsx`, `src/types/index.ts`, `src/stores/*`, `src/workflows/*`, `src/features/*`, `src/platform/*`, `src/shared/ipc/*`, `src/lib/startupThemeCache.ts`, `src/components/quickNotes/QuickNotesCompanion.tsx`, `src/components/tree/FolderRefNode.tsx`, and `src-tauri/src/*`.

---

## 1. Architecture & Data Flow Overview

### 1.1 Current Layered Topology (SolidJS + Tauri) → Target GPUI Mapping

Collectives is already structured around a strict unidirectional separation between **Stores/Sessions**, **Workflows**, **Feature Application/Infrastructure Layers**, and **Rust Application Services / Repositories**:

```mermaid
flowchart TD
    subgraph UI["UI Shell (SolidJS -> GPUI Views)"]
        App["App / WindowFrame / AppShell"]
        Tree["TreeWorkspace / Sidebar / FolderRefNode"]
        Editor["DocumentWorkspace / EditorToolbar"]
        Modals["ArchiveWorkflow / SettingsWorkflow / QuickOpen / ContentSearch / RecoveryDialog"]
        QN["QuickNotesCompanion Window"]
    end

    subgraph WF["Workflows & Coordinators (GPUI Entities / Services)"]
        Lifecycle["AppLifecycleWorkflow + StartupScheduler"]
        Nav["NavigationWorkflow + NavigationHistory"]
        Leases["OperationLeaseRegistry"]
        FRReady["FolderRefReadiness + FolderRefFeed"]
        LinkSvc["NoteLinkServices (Cache + Navigation Coordinator)"]
    end

    subgraph Stores["State Owners (GPUI Models / Globals)"]
        ColStore["collectionsStore + Normalized MetadataCache"]
        EdStore["editorStore (DocumentSession)"]
        TabsStore["editorTabsStore (Per-Collection Tabs)"]
        UiStore["uiStore (Tree Expansion, Selection, Panels)"]
        QnWs["QuickNotesWorkspace + QuickNoteSession + RecoveryJournal"]
    end

    subgraph Backend["Rust Core (Decoupled from Tauri -> Direct Async Calls)"]
        Svc["AppServices (Arc-backed Repository Ports)"]
        Watch["WatchManager (notify -> BackendEvent channel)"]
        IdCache["FileIdentityCache (file-id)"]
        SQLite["SQLite Stores (metadata-v1, custom-templates, quick-notes)"]
        FS["Atomic Document/Settings/Archive FS Ops"]
    end

    UI --> WF
    UI --> Stores
    WF --> Stores
    Stores --> Svc
    WF --> Svc
    Watch -- "BackendEvent (mpsc/broadcast)" --> ColStore
    Watch -- "BackendEvent" --> FRReady
    Svc -- "BackendEvent::CollectionDeltaV2" --> ColStore
    Svc --> SQLite
    Svc --> FS
    Svc --> Watch
    Svc --> IdCache
```

### 1.2 Core Ownership Rules (Must Preserve in GPUI)

1. **`DocumentSession` (`editorStore`) is the sole owner of document identity, save barriers, CAS tokens, conflict state, and draft recovery.** UI views never call `write_file` directly; they push edits through `updateContent` / `markContentChanged` and request transitions through `selectEntry`, `openFile`, `closeFile`, or `flushPendingSave`.
2. **`collectionsStore` owns the collection list, active collection, normalized metadata cache, broken entries, move prompts, and serialized collection operations.** Mutations on a given collection are serialized per-collection (`collectionOperations` queue), and watcher syncs are coalesced via a single drain loop (`watchDrain` + `pendingWatch`).
3. **`OperationLeaseRegistry` is the app-wide close barrier for long-running side-effect workflows** (archive imports/exports, theme/font mutations, etc.). Window close MUST await `waitForIdle()` before flushing dirty editors.
4. **Per-collection ephemeral state** (open tabs in `editorTabsStore`, back/forward stacks in `navigationHistory`) is keyed by `collectionId` and survives switching between collections within an app session.
5. **Quick Notes runs in a separate companion window** (`QuickNotesCompanion`) with its own independent SQLite database (`quick-notes.sqlite`), `QuickNotesWorkspace`, `QuickNoteSession`, and 32-entry `RecoveryJournal`. A corrupt Quick Notes DB must never block the main workspace (lazy connection open).

### 1.3 WebView `localStorage` Keys → Native GPUI Persistence Mapping

Because GPUI has no browser `localStorage`, every client-side persisted key must be migrated to native storage under `app_data_dir`:

| Legacy `localStorage` Key | Value Schema | Owner | Recommended GPUI Storage |
|---|---|---|---|
| `collectives:startup-theme:v1` | `StartupThemeSnapshot` JSON | `startupThemeCache.ts` | `<app_data_dir>/startup-theme.json` (read synchronously before window paint) |
| `lastActiveCollectionId` | `string` (UUID) | `collectionsStore` / `AppLifecycleWorkflow` | `<app_data_dir>/ui-state.json` (`lastActiveCollectionId`) |
| `lastSelectedEntryId` | `string` (entry UUID or FolderRef child path) | `uiStore` / `AppLifecycleWorkflow` | `<app_data_dir>/ui-state.json` (`lastSelectedEntryId`) |
| `sidebarWidth` | `number` (px, default `280`) | `uiStore` | `<app_data_dir>/ui-state.json` (`sidebarWidth`) |
| `collectives.noteDirectory.<collectionId>` | `string` (directory path) | `App.tsx` (New Note dialog) | `<app_data_dir>/ui-state.json` (`noteDirectories: HashMap<String, String>`) |
| `collectives.recoveryDrafts.v1` | `RecoveryDraft[]` (max 8, <=2 MiB each, <=6 MiB total) | `features/editor/recovery.ts` | `<app_data_dir>/recovery/editor-drafts.json` (atomic temp+rename) |
| `collectives:quick-notes:recovery:v1:<uuid>` | `QuickNoteRecoveryDraft` (max 32 files, non-evicting) | `features/quickNotes/recoveryJournal.ts` | `<app_data_dir>/recovery/quick-notes/<uuid>.json` (one atomic file per key so corrupt files remain isolated and inspectable) |
| `collectives:quick-notes:always-on-top:v1` | `"true"` / `"false"` | `QuickNotesCompanion.tsx` | `<app_data_dir>/ui-state.json` (`quickNotesAlwaysOnTop: bool`) |
| `collectives:quick-notes:position:v1` | `{ x: f64, y: f64 }` (logical px) | `quickNotesWindow.ts` / `QuickNotesCompanion.tsx` | `<app_data_dir>/ui-state.json` (`quickNotesPosition: Option<(f64, f64)>`) |

---

## 2. Progressive Startup (<1000ms Budget) & Safe Window Close Lifecycle

### 2.1 Startup Timing & Pre-Mount Boot (`src/index.tsx`, `src/lib/startupThemeCache.ts`)

1. **T = 0 ms (`markStartupOrigin`):** Capture monotonic `Instant::now()` at process startup before window creation.
2. **Synchronous Startup Theme Cache (`applyCachedStartupTheme`):**
   - Before mounting the main view, read `StartupThemeSnapshot` synchronously:
     - `theme` (`"dark"` | `"light"`), `background`, `surface`, `text`, `secondaryText`, `accent`, `fontScale` (`> 0`), `noteLayout` (`"centered"` | `"wide"`), `noteWidth` (clamped `[480, 1200]`), `tabWidth` (clamped `[100, 280]`).
   - Apply cached palette/typography immediately so first GPUI frame has zero theme flash.
   - Updated (`cacheStartupTheme`) whenever `applyThemeSettings` applies full `Settings`.
3. **Backend Bootstrap (formerly `tauri::Builder::setup`):**
   - Resolve `app_data_dir` and `collections_dir = app_data_dir/.collections`.
   - Run `collection::import_transaction::recover(&collections_dir)` (rolls back or completes interrupted archive/collection transactions).
   - Construct `AppServices::from_paths(app_paths, event_sink)` (runs SQLite metadata migration if needed, opens `custom-templates.sqlite`, lazily configures `quick-notes.sqlite`).
   - Initialize `WatchManager` with the backend event channel and construct `FileIdentityCache`.

### 2.2 Progressive Startup Scheduler (`src/workflows/startupScheduler.ts`)

- **Hard budget constant:** `STARTUP_MAX_DELAY_MS = 1000` ms from `startupOrigin`.
- **Stages (`StartupStage`):** `"booting"` → `"loading-workspace"` → `"opening-note"` → `"hydrating"` → `"ready"`.
- **Progress State (`StartupProgress`):**
  - `stage: StartupStage`
  - `label: String`
  - `progress: u8` (`0..=100`)
  - `blockingShell: bool`
- **Initial state:**
  - If `lastActiveCollectionId` exists (`expectRestore = true`): `{ stage: "booting", label: "Loading workspace…", progress: 18, blockingShell: true }`.
  - Otherwise (`expectRestore = false`): `{ stage: "hydrating", label: "Preparing workspace…", progress: 65, blockingShell: false }`.
- **Hard 1000 ms Watchdog Timer:**
  - Armed for `remainingBudgetMs() = max(0, 1000 - elapsedMs())`.
  - If it fires before completion, sets `deadlineHit = true`, `shellReleased = true`, and emits `READY_STARTUP_PROGRESS` (`stage: "ready", progress: 100, blockingShell: false`) so startup can **never** block interactivity past 1000 ms.
- **`scheduleDeferred(delayMs, task)`:**
  - Increments `pendingDeferred`.
  - Clamps actual sleep to `min(max(0, delayMs), remainingBudgetMs())`.
  - Runs async task; on completion decrements `pendingDeferred` and transitions to `"ready"` once `shellReleased && pendingDeferred == 0`.

### 2.3 Critical Path vs. Deferred Hydration Waves (`src/workflows/AppLifecycleWorkflow.ts`)

**Parallel Track A (Concurrent with Critical Path):**
- Register native window close-request interceptor immediately so it never blocks first paint.
- Call `load_settings` concurrently; on success apply theme + update `StartupThemeSnapshot`.
  - On error: fallback to `DEFAULT_SETTINGS = { theme: "dark", fontScale: 1.0 }`.
  - If error matches `^settings_(?:read_error|invalid_file|future_version|storage_unavailable):` (`isSettingsRecoveryError`), open `SettingsRecoveryDialog` with the raw error and allow explicit `save_settings(DEFAULT_SETTINGS, recoveryConfirmed: true)` which preserves a `.corrupt-<uuid>.bak` backup first.

**Critical Path (Zero Artificial Delay):**
1. `setStage("loading-workspace", "Loading collections…", 32)` → `collectionsStore.loadCollections()`.
2. If `savedCollectionId` exists in loaded collections:
   - `setStage("loading-workspace", "Opening workspace…", 52)` → `collectionsStore.openCollection(savedCollectionId, { deferBackgroundWork: true })`.
   - Read `lastSelectedEntryId`. Look up entry in `activeCollection.entries`:
     - If found as `Entry::File`: `priorPath = Some(entry.path)`.
     - If not found and contains `/` or `\`: treat as a FolderRef child path (`priorPath = Some(lastSelectedEntryId)`).
     - If not found and has no path separator (`staleEntryId`): discard `lastSelectedEntryId`, show notice `"Last note unavailable"`.
   - If valid `lastSelectedId`:
     - If `priorPath`: `setStage("opening-note", "Opening last note…", 74)`.
     - Auto-expand all ancestor groups (`findAndExpand`) OR matching FolderRef root + intermediate subfolder paths (`findFolderRefAndExpand`, case-insensitive slash-normalized prefix match).
     - `await editorStore.selectEntry(lastSelectedId)` (triggers single-read file open via selection effect).
3. **Shell Release:** `scheduler.releaseShell("Loading background services…")` → unlocks interactive shell (`blockingShell = false`, `stage = "hydrating"`, `progress >= 82`).

**Bounded Progressive Hydration Waves (all delays clamped to remaining 1000 ms budget):**

| Wave | Nominal Delay | Tasks Executed | Guard Conditions |
|---|---|---|---|
| **Wave 1** | `16 ms` (~1 frame) | 1. Attach backend event listeners (`collectionsStore.initializeListeners()`).<br>2. Await `settingsPromise`; if `customFonts` non-empty, fetch `fonts_dir` and register custom fonts with GPUI text system. | Abort if disposed; font registration errors surface non-blocking `appNotice`. |
| **Wave 2** | `70 ms` | If `restoredCollectionId` is still the active collection: `collectionsStore.hydrateActiveCollectionWatch(targetId)` → `initialize_identity_cache(id)` + `watchActiveCollection()` (`sync_collection_watches`). | Abort if disposed or user switched collections. |
| **Wave 3** | `150 ms` | 1. If `restoredCollectionId` still active: `collectionsStore.validateActiveCollection()` (checks missing files/folders + runs move detection).<br>2. `refreshRecoveryDrafts()` (loads stored recovery drafts, prunes any draft whose `baseVersionToken` and `content` already match disk, opens `RecoveryDialog` if any remain). | Abort if disposed. |

### 2.4 Global Shortcuts & Window Events (`AppLifecycleWorkflow.ts`)

- Ignored while IME composing or when a modal focus scope is open (`[data-modal-focus-scope='true']`):
  - `Alt+ArrowLeft` / `Alt+ArrowRight`: `navigateHistory("back" | "forward")` (ignored when focus is inside a text input/editable).
  - `Ctrl/Cmd+P`: Open Quick Open dialog (requires `activeCollectionId`, else notice).
  - `Ctrl/Cmd+Shift+F`: Open Content Search dialog (requires `activeCollectionId`, else notice).
  - `Ctrl/Cmd+N`: Start New Note workflow.
  - `Ctrl/Cmd+W`: Close active tab (`handleCloseActiveTab`) when a file is open.
- Unload / sudden termination safety: `pagehide` / `beforeunload` call `flushPendingRecoveryDraft()` synchronously. In GPUI, hook both window close request and `App::on_app_quit` / signal handler to flush pending recovery drafts to disk synchronously.

### 2.5 Safe Window Close Transaction (`createAppCloseTransactionHandler`, `operationLease.ts`)

1. **Operation Lease Registry (`OperationLeaseRegistry`):**
   - `register(label) -> OperationLease { token: "workflow-lease-<n>", label, release() }` (idempotent `release()`).
   - `activeCount()`, `activeLabels()`, `waitForIdle() -> Future<()>`.
   - Used by: `ArchiveWorkflow` (`runArchiveOperation` for Import Folder, Import ZIP, Export Folder, Export ZIP), `SettingsWorkflow` / `ThemePanel` (theme/font imports/exports/saves).
   - Presentation predicates (`src/workflows/presentation.ts`):
     - `archiveSubmitDisabled = operationPending || activeLeaseCount > 0`
     - `shouldRenderEmptyWorkspace = !hasSelection && !archiveDialogOpen`
     - `closeMustWaitForOperations = activeLeaseCount > 0 || operationPending`
2. **Main Window Close Flow (`createCloseRequestHandler` + `createAppCloseTransactionHandler`):**
   - Intercept OS window close (`preventDefault()` / GPUI `on_window_should_close` returning `false` while async close transaction runs).
   - Re-entrancy guard: `closeInProgress` boolean prevents duplicate concurrent close transactions.
   - Step 1: `await operationLeaseRegistry.waitForIdle()`.
   - Step 2: If `flushAdditionalEditors` is provided, await it; abort close if `false`.
   - Step 3: `const closed = await editorStore.closeFile()` (attempts final serialized CAS save of dirty buffer).
   - Step 4: If `closed == true` → destroy/close native window.
   - Step 5: If `closed == false` or error thrown → reset `closeInProgress = false`, keep window open, show `"Close blocked"` notice with error details (draft remains in editor + persisted recovery draft).
3. **Quick Notes Companion Window Close Flow (`QuickNotesCompanion.tsx`):**
   - Intercept window close; guard with `closing || pending`.
   - Step 1: Persist current logical window `(x, y)` position (`outerPosition / scaleFactor`).
   - Step 2: `if await workspace.close()` (flushes active `QuickNoteSession` via CAS write loop until `!dirty && !inFlight && !blocked`) → destroy window.
   - Step 3: If flush fails (conflict/error/missing) → keep window open so user can review/resolve.

---

## 3. Stores & State Schemas

### 3.1 `collectionsStore` (`src/stores/collections.ts`)

#### State Schema

| Field | Type | Default | Description |
|---|---|---|---|
| `collections` | `Vec<Collection>` | `[]` | All loaded collections (`id`, `schemaVersion: 1`, `name`, `createdAt`, `updatedAt`, `entries`, `metadata?`). |
| `activeCollectionId` | `Option<String>` | `None` | Currently open collection ID. Persisted to `lastActiveCollectionId`. |
| `loading` | `bool` | `false` | True while `loadCollections()` is in flight. |
| `error` | `Option<String>` | `None` | Last collection-level error message. |
| `brokenEntries` | `Vec<BrokenEntry>` | `[]` | Entries whose disk paths are missing (`{ id, path, reason }`). |
| `movePrompt` | `Option<MovePrompt>` | `None` | `{ entryId, oldPath, newPath, fileName }` when `FileIdentityCache` locates a moved/renamed file. One prompt at a time. |
| `movePromptDeferred` | `bool` | `false` | True when user clicked "Later"; badge in sidebar lets user call `reviewMovePrompt()`. |

#### Internal Coordination State (Non-UI)
- `normalizedCaches: HashMap<CollectionId, MetadataCacheState>` — normalized entry/children maps + revision & filesystem feed cursors.
- `collectionOperations: HashMap<CollectionId, FutureQueue>` — per-collection FIFO serialization chain (`runCollectionOperation`).
- `reconciliationInFlight: HashMap<CollectionId, SharedFuture>` — deduplicates concurrent `reconcile_collection_snapshot` calls.
- Watcher drain state: `pendingWatch`, `watchDrain`, `installedWatchSignature`, `watchVersion`.

#### Derived State
- `activeCollection()`: finds `collections.iter().find(|c| Some(&c.id) == activeCollectionId.as_ref())`.
- `getParentGroupId(entryId)`: recursive DFS returning enclosing `Entry::Group.id` or `None` for root.
- `getFolderRefWatchCursor(collectionId)`: returns `Some({ streamId, subscriptionEpoch, sequence })` **only** if `cache.filesystemCursorTrusted && !streamId.is_empty() && !subscriptionEpoch.is_empty()`.

#### Actions & Invariants
- `loadCollections()`: calls `get_collections`, populates `collections`, seeds `normalizedCaches` preserving existing `activeRevision` if present.
- `openCollection(id, { deferBackgroundWork })`:
  1. **Save barrier:** if `editorStore.openFilePath.is_some()`, calls `editorStore.closeFile()`; throws & blocks switch if `false`.
  2. Sets `activeCollectionId = Some(id)`, persists `lastActiveCollectionId`, calls `invalidateNoteLinkCache()`, calls `editorStore.selectEntry(None)`, calls `uiStore.reset()`.
  3. Unless `deferBackgroundWork`, runs `hydrateActiveCollectionWatch(id)` then `validateActiveCollection()`.
- `createCollection(name)` / `renameCollection(id, newName)` / `importFolder(path, name)`: case-insensitive duplicate name check before backend call (`c.name.toLowerCase() == name.toLowerCase()`).
- `deleteCollection(id)`: calls `delete_collection`; if active, clears `activeCollectionId`, `brokenEntries`, `lastActiveCollectionId`, `installedWatchSignature`, awaits `watchDrain`, and calls `clear_watches`.
- **Tree mutation actions** (`addFiles(paths, parentGroupId?)`, `addFolderRef(path)`, `createGroup(name, parentPath)`, `renameGroup(groupId, newName)`, `removeEntry(entryId)`, `deleteGroupAndPromote(groupId)`, `moveEntry(entryId, newParentPath, newIndex)`):
  - All execute inside `runCollectionOperation(activeId, ...)`.
  - After backend mutation: `reconcileCollectionSnapshot(activeId)` → (for add/remove/deleteGroup) `validateCollectionNow(activeId)` → `watchActiveCollection()`.
  - `addFiles` with `parentGroupId` locates the group's index path (`number[]`) and calls `add_entry` per file with `Uuid::new_v4()`; without `parentGroupId` calls `add_file_entries`.
- `relinkEntry(entryId, newPath)`: deep-clones `activeCollection`, updates matching `file` or `folder-ref` entry's `path`, calls `update_collection`, then `reloadActiveCollection` → `validateActiveCollection` → `watchActiveCollection`.
- `clearMovePrompt()`, `deferMovePrompt()`, `reviewMovePrompt()`.

### 3.2 `editorStore` (`src/stores/editor.ts` → `createDocumentSession`)

Thin wrapper around `createDocumentSession` wired to `DocumentSelectionPort { selectedEntryId, selectEntry }` from `uiStore`. Full schema & state machine in **Section 4**.

### 3.3 `uiStore` (`src/stores/ui.ts`)

#### State Schema

| Field | Type | Default | Persistence |
|---|---|---|---|
| `expandedNodes` | `HashMap<String, bool>` | `{}` | Ephemeral (reset on collection switch). Keys are group IDs, FolderRef entry IDs, or FolderRef nested directory paths. |
| `selectedEntryId` | `Option<String>` | `None` | Persisted to `lastSelectedEntryId` (removed when `None`). Holds collection entry UUID **or** absolute path for FolderRef child files/folders. |
| `isSidebarOpen` | `bool` | `true` | Ephemeral. |
| `sidebarWidth` | `f32` | `280.0` | Persisted to `sidebarWidth`. |
| `isReferencePanelOpen` | `bool` | `false` | Ephemeral (reset on collection switch). Outline & Backlinks right panel (shown only when `editorStore.fileKind == "markdown"`). |

#### Actions
- `toggleSidebar()`, `setSidebarOpen(bool)`, `setSidebarWidth(f32)`
- `toggleReferencePanel()`, `setReferencePanelOpen(bool)`
- `toggleExpand(id)`, `setExpanded(id, bool)`, `isExpanded(id) -> bool`
- `selectEntry(Option<String>)`, `isSelected(id) -> bool`
- `reset()` — clears `expandedNodes`, `selectedEntryId`, `isReferencePanelOpen` (preserves `isSidebarOpen` and `sidebarWidth`).

---

## 4. DocumentSession State Machine (`src/features/editor/documentSession.ts`)

### 4.1 Complete State Schema

| Field | Type | Initial | Semantics |
|---|---|---|---|
| `openFilePath` | `Option<String>` | `None` | Currently open document path. |
| `openFileContent` | `String` | `""` | Last confirmed on-disk content. |
| `currentContent` | `String` | `""` | Latest local buffer content (fallback when no live `currentContentReader` is registered). |
| `isDirty` | `bool` | `false` | Local edits differ from `openFileContent`. |
| `mode` | `EditorMode` | `"edit-render"` | `"view"` \| `"edit-source"` \| `"edit-render"`. |
| `isSaving` | `bool` | `false` | Save queue drain or overwrite check currently running. |
| `isReadOnly` | `bool` | `false` | Locks edits & forces `"view"` mode. |
| `error` | `Option<String>` | `None` | Active error banner text (`"{code}: {message}"` for `SafetyError`). |
| `saveNotice` | `Option<String>` | `None` | Non-fatal post-commit warning banner (`"Saved successfully. ..."`). |
| `conflictKind` | `Option<"file" \| "metadata">` | `None` | Active conflict barrier blocking automatic writes until resolved. |
| `pendingNavigation` | `Option<WikilinkFragment>` | `None` | `{ type: "block" \| "heading", value: String }` consumed by editor after open. |
| `pendingSearchPosition` | `Option<SearchPos>` | `None` | `{ path, lineNumber (>=1), columnUtf16 (>=0) }` consumed by editor after content search jump. |
| `pendingSelection` | `Option<String>` | `None` | Entry ID currently awaiting save-barrier completion inside `selectEntry`. |
| `versionToken` | `String` | `""` | 64-char hex **BLAKE3** hash of raw on-disk file bytes (including BOM and original CRLF/LF). |
| `generation` | `u64` | `0` | Monotonically incremented on every open/close/reload/FolderRef-begin/recovery-restore to fence stale async responses. |
| `revision` | `u64` | `0` | Monotonically incremented on every local edit within the current generation. |
| `recoverySessionId` | `String` | `""` | Unique session token per open document instance (`"{timestamp}-{random}"` or UUID). |
| `recoveryCollectionId` | `String` | `""` | Active collection ID associated with this document for recovery drafts. |
| `fileKind` | `Option<FileKind>` | `None` | `"markdown"` \| `"text-source"`. |
| `lastMarkdownMode` | `EditorMode` | `"edit-render"` | Remembered mode when switching between Markdown documents. |
| `lastHtmlMode` | `"view" \| "edit-source"` | `"view"` | Remembered mode for `.html`/`.htm` files (reset to `"view"` on `closeFile` / `beginFolderRefSnapshot`). |

**Derived getters:**
- `sessionKey = "{generation}:{openFilePath ?? ''}"`
- `currentFileName = basename(openFilePath)` with trailing `.md` (case-insensitive) stripped, or `None`.
- `registerCurrentContentReader(fn)` — allows live editor buffer (CodeMirror in web; GPUI Rope/TextBuffer in Rust) to supply latest text on save/recovery without copying the full string on every keystroke (`markContentChanged()`).

### 4.2 File Capabilities & Mode Transitions (`contracts/file-capabilities.v1.json`, `src/shared/htmlPreview.ts`)

- **Classification (`classifyFilePath`):**
  - `markdown`: `.md`, `.markdown`
  - `text-source`: 92 code/config/markup extensions (`txt`, `cs`, `json`, `jsonc`, `toml`, `yaml`, `yml`, `xml`, `html`, `htm`, `js`, `mjs`, `cjs`, `ts`, `mts`, `cts`, `tsx`, `jsx`, `css`, `scss`, `sass`, `less`, `uss`, `rs`, `py`, `java`, `kt`, `kts`, `swift`, `dart`, `c`, `h`, `cpp`, `cc`, `cxx`, `hpp`, `hh`, `go`, `rb`, `php`, `lua`, `r`, `scala`, `hs`, `ex`, `exs`, `zig`, `gd`, `hlsl`, `hlsli`, `glsl`, `vert`, `frag`, `comp`, `wgsl`, `shader`, `cginc`, `svelte`, `vue`, `astro`, `graphql`, `gql`, `tf`, `tfvars`, `hcl`, `nix`, `prisma`, `sol`, `sh`, `bash`, `zsh`, `fish`, `ps1`, `psm1`, `psd1`, `bat`, `cmd`, `sql`, `diff`, `patch`, `proto`, `cmake`, `mk`, `csproj`, `xaml`, `uxml`, `asmdef`, `env`, `ini`, `cfg`, `conf`, `log`) **plus** UTF-8 fallback for unknown non-empty filenames (validated by backend on read: regular file, `<= 10 MiB`, no NUL bytes, valid UTF-8, no binary control chars).
- **Initial Mode on Open (`openFile` / `commitFolderRefSnapshot`):**
  - If `readOnly`: `"view"`
  - Else if `fileKind == "text-source"`:
    - If `.html` or `.htm` (`isHtmlFilePath`): `"view"` (sandboxed preview)
    - Else: `"edit-source"`
  - Else (`markdown`): `state.lastMarkdownMode`
- **`setMode(mode)` Invariants:**
  - If `fileKind == "text-source"`:
    - If HTML file: only `"view"` or `"edit-source"` allowed (and `"view"` only if `isReadOnly`); updates `lastHtmlMode`.
    - Non-HTML text-source: **only** `"edit-source"` allowed (unless `isReadOnly` kept it `"view"`).
  - If `isReadOnly`: only `"view"` allowed.
  - For Markdown: allows `"view"`, `"edit-source"`, `"edit-render"`, and updates `lastMarkdownMode`.

### 4.3 Document Lifecycle State Diagram

```mermaid
stateDiagram-v2
    [*] --> Closed
    Closed --> OpenClean: openFile() / commitFolderRefSnapshot()
    OpenClean --> OpenDirty: updateContent() / markContentChanged()
    OpenDirty --> Saving: saveFile() / flushPendingSave() / closeFile()
    Saving --> OpenClean: WriteReceipt ok & content unchanged during I/O
    Saving --> Saving: edits arrived during I/O (auto-re-enqueued)
    Saving --> FileConflict: external_change_conflict (CAS mismatch or epoch changed)
    OpenClean --> OpenClean: external FS change (handleFilesystemChange -> auto-reload)
    OpenDirty --> FileConflict: external FS change (handleFilesystemChange)
    OpenDirty --> MetadataConflict: metadata delta updated/removed open entry while dirty
    OpenClean --> Closed: metadata delta removed open entry / closeFile()
    FileConflict --> OpenClean: reloadAndDiscard()
    FileConflict --> Saving: overwriteExternalVersion(comparedDiskToken)
    FileConflict --> FileConflict: keepEditing() (hides error banner; conflictKind stays "file")
    FileConflict --> Closed: closeFile(discard=true)
    MetadataConflict --> OpenClean: reloadAndDiscard()
    MetadataConflict --> Closed: closeFile(discard=true)
    Closed --> OpenDirty: restoreRecoveredDraft() (clean or FileConflict if disk diverged)
```

### 4.4 BLAKE3 `WritePrecondition` & Serialized Save Queue

#### `WritePrecondition` Variants (`src-tauri/src/repositories/documents.rs`)
1. `Version { token: String }` — default CAS save. Fails with `precondition_required` if empty, `external_change_conflict` if disk BLAKE3 != `token`.
2. `CreateNew` — delegates to `create_file` (exclusive staged sibling `.{name}.collectives-{uuid}.tmp` + `hard_link` publication, fallback `create_new(true)`; refuses overwrite with `external_change_conflict`).
3. `Overwrite { observedDiskToken: String }` — explicit user-confirmed overwrite after reviewing external changes; still CAS-checked against `observedDiskToken` so a *second* external edit cannot be clobbered!

#### Backend Atomic Write Semantics (`write_file`)
- Checks parent directory exists (`parent_missing`), validates `file_kind`, decodes current file, compares `original.version_token == expected_token`.
- No-op fast path: if decoded `original.content == content`, returns `DocumentWriteReceipt { version_token, warnings: [] }` without touching disk.
- Encoding preservation: normalizes line endings to `\n`, then re-applies original `CRLF` (or dominant newline if `mixed`) and original UTF-8 BOM (`0xEF 0xBB 0xBF`) if present.
- Validates size `<= 10 MiB`, no NUL, no binary controls.
- Writes `<filename>.tmp-<uuid>` with `create_new(true)`, `write_all`, `sync_all`, closes handle (`StagedDocument` RAII drop cleans temp file on any error).
- Final pre-replace CAS check (`file_version_token(path) == expected_token`).
- **Platform publication:**
  - **Windows:** `ReplaceFileW` with backup `.<filename>.collectives-backup-<uuid>`, post-verifies backup token == `expected_token` and destination token == `new_token` (rolls back on race), then deletes backup (emits warning `backup_cleanup_failed` if cleanup fails).
  - **Linux/Unix:** `std::fs::rename(tmp, destination)` (atomic POSIX replace) + `File::open(parent).sync_all()` (emits warning `directory_sync_failed` if directory fsync fails).

#### Serialized Save Queue & Post-Commit Receipt Warnings
- `saveQueue: Vec<SaveSnapshot>` holds at most **one** queued unstarted snapshot per `(path, generation)` — newer revisions supersede older unstarted entries (`enqueueSnapshot`).
- Duplicate suppression: if `activeSaveSnapshot` matches `(path, generation, revision)`, skip enqueue.
- `saveDrainPromise` ensures strictly one `drainSaveQueue()` runs at a time; concurrent callers to `saveFile()` await the active drain.
- **Chaining tokens across queued saves:** `lastPersistedToken` carries the receipt's `versionToken` into the next queued snapshot for the same `openFilePath`.
- **Save-barrier re-enqueue:** after a write commits, if `currentContent != written.content` and no `metadata` conflict exists, `drainSaveQueue` immediately enqueues `currentSaveSnapshot()` so edits typed *during* async disk I/O are flushed before `flushPendingSave` / `openFile` / `closeFile` resolves.
- **Post-commit receipt warnings & `saveNotice`:**
  - On commit, if `receipt.warnings` is non-empty, sets:
    `saveNotice = "Saved successfully. " + warnings.map(|w| w.message).join(" ")`
  - Cleared on `dismissSaveNotice()`, next `saveFile()`, `openFile()`, `closeFile()`, `reloadAndDiscard()`, or `overwriteExternalVersion()`.
- **Conflict guard in `saveFile()`:** throws immediately if `state.conflictKind != null` ("Resolve the current conflict before saving").

### 4.5 External Change Conflict vs. Own-Write Filtering

When `filesystem-changes-v2` notifies `collectionsStore`, it calls `editorStore.handleFilesystemChange(path)`:
1. Ignore if `path != state.openFilePath`.
2. Read disk snapshot via `read_file(path)`.
   - On read error: if `isDirty || isSaving`, increment `filesystemConflictEpoch` (if saving), set `conflictKind = "file"`, `error = "external_change_conflict: ..."` and return `false`. Else set `error` and return `false`.
3. Fence stale read: if `generation != state.generation || path != state.openFilePath`, return `false`.
4. **Own-write filter #1 (in-flight write):** if `activeSaveSnapshot` matches `(path, generation)` and `activeSaveSnapshot.content == snapshot.content` → return `false` (suppress).
5. **Own-write filter #2 (already-committed token):** if `snapshot.versionToken` is non-empty and `snapshot.versionToken == state.versionToken` → return `false` (suppress).
6. **Own-write filter #3 (fallback content match):** if no `versionToken` and `snapshot.content == state.openFileContent && !state.isDirty` → return `false`.
7. **Concurrent edit conflict:** if `state.isDirty || state.isSaving`:
   - If `isSaving`, increment `filesystemConflictEpoch` (so `drainSaveQueue` detects the race upon write completion, re-reads disk, verifies `currentDisk.versionToken == persistedVersionToken`, and throws `external_change_conflict` if someone wrote concurrently).
   - Set `conflictKind = "file"` and `error = "external_change_conflict: file changed outside the app; ..."`. Return `false`.
8. **Clean auto-reload:** returns `true`, signaling `collectionsStore` to auto-reload via `editorStore.openFile(path, isReadOnly)`.
9. **Backend artifact suppression:** `WatchManager` filters out app-owned staging/backup files (`is_owned_document_artifact`: `*.tmp-<uuid-v4>`, `.*.collectives-backup-<uuid-v4>`, `.*.collectives-<uuid-v4>.tmp`), rewriting `RenameMode::Both` (temp → target) into `Modify(Data(Any))` on the real document path.

### 4.6 Conflict Resolution Actions

- **`reloadAndDiscard()`:** awaits any in-flight `saveDrainPromise` (without enqueuing draft), reads disk, clears `saveQueue` and persisted recovery draft, resets `openFileContent = currentContent = disk.content`, `versionToken`, `isDirty = false`, `conflictKind = null`, `error = null`, increments `generation`, creates new `recoverySessionId`.
- **`overwriteExternalVersion(comparedDiskToken)`:** requires `openFilePath && isDirty && !isReadOnly && !isSaving && conflictKind == "file"`. Re-reads disk, verifies `snapshot.versionToken === comparedDiskToken` (else fails with `"the file changed again after comparison"`), clears queued saves for this generation, updates `versionToken`, clears conflict/error, and calls `saveFile({ kind: "overwrite", observedDiskToken })`.
- **`saveDraftCopy(newPath)`:** calls `create_file(newPath, getCurrentContent())` without modifying current document conflict state.
- **`keepEditing()`:** clears `error` banner only; leaves `conflictKind = "file"` active so automatic saves remain blocked while user edits/copies text.

### 4.7 Editor Recovery Draft Flow (`src/features/editor/recovery.ts`)

- **Schema (`RecoveryDraft`):** `{ id, collectionId, entryId, path, baseVersionToken, content, revision, sessionId, updatedAt }`.
- **Identity:** `id = "{collectionId}\0{entryId}\0{path.toLowerCase()}"`.
- **Bounds:** `MAX_DRAFTS = 8`, `MAX_SINGLE_BYTES = 2 MiB`, `MAX_TOTAL_BYTES = 6 MiB` (sorted newest `updatedAt` first when pruning).
- **Debounced Capture:**
  - `updateContent(content)`: if `content == openFileContent`, clears persisted draft; else `scheduleRecoveryDraft(draft, 450 ms)`.
  - `markContentChanged()`: `scheduleRecoveryDraftCapture(metadata, readContent, 900 ms)` (lazy pull from live editor buffer).
- **Cleanup:** `clearPersistedRecoveryDraft(path, sessionId, revision)` clears matching pending timers and stored entries with `draft.revision <= revision` (called after every successful save and on `closeFile(discard=true)` / `reloadAndDiscard()`).
- **Flush:** `flushPendingRecoveryDraft()` synchronously persists any pending timer payload on app close/quit.
- **Restore (`restoreRecoveredDraft(draft, selectionId)`):**
  1. Flushes any currently open dirty note first (blocks if flush fails).
  2. Reads disk file (if missing, `disk = null`).
  3. Re-flushes in case edits happened during read.
  4. Computes `conflict = !disk || !draft.baseVersionToken || disk.versionToken != draft.baseVersionToken`.
  5. Opens buffer with `currentContent = draft.content`, `openFileContent = disk?.content ?? ""`, `versionToken = disk?.versionToken ?? ""`, `conflictKind = conflict ? "file" : null`, `revision = draft.revision + 1`, reusing `draft.sessionId` and `draft.collectionId`.
  6. If not conflicted, immediately persists updated draft (`delayMs = 0`).

### 4.8 Metadata Continuity (`src/features/editor/metadataContinuity.ts`)

When a collection delta or `entry-renamed` arrives, `editorStore.applyMetadataContinuity(changes)` checks only deltas where `change.entryId == selection.selectedEntryId()`:
- `kind == "updated"` with new `entry.path`:
  - If `dirty`: sets `conflictKind = "metadata"`, `error = "metadata_conflict: ..."` (blocks saves & switches until reloaded).
  - If clean: transparently updates `openFilePath = entry.path`.
- `kind == "removed"`:
  - If `dirty`: sets `conflictKind = "metadata"`, retains draft.
  - If clean: calls `closeFile()`.

---

## 5. Collections, Watcher v2 & Archive Workflows

### 5.1 Revisioned Mutations & SQLite Metadata Storage (`src-tauri/src/metadata/`)

- **Canonical database:** `<app_data_dir>/.collections/metadata-v1.sqlite` (WAL mode, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000ms`, bounded retry delays `[0, 10, 25, 50, 100, 200]` ms on `SQLITE_BUSY`).
- **Tables:** `schema_migrations`, `collections` (with `revision INTEGER`), `entries` (`(collection_id, id)` PK, `parent_id`, `entry_type`, `name`, `path`, `sort_order`), `collection_changes` (retention `UI_CHANGE_RETENTION_MAX = 10_000`), `mutation_records` (retention `MUTATION_RETENTION_MAX = 50_000`), `change_feed_state`, `link_index`, `migration_state`, `migration_backups`.
- **Legacy compatibility dual-write:** `SqliteMetadataRepository::save_incremental` writes SQLite transactionally **and** writes `<collections_dir>/<id>.json` atomically via `import_transaction`.
- **V2 Revisioned Mutation (`apply_collection_mutation_v2`):**
  - Request: `{ collectionId, expectedRevision, mutationId, operation }`, where `operation` is one of `addEntry`, `removeEntry`, `moveEntry`, `renameGroup`, `relinkEntry`, `deleteGroupAndPromote`.
  - **Idempotency:** checks `mutation_records(collection_id, mutation_id)`; if found, returns stored `MutationResult` with `idempotentReplay: true`.
  - **CAS Revision Check:** verifies `collections.revision == expectedRevision`, else returns `SafetyError("metadata_revision_conflict", ...)`.
  - Increments `revision`, updates `entries` & `link_index` incrementally, records `collection_changes` + `mutation_records` + `change_feed_state`, prunes old rows, and emits `collection-delta-v2`.

### 5.2 Normalized Metadata Cache & Feed Cursors (`src/features/collections/metadataCache.ts`)

Each collection maintains a `MetadataCacheState`:
- `entries: HashMap<"{collectionId}:{entryId}", NormalizedEntry>`
- `childrenByParent: HashMap<parentKey | "__root__", Vec<entryKey>>`
- `activeRevision: i64`, `streamId`, `sequence`
- `filesystemStreamId`, `filesystemSubscriptionEpoch`, `filesystemSequence: u64`, `filesystemCursorTrusted: bool`
- `fallbackCount: u64`

#### `handleCollectionDeltaV2(payload)` Reconciliation Rules
1. If `reconciliationInFlight.has(collectionId)`, await it first.
2. Ignore if `current.activeRevision >= payload.revision` (duplicate/stale).
3. Validate & apply `applyCollectionDelta`:
   - Requires `delta.revision == state.activeRevision + 1`.
   - Rejects duplicate `entryId` in one delta, invalid entry types/fields, non-group parents, dangling parents, or cycles.
   - Re-sorts affected `childrenByParent` by `(sortOrder, id)` and invalidates ancestor projection entries only (structural sharing for unchanged subtrees).
4. **Gap / Error Fallback:** if `!applied.accepted`, increment `fallbackCount` and trigger `reconcileCollectionSnapshot(collectionId)` (`sync_collection_watches` + authoritative SQLite snapshot + `deriveMetadataDeltas` for editor continuity).
5. On acceptance: project updated `Collection`, invalidate note-link cache, call `editorStore.applyMetadataContinuity(changes)`, and if active collection, call `watchActiveCollection()`.

#### `handleFilesystemChangesV2(payload)` & Watcher v2 Feed Cursors
- **Backend Watcher (`src-tauri/src/fs_layer/watcher.rs`):**
  - Uses `notify::recommended_watcher` pushing visible events into a bounded `sync_channel(1024)` (sets atomic `overflow = true` on full channel).
  - Background worker batches events with `WATCH_BATCH_WINDOW_MS = 150 ms` and `WATCH_BATCH_MAX = 256`.
  - Coalesces adjacent duplicate `"modified"` and `"folder-changed"` items; **never** coalesces across causal boundaries (`"renamed"`, `"deleted"`, `"created"` clear the dedup set).
  - Truncates >256 items and sets `overflow = true`.
  - Maintains `WatchCursor { streamId: UUID, subscriptionEpoch: UUID, sequence: u64 }`. Changing collection or watch spec set rotates `(streamId, subscriptionEpoch)` and resets `sequence = 0`. Unchanged spec sets preserve cursor. Missing files/folders during `sync_collection_specs` are skipped (if `path.try_exists() == Ok(false)`) so broken refs never block snapshots.
- **Frontend Cursor Verification (`applyFilesystemFeed`):**
  - Rejects and triggers snapshot reconciliation (`needsSnapshot = true`) if:
    - `feed.overflow == true`, invalid payload, or `sequence < 1`.
    - `streamId` / `subscriptionEpoch` mismatch when `!filesystemCursorTrusted`.
    - Sequence gap (`feed.sequence != state.filesystemSequence + 1`).
  - Silently drops (no snapshot) if:
    - Mismatched epoch while `filesystemCursorTrusted == true` (in-flight event from old epoch after a fresh `sync_collection_watches`).
    - Duplicate/older sequence (`feed.sequence <= state.filesystemSequence`).
  - On accepted event: updates `filesystemSequence = feed.sequence`, sets `filesystemCursorTrusted = false`.
  - Note: in `watchActiveCollection()`, installing a new `(streamId, subscriptionEpoch)` sets `filesystemSequence = 0, filesystemCursorTrusted = true` so a missing first event triggers fallback while stale events from the prior epoch are dropped.
  - Invalidates note-link cache when `changes.length > 0`, deduplicates changed paths (`modified` flag OR-ed), and runs `editorStore.handleFilesystemChange(path)` (+ auto-reload if clean & modified).

### 5.3 FolderRef Lazy Loading, Readiness & Broken Entry Tracking

#### FolderRef Tree Expansion (`src/components/tree/FolderRefNode.tsx`, `src/features/filesystem/folderRefFeed.ts`)
- Children are **lazy-loaded** via `read_folder_children(path)` only when expanded (`uiStore.isExpanded(entry.id)`).
- Directories are sorted first, then files, alphabetically case-insensitive; app-owned temp/backup artifacts are filtered out; each file includes `size` and `isText` probe.
- Expanding calls `watch_folder(path, entry.id)` (recursive) and `read_folder_children(path)`; collapsing calls `unwatch_folder(path)`.
- `collectionsStore.watchActiveCollection()` also includes `{ path, entryId, recursive: true }` for every expanded `folder-ref` in `sync_collection_watches`.
- **Feed Subscription (`createFolderRefFeedSubscription`):** coalesces bursts of `folder-changed` / `filesystem-changes-v2` events matching the folder root into a single serialized `reloadChildren()` call; `reconcileFolderRefChildren` preserves unchanged `FsEntry` object references.

#### FolderRef Child Open Readiness (`src/features/filesystem/folderRefReadiness.ts`)
Opening a file inside a FolderRef uses a guarded readiness state machine instead of plain `read_file`:
1. `requestFolderRefChild(intentInput, isRequestCurrent)`:
   - Flushes active dirty editor (`editorStore.flushPendingSave()`).
   - Calls `editorStore.beginFolderRefSnapshot()` (clears editor, increments `generation`).
   - Records `activeIntent` + status `"checking"` (keyed by `"{collectionId}:{folderRefEntryId}:{normalizedChildPath}"`) and selects `intent.childPath` in `uiStore`.
2. `resolveFolderRefIntent(intent)`:
   - Calls `read_folderref_snapshot(rootPath, childPath)` with bounded retry backoff schedule **`[0, 25, 75, 175]` ms**.
   - Backend (`read_folderref_snapshot`) enforces:
     - No symlink or Windows reparse point (`0x400`) on any component of root or child (`reparse_escape`, terminal).
     - Canonical containment inside root (`containment`, terminal).
     - Regular file check (`not_regular_file`, terminal).
     - Missing / mid-rename file returns `SafetyError { code: "stale_read", details: { classification: "retryable", reason: "absent_or_create_rename" } }`.
   - Retries **only** on `code == "stale_read" && details.classification == "retryable"`.
   - On success: `editorStore.commitFolderRefSnapshot(childPath, snapshot, generation)` → status `"ready"`.
   - On exhaustion or terminal error: status `"broken"` with `retryable` flag.
3. **Auto-retry from watcher (`retryFolderRefChildFromEvent`):** when `filesystem-changes-v2` reports a change matching `activeIntent`'s `(collectionId, streamId, subscriptionEpoch, childPath)` while status is `"broken" && retryable`, automatically triggers `retryFolderRefChild`.
4. **Cancellation (`cancelFolderRefReadiness`):** invoked on selection change away from `childPath`, FolderRef unmount, or cancelled WikiLink navigation; bumps `invalidation` token and cancels pending retry timers.

#### Broken Entries & Move Detection
- `validate_entries(collectionId)`: spawns parallel blocking `Path::exists` checks for all `File` and `FolderRef` entries; persists `CollectionMetadata { lastValidatedAt, brokenEntryIds }` back into the collection.
- `validateCollectionNow(activeId)` updates `state.brokenEntries` and iterates broken entries calling `detect_moved_entry(activeId, broken.id, broken.path)`:
  - `FileIdentityCache` stores OS-level `file_id::FileId` (NTFS File Index on Windows; `(dev, ino)` inode on Linux) populated by `initialize_identity_cache`.
  - Scans parent folder of `oldPath` + parent folders of all collection files + all FolderRef roots recursively up to depth `3`.
  - First match populates `state.movePrompt` (`movePromptDeferred = false`) offering **Update path** (`relinkEntry`), **Later** (`deferMovePrompt`), or **Remove from collection** (`removeEntry`).
- Live `entry-deleted` watcher events immediately append a `BrokenEntry { id, path, reason: "File not found (deleted outside app)" }`.

### 5.4 Archive Export / Import & Conflict Resolution (`src/workflows/ArchiveWorkflow.tsx`, `src-tauri/src/collection/archive.rs`)

- All archive operations run inside `runArchiveOperation(leaseRegistry, label, op)` so window close waits for completion.
- **Import Folder:** `pickDirectory` → prompt collection name (default: folder basename or `"Imported Vault"`) → `import_folder(path, name)` → appends collection & opens it.
- **Export Collection to Folder:** `pickDirectory` → `export_collection_to_folder(collectionId, destPath)`.
- **Export Collection to ZIP:** `saveZipDialog` (`collection.zip`) → `export_collection_to_zip(collectionId, destZipPath)`.
- **Import ZIP (Preflight + Conflict Resolution):**
  1. `pickZipFile` → `pickDirectory` (extraction destination).
  2. Preflight: `check_zip_conflicts(zipPath, destFolder) -> Vec<ZipConflict>`.
     - Each `ZipConflict` contains `{ conflictId, entryId, displayName, targetPath, originMembers, allowedResolutions: ("overwrite" | "rename" | "skip")[], kind }`.
  3. If conflicts exist: open `ZipConflictDialog`; user maps each `conflictId -> ZipResolution`.
  4. Execute `import_zip(zipPath, destFolder, resolutions)` inside an atomic transaction (`import_transaction.rs`, supporting cross-volume staging with `.collectives-stage-<txId>/.collectives-owner` and startup recovery).
  5. Backend saves new collection, updates `link_index`, returns `Collection`; frontend appends and opens it.

---

## 6. Navigation & Per-Collection Tabs State

### 6.1 Serialized Selection Workflow (`src/workflows/NavigationWorkflow.ts`)

- **`selectionTransition` FIFO queue (`queueSelectionTransition`):**
  - App's reactive selection effect watches `uiStore.state.selectedEntryId` and `folderRefReadiness.state.activeIntent`.
  - When a file (direct or FolderRef child) is selected and `!isSameTabPath(editorStore.openFilePath, info.path)`, it queues `editorStore.openFile(info.path, false)`.
  - If open is blocked (e.g., current dirty file failed to save) or throws while selection is still current: calls `restoreDisplayedSelection()` (reverts `uiStore.selectedEntryId` back to the entry matching `editorStore.openFilePath`) and shows `"File switch blocked"` / `"Could not open ..."` notice.
  - When a non-file (`group`, `folder-ref`, FolderRef subfolder, or `None`) is selected while a file is open: queues `closeEditorForTransition()`.
- **`openQuickCandidate(candidate)`:**
  1. `await editorStore.selectEntry(candidate.entryId)` (runs save barrier before updating `uiStore.selectedEntryId`).
  2. `await selectionTransition` (lets the queued open settle).
  3. Verifies selection & collection didn't change mid-flight; if `openFilePath` still doesn't match `candidate.path`, performs fallback `editorStore.openFile(candidate.path)`.
- **`openContentResult(result)`:** calls `openQuickCandidate`, then `editorStore.navigateToPosition(result.path, result.lineNumber, result.columnUtf16)`.
- **New Note Flow (`App.tsx:handleNewNoteStart` / `handleCreateNewNote`):**
  - Resolves default save directory: selected FolderRef/subfolder → parent dir of selected/open file → remembered `collectives.noteDirectory.<collectionId>` → `pickDirectory`.
  - Rejects empty names, `/`, `\`, `\0`, `.`, `..`; normalizes to `<baseName>.md`.
  - Calls `create_file(targetPath, "# <baseName>\n\n")` (stores `createdNewNote` so retry if `addFiles` fails reuses the same file instead of failing `AlreadyExists`).
  - Calls `collectionsStore.addFiles([targetPath], parentGroupId)`, persists save directory, finds newly added entry, calls `editorStore.selectEntry(entry.id)`, and focuses editor.

### 6.2 Back / Forward Navigation History (`src/features/editor/navigationHistory.ts`)

- Per-collection map: `HashMap<CollectionId, HistoryState { items: Vec<NavigationItem>, cursor: isize, pendingCursor: Option<usize> }>`.
- **Capacity:** `MAX_HISTORY = 50` entries per collection (FIFO eviction from front).
- **Two-phase commit for back/forward:**
  1. `peekHistoryTarget(collectionId, "back" | "forward")` sets `pendingCursor = cursor ± 1` and returns the target `NavigationItem` **without** mutating `cursor` yet.
  2. `navigateHistory` calls `openQuickCandidate(target)`.
  3. If open succeeds, the open-file effect calls `recordNavigation(item)`: because `pendingCursor` matches `(collectionId, entryId)`, it commits `cursor = pendingCursor` and clears `pendingCursor` (preserving forward stack!).
  4. If open fails/is blocked, `cancelHistoryNavigation(collectionId)` clears `pendingCursor` without corrupting history.
- Normal navigation (not matching `pendingCursor` and not matching current location) truncates forward stack `items[..=cursor]`, pushes `item`, trims to `50`, sets `cursor = len - 1`.

### 6.3 Per-Collection Editor Tabs (`src/features/editor/editorTabs.ts` & `src/App.tsx`)

- **State:** `tabsByCollection: HashMap<CollectionId, Vec<EditorTab>>` where `EditorTab = { entryId: String, path: String, label: String }`.
- **Path comparison:** `normalizeTabPath(path)` converts `\` → `/` and lowercases (`isSameTabPath`). *(Linux note: on case-sensitive Linux filesystems, keep exact `path` in `EditorTab.path` for I/O; consider platform-aware path comparison `cfg!(windows)` for case-folding so `/tmp/Note.md` and `/tmp/note.md` do not collide on Linux!)*
- **Tab label:** `tabLabelForPath(path)` = filename with trailing `.md` (case-insensitive) stripped.
- **Auto-registration:** whenever `(activeCollectionId, editorStore.openFilePath)` are both present, `ensureTab(collectionId, entryId, path)` inserts the tab at the end (or updates `entryId`/`path`/`label` in place if path already exists).
  - For files inside a `folder-ref`, `findEntryIdByPath` returns `None`, so `entryId` falls back to `path` (which matches `uiStore.selectedEntryId` for FolderRef children!).
  - Furthermore, `getSelectedEntryInfo()` checks `editorTabsStore.hasPath(activeCol.id, selectedId)` to recognize already-opened FolderRef files (even extensionless UTF-8 text files) as `"file (inside folder-ref)"`.
- **Active tab & dirty indicator:** derived directly from `isSameTabPath(tab.path, editorStore.openFilePath)` and `editorStore.isDirty` (only the active tab can be dirty because switching tabs/files enforces a save barrier).
- **Selecting a tab (`handleSelectTab`):** no-op if already active; else calls `openQuickCandidate({ entryId: tab.entryId, path: tab.path, displayName: tab.label, entryType: "file" })`.
- **Closing a tab (`handleCloseTab`):**
  - **Inactive tab:** removes directly from `tabsByCollection[collectionId]` without touching editor.
  - **Active tab with neighbor (`getNextTabAfterClose`: right neighbor `index + 1` first, else left neighbor `index - 1`):** switches to neighbor via `openQuickCandidate`; removes closed tab **only** if switch succeeded and `openFilePath` actually moved off the closed tab.
  - **Last remaining tab (active):** calls `closeEditorForTransition()` (`editorStore.closeFile()`); removes tab **only** if close succeeded.

### 6.4 WikiLink Resolution, Caching & Ambiguous Navigation (`src/features/links/noteLinkServices.ts`, `App.tsx`)

- **Caches:**
  - `cachedLinkStatuses`: LRU/FIFO map of `JSON.stringify([collectionId, noteName]) -> bool`, max `1000` entries.
  - `cachedPreviews`: LRU map of preview items (`displayName, path, preview, cachedAt`), max `100` entries, TTL `30_000 ms`.
  - `invalidateNoteLinkCache()` clears both caches, bumps `invalidationEpoch`, notifies subscribers (triggered on collection switch, collection delta, snapshot reconcile, or non-empty filesystem change batch).
- **Backend `resolve_wikilink(collectionId, noteName, sourcePath?)`:**
  - Queries `link_index` (`NOTE_LINK_CANDIDATE_SCAN_CAP = 10_000`), validates file identities & readability (`MAX_NOTE_LINK_DOCUMENT_BYTES = 10 MiB`, total validation budget `MAX_NOTE_LINK_VALIDATION_BYTES = 64 MiB`).
  - Recursively scans all `folder-ref` roots (`MAX_NOTE_LINK_FOLDER_DEPTH = 128`), deduplicating by canonical path.
  - Sorts candidates deterministically: same directory as `sourcePath` first → shorter UTF-16 path length → ASCII-lowercased path → exact path → `entryId`.
- **Navigation Handshake:**
  - Single candidate → immediately accepted & opened (uses `requestFolderRefChild` + `resolveFolderRefIntent` for FolderRef candidates, or `openQuickCandidate` for direct file entries), then applies `editorStore.navigateTo(request.fragment)` if `#Heading` or `#^blockId` present.
  - Multiple candidates → opens `NoteLinkCandidates` disambiguation picker.
  - Zero candidates → dispatches missing-wikilink flow (`Dialog` offering to create the note).
  - Strict staleness fencing (`noteLinkNavigationSequence`, `isNoteLinkNavigationCurrent`, context disposal): any collection/editor/selection drift cancels in-flight navigation cleanly and restores focus.

---

## 7. Quick Notes Session & Recovery Journal State Machine

### 7.1 Backend Store (`src-tauri/src/repositories/quick_notes.rs`)

- **Database:** `<app_data_dir>/quick-notes.sqlite`, lazily opened under a single `Mutex<Option<Connection>>`.
- **SQLite Durability Pragmas:** `busy_timeout = 5s`, `PRAGMA quick_check` == `"ok"`, `journal_mode = WAL` (mandatory on disk), `synchronous = FULL`, `user_version = 1`.
- **Schema:**
  ```sql
  CREATE TABLE quick_notes (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT,
    content TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision > 0),
    updated_at INTEGER NOT NULL,
    write_id TEXT NOT NULL
  );
  ```
- **Commands & CAS / Idempotency Semantics:**
  - `list_quick_notes` → `ORDER BY updated_at DESC, id`, computes `displayTitle` (trimmed `title`, else first non-empty trimmed line of `content`, else `"Untitled"`).
  - `read_quick_note(id)` → `Option<QuickNote>`.
  - `create_quick_note(title, content)` → new UUID `id`, `revision = 1`, `updated_at = epoch_ms`, new UUID `write_id`.
  - `write_quick_note(id, expectedRevision, title, content, writeId)`:
    - Validates `writeId` is a valid UUID (`quick_notes_invalid_write_id`).
    - Runs in `BEGIN IMMEDIATE` transaction.
    - Missing row → `WriteQuickNoteResult::NotFound { id }`.
    - **Idempotent replay check:** if `current.write_id == write_id`: if `(content, title)` matches, returns `Saved { note: current }`; if payload differs, errors `quick_notes_write_id_reused`.
    - **CAS check:** if `current.revision != expected_revision` → returns `Stale { current }`.
    - Increments `revision` (capped at `2^53 - 1` = `9_007_199_254_740_991`), sets `updated_at = now_ms`, updates row `WHERE id=?1 AND revision=?7`, returns `Saved { note }`.
  - `delete_quick_note(id, expectedRevision, confirmed)`:
    - If `!confirmed` → `ConfirmationRequired`.
    - Checks existence (`NotFound`) and `current.revision == expected_revision` (`Stale { current }`), else deletes and returns `Deleted { id }`.

### 7.2 32-Entry `RecoveryJournal` & Lineage Replay Rules (`src/features/quickNotes/recoveryJournal.ts`)

- **Record Schema (`RecoveryDraft`):**
  ```ts
  {
    version: 1,
    noteId: string,
    baseRevision: number,        // positive safe integer
    operationId: string,         // UUID of current unsaved content
    pendingWriteId: string | null, // UUID of in-flight write dispatched to SQLite
    title: string | null,
    content: string,
  }
  ```
- **Hard Capacity & Non-Eviction Invariant:**
  - `maxEntries = 32` (`prefix = "collectives:quick-notes:recovery:v1:"`).
  - **NEVER** evicts another unsaved session or truncates content when full; `write()` throws `"Recovery journal is full. Save or review existing drafts first."` (causes `journalSafe = false`, `status = "unsafe"`).
  - Corrupt records are **never** silently deleted during `read()`; they are returned in `errors: string[]` while preserving the raw record on disk.
- **Lineage Replay Classification (`recoveryRelation(draft, native)`):**
  1. `native.id != draft.noteId` → **`"conflict"`**
  2. `native.writeId == draft.operationId && native.content == draft.content && native.title == draft.title` → **`"committed"`** (exact draft already reached SQLite; safe to mark clean and delete journal entry).
  3. `native.revision == draft.baseRevision` → **`"base"`** (SQLite untouched since draft branched; safe to replay write with `expectedRevision = native.revision`).
  4. `native.revision == draft.baseRevision + 1 && native.writeId == draft.pendingWriteId` → **`"ownCommit"`** (our own earlier in-flight write succeeded while newer edits were typed; advance `draft.baseRevision = native.revision`, clear `draft.pendingWriteId = null`, persist journal, then commit latest draft).
  5. Anything else → **`"conflict"`** (an external/other writer modified the note; block writes until explicit user review).

### 7.3 `createQuickNoteSession` State Machine (`src/features/quickNotes/application.ts`)

- **State (`QuickNoteSessionState`):**
  - `note: QuickNote` (last known native row), `title`, `content`, `dirty`, `saving`, `journalSafe`, `error: Option<String>`.
  - `canClose = !dirty && !saving && blocked.is_none()`.
  - `status`: priority order: `blocked ("conflict" | "missing")` → `saving ("saving")` → `!dirty ("saved")` → `issue ("error")` → `journalSafe ("journaled")` → `"unsafe"`.
- **Edit Path (`accept(content, title)`):**
  - Generates new `operationId = Uuid::new_v4()`, marks `dirty = true`, clears `issue`, writes to `RecoveryJournal` synchronously (`record()`), emits state.
  - If `!blocked`, schedules debounced commit after **`200 ms`** (`schedule()`).
- **Commit Path (`perform()` inside single-flight `inFlight` promise):**
  1. Re-reads `persistence.read(native.id)` and runs `reconcile(current)`:
     - Missing → `blocked = "missing"`.
     - `"conflict"` → `blocked = "conflict"`, updates `native = current`.
     - `"committed"` → `dirty = false`, removes journal record, returns early.
     - `"ownCommit"` → advances `baseRevision`, clears `pendingWriteId`, updates journal.
  2. Snapshots `{ ...draft }`, sets `draft.pendingWriteId = snapshot.operationId`, **writes journal BEFORE dispatching SQLite write** (critical crash-safety rule so lineage survives crash mid-write!).
  3. Calls `write_quick_note(id, native.revision, title, content, snapshot.operationId)`.
  4. Handles result:
     - `Stale { current }` → `blocked = "conflict"`, `native = current`.
     - `NotFound` → `blocked = "missing"`.
     - `Saved { note }` → `native = note`. If `draft.operationId == snapshot.operationId` (no edits arrived during I/O): `dirty = false`, `clearRecord()`. Else: `draft.baseRevision = native.revision`, `draft.pendingWriteId = null`, `record()`, and `.finally()` reschedules next `200 ms` commit.
  5. Failed writes set `issue` and **do not** auto-retry in an infinite loop (wait for explicit retry / edit / flush).
- **Safe-Close Flush (`flush()` & `close()`):**
  - `flush()` cancels the 200 ms timer and loops `while dirty || inFlight { if !await commit() return false; }`, returning `!blocked`.
  - `close()` executes `do { if !await flush() return false; } while dirty || inFlight;` to prevent a queued input microtask from slipping in before setting `disposed = true`.
- **Explicit Conflict / Orphan Recovery Actions (in `createQuickNotesWorkspace`):**
  - `keepDraft()` → `session.rebaseAfterReview(reviewed.note)` (rebases to *exact* reviewed revision, keeping CAS protection against newer concurrent writes) → `flushActive()`.
  - `useSavedAfterReview()` → reads current native note, calls `session.discardAfterReview()` (deletes journal entry), re-attaches fresh session.
  - `saveOrphanAsNew()` → when native note was deleted, creates a **brand-new** note (`create_quick_note`, never reuses deleted ID), removes old journal entry, attaches new session.
  - `discardRecoveryAfterReview(entry)` → deletes journal entry, clears orphan state.
  - `prepareDelete()` / `deleteConfirmed(target)` → flushes active session, reads fresh revision, confirms deletion with `confirmed: true`, retires session (`retireDeleted`), removes all journal entries for `target.id`.

---

## 8. Complete Backend Service & Event Mapping + Windows/Linux Decoupling Blueprint

### 8.1 Complete Audit of Every Tauri Coupling in `src-tauri/src/`

Scanning the entire `src-tauri/src/` tree confirms **zero business logic depends on Tauri** — Tauri is used in only 4 narrow places:

| Coupling Category | Exact Files & Symbols | Purpose Today | Decoupled Pure-Rust Replacement |
|---|---|---|---|
| **1. `AppHandle::path().app_data_dir()`** | `collection/manager.rs` (`get_collections_dir` + 8 wrappers), `settings.rs` (`get_settings_file_path` + 4 wrappers), `link_index.rs` (`get_db_path`, `init_db`), `metadata/repository.rs` (`from_app`), `repositories/templates.rs` (`from_app`), `repositories/quick_notes.rs` (`from_app`), `repositories/adapters.rs` (`JsonCollectionRepository`, `ArchiveRepository`, `SqliteLinkRepository::from_app`, `AppSettingsRepository`, `AppFilesystemRepository`), `fs_layer/file_identity.rs` (`initialize_identity_cache*`, `detect_moved_entry*`), `application/services.rs` (`AppServices::from_app`, `app: Option<AppHandle>`) | Resolving app data path (`<app_data_dir>` and `<app_data_dir>/.collections`). | Introduce `AppPaths` struct (`app_data_dir: PathBuf`, `collections_dir()`, `settings_file()`, `fonts_dir()`, `templates_db()`, `quick_notes_db()`, `metadata_db()`, `ui_state_file()`, `recovery_dir()`). Pass `&AppPaths` / `PathBuf` directly into every repository constructor (`from_paths(&AppPaths)`). |
| **2. `tauri::Emitter::emit()`** | `application/services.rs:120-131` (`collection-delta-v2`), `fs_layer/watcher.rs:240-269, 572-665` (`filesystem-changes-v2`, `entry-renamed`, `file-modified`, `entry-deleted`, `folder-changed`) | Pushing backend events to UI. | Define `pub enum BackendEvent` + `pub trait EventSink: Send + Sync` (or `Arc<dyn EventSink>` / `tokio::sync::broadcast::Sender<BackendEvent>` / `async_channel::Sender<BackendEvent>`). Inject into `AppServices` and `WatchManager::init(sink)`. |
| **3. `tauri::State<'_, T>` in signatures** | `application/services.rs:168, 991-1061` (`reconcile_collection_snapshot`, `watch_*`, `sync_collection_watches`, `initialize_identity_cache`, `detect_moved_entry`), `fs_layer/watcher.rs:667-699`, `fs_layer/file_identity.rs:68-74, 104-112` | Passing `WatchState` and `FileIdentityCache` from command handlers. | Accept `&WatchState` and `&FileIdentityCache` directly (or embed `watch: Arc<Mutex<WatchManager>>` and `identity_cache: Arc<FileIdentityCache>` directly inside `AppServices`!). `tauri::State<'_, T>` derefs to `&T` anyway, so keeping `&WatchState` / `&FileIdentityCache` is backward-compatible if Tauri wrappers stay behind a feature flag. |
| **4. Tauri Plugins & IPC Wrappers** | `lib.rs` (`tauri::Builder`, `tauri_plugin_opener`, `tauri_plugin_dialog`, `tauri_plugin_fs`), `ipc/commands/*.rs` (57 `#[tauri::command]` handlers), `ipc/generated.rs`, `ipc/commands/settings.rs` (`load_settings_checked` & `recover_settings` bypassing `SettingsRepository`) | WebView IPC bridge, OS file/message dialogs, external URL opener. | 1. Add `load_checked(&self) -> Result<Settings, String>` and `recover(&self, settings: Settings) -> Result<Option<String>, String>` to `SettingsRepository` so `AppServices` owns 100% of settings operations.<br>2. Gate all `tauri` / `ipc::commands` code behind a Cargo feature (e.g., `tauri-runtime`, disabled by default in GPUI crate, or extract pure-Rust core into a workspace crate `collectives-core`).<br>3. Replace plugins with native Rust crates (Section 8.4). |

*(Note: `src-tauri/src/fs_layer/watcher.rs:707` also contains a Windows `#[link(name = "resource", kind = "static")]` workaround exclusively because Tauri's UI crate pulled in common-controls v6; removing Tauri from the core crate eliminates that workaround too.)*

---

### 8.2 Complete IPC Command → Direct Rust Service Mapping (All 57 Commands)

Every command in `contracts/ipc.v1.json` (`39` core + `18` metadata/template/quick-note = **57 commands**) maps directly to a Rust `AppServices` method (all blocking disk/SQLite calls run on GPUI `background_executor()` / `tokio::task::spawn_blocking`):

#### Collections & Metadata (19 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `get_collections` | `()` | `Result<Vec<Collection>, String>` | `services::get_collections(&svc)` |
| `create_collection` | `(name)` | `Result<Collection, String>` | `services::create_collection(&svc, name)` |
| `update_collection` | `(collection)` | `Result<(), String>` | `services::update_collection(&svc, collection)` |
| `delete_collection` | `(id)` | `Result<(), String>` | `services::delete_collection(&svc, id)` |
| `add_entry` | `(collection_id, parent_path, entry)` | `Result<(), String>` | `services::add_entry(&svc, ...)` |
| `remove_entry` | `(collection_id, entry_id)` | `Result<Entry, String>` | `services::remove_entry(&svc, ...)` |
| `delete_group_and_promote` | `(collection_id, group_id)` | `Result<(), String>` | `services::delete_group_and_promote(&svc, ...)` |
| `move_entry` | `(collection_id, entry_id, new_parent_path, new_index)` | `Result<(), String>` | `services::move_entry(&svc, ...)` |
| `create_group` | `(collection_id, name, parent_path)` | `Result<Entry, String>` | `services::create_group(&svc, ...)` |
| `rename_group` | `(collection_id, group_id, new_name)` | `Result<(), String>` | `services::rename_group(&svc, ...)` |
| `add_file_entries` | `(collection_id, paths)` | `Result<Vec<Entry>, String>` | `services::add_file_entries(&svc, ...)` |
| `add_folder_ref` | `(collection_id, path)` | `Result<Entry, String>` | `services::add_folder_ref(&svc, ...)` |
| `validate_entries` | `(collection_id)` | `Result<Vec<BrokenEntry>, String>` | `services::validate_entries(&svc, collection_id).await` |
| `apply_collection_mutation_v2` | `(request: MutationRequest)` | `Result<MutationResult, SafetyError>` | `services::apply_collection_mutation_v2(&svc, request)` |
| `migration_status` | `()` | `Result<MigrationStatus, SafetyError>` | `services::migration_status(&svc)` |
| `migration_retry` | `()` | `Result<MigrationStatus, SafetyError>` | `services::migration_retry(&svc)` |
| `reconcile_collection_snapshot` | `(collection_id, specs)` | `Result<MetadataSnapshot, SafetyError>` | `services::reconcile_collection_snapshot(&svc, &watch, ...)` |
| `initialize_identity_cache` | `(collection_id)` | `Result<(), String>` | `services::initialize_identity_cache(&svc, &id_cache, ...)` |
| `detect_moved_entry` | `(collection_id, entry_id, old_path)` | `Result<Option<String>, String>` | `services::detect_moved_entry(&svc, &id_cache, ...)` |

#### Documents (4 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `read_file` | `(path)` | `Result<FileSnapshot, SafetyError>` | `services::read_file(&svc, path)` |
| `read_folderref_snapshot` | `(root_path, child_path)` | `Result<FileSnapshot, SafetyError>` | `services::read_folderref_snapshot(&svc, root_path, child_path)` |
| `write_file` | `(path, content, precondition)` | `Result<DocumentWriteReceipt, SafetyError>` | `services::write_file(&svc, path, content, precondition)` |
| `create_file` | `(path, content)` | `Result<DocumentWriteReceipt, SafetyError>` | `services::create_file(&svc, path, content)` |

#### Links & Search (3 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `resolve_wikilink` | `(collection_id, note_name, source_path)` | `Result<Vec<NoteLinkCandidate>, String>` | `services::resolve_wikilink(&svc, ...)` (offload to worker thread) |
| `search_link_index` | `(collection_id, query, limit)` | `Result<Vec<ResolveCandidate>, String>` | `services::search_link_index(&svc, ...)` |
| `search_note_content` | `(collection_id, query, offset, limit)` | `Result<ContentSearchPage, String>` | `services::search_note_content(&svc, ...)` (offload to worker thread) |

#### Filesystem & Watcher (7 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `read_folder_children` | `(path)` | `Result<Vec<FsEntry>, String>` | `services::read_folder_children(&svc, path)` |
| `watch_entry` | `(path, entry_id)` | `Result<(), String>` | `services::watch_entry(&svc, &watch, path, entry_id)` |
| `unwatch_entry` | `(path)` | `Result<(), String>` | `services::unwatch_entry(&svc, &watch, path)` |
| `watch_folder` | `(path, entry_id)` | `Result<(), String>` | `services::watch_folder(&svc, &watch, path, entry_id)` |
| `unwatch_folder` | `(path)` | `Result<(), String>` | `services::unwatch_folder(&svc, &watch, path)` |
| `clear_watches` | `()` | `Result<(), String>` | `services::clear_watches(&svc, &watch)` |
| `sync_collection_watches` | `(collection_id, specs)` | `Result<WatchCursor, String>` | `services::sync_collection_watches(&svc, &watch, ...)` |

#### Archive (5 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `import_folder` | `(path, name)` | `Result<Collection, String>` | `services::import_folder(&svc, path, name)` |
| `export_collection_to_folder` | `(collection_id, dest_path)` | `Result<(), SafetyError>` | `services::export_collection_to_folder(&svc, ...)` |
| `export_collection_to_zip` | `(collection_id, dest_zip_path)` | `Result<(), SafetyError>` | `services::export_collection_to_zip(&svc, ...)` |
| `check_zip_conflicts` | `(zip_path, dest_folder)` | `Result<Vec<ZipConflict>, SafetyError>` | `services::check_zip_conflicts(&svc, ...)` |
| `import_zip` | `(zip_path, dest_folder, resolutions)` | `Result<Collection, SafetyError>` | `services::import_zip(&svc, ...)` |

#### Settings, Fonts, Themes & Custom Templates (14 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `load_settings` | `()` | `Result<Settings, String>` | `services::load_settings_checked(&svc)` *(new method delegating to `settings.load_checked()`)* |
| `save_settings` | `(settings, recovery_confirmed)` | `Result<Option<String>, String>` | If `recovery_confirmed`: `services::recover_settings(&svc, settings)`; else `services::save_settings(&svc, settings)` |
| `import_font` | `(source_path, family, weight, style, font_data_base64?, preferred_file_name?)` | `Result<CustomFont, String>` | `services::import_font_base64` (if base64 present) else `services::import_font` |
| `delete_font` | `(file_name)` | `Result<(), String>` | `services::delete_font(&svc, file_name)` |
| `get_fonts_dir` | `()` | `Result<String, String>` | `services::get_fonts_dir(&svc)` |
| `export_theme` | `(settings, dest_path)` | `Result<(), String>` | `services::export_theme(&svc, settings, dest_path)` |
| `import_theme` | `(theme_path)` | `Result<ImportedTheme, String>` | `services::import_theme(&svc, theme_path)` |
| `list_custom_templates` | `()` | `Result<Vec<CustomTemplate>, String>` | `services::list_custom_templates(&svc)` |
| `create_custom_template` | `(name, content)` | `Result<CreateTemplateResult, String>` | `services::create_custom_template(&svc, name, content)` |
| `update_custom_template` | `(id, expected_revision, content)` | `Result<WriteTemplateResult, String>` | `services::update_custom_template(&svc, ...)` |
| `overwrite_custom_template` | `(target_id, expected_revision, content, confirmed)` | `Result<WriteTemplateResult, String>` | `services::overwrite_custom_template(&svc, ...)` |
| `rename_custom_template` | `(id, expected_revision, new_name)` | `Result<RenameTemplateResult, String>` | `services::rename_custom_template(&svc, ...)` |
| `replace_custom_template_from_rename` | `(source_id, expected_source_rev, target_id, expected_target_rev, confirmed_name, confirmed)` | `Result<ReplaceTemplateResult, String>` | `services::replace_custom_template_from_rename(&svc, ...)` |
| `delete_custom_template` | `(id, expected_revision, confirmed)` | `Result<DeleteTemplateResult, String>` | `services::delete_custom_template(&svc, ...)` |

#### Quick Notes (5 Commands)
| IPC Command | Args | Return Type | Direct Rust Target |
|---|---|---|---|
| `list_quick_notes` | `()` | `Result<Vec<QuickNoteSummary>, String>` | `svc.quick_notes.list()` (on blocking worker) |
| `read_quick_note` | `(id)` | `Result<Option<QuickNote>, String>` | `svc.quick_notes.read(&id)` |
| `create_quick_note` | `(title, content)` | `Result<QuickNote, String>` | `svc.quick_notes.create(title, content)` |
| `write_quick_note` | `(id, expected_revision, title, content, write_id)` | `Result<WriteQuickNoteResult, String>` | `svc.quick_notes.write(...)` |
| `delete_quick_note` | `(id, expected_revision, confirmed)` | `Result<DeleteQuickNoteResult, String>` | `svc.quick_notes.delete(...)` |

---

### 8.3 Backend Event → Rust Channel/Sink Mapping (All 6 Events)

Replace `tauri::Emitter` with a typed `BackendEvent` enum delivered over a multi-subscriber channel (e.g., `async_broadcast` / `tokio::sync::broadcast` or an `EventSink` trait dispatching to GPUI foreground tasks via `cx.spawn`):

```rust
#[derive(Debug, Clone)]
pub enum BackendEvent {
    EntryRenamed(RenameEventPayload),          // "entry-renamed"
    FileModified(FileEventPayload),            // "file-modified"
    EntryDeleted(FileEventPayload),            // "entry-deleted"
    FolderChanged(FolderEventPayload),         // "folder-changed"
    FilesystemChangesV2(FilesystemChangesV2),  // "filesystem-changes-v2"
    CollectionDeltaV2(CollectionDeltaV2),      // "collection-delta-v2"
}

pub trait EventSink: Send + Sync {
    fn emit(&self, event: BackendEvent) -> Result<(), String>;
}
```

| Event Name | Emitter | Subscribers in GPUI | Action on Receipt |
|---|---|---|---|
| `entry-deleted` | `WatchManager` | `CollectionsModel` | Append `BrokenEntry` if not already tracked. |
| `entry-renamed` | `WatchManager` | `CollectionsModel` → `DocumentSession` | `applyMetadataContinuity([{ entryId, kind: "updated", entry: { path: newPath } }])`. |
| `file-modified` | `WatchManager` | *(Legacy; superseded by `filesystem-changes-v2`)* | Retained in `BackendEvent` for parity/tests; main handler uses `filesystem-changes-v2`. |
| `folder-changed` | `WatchManager` | Expanded `FolderRefNode` views | Enqueue coalesced `read_folder_children` reload. |
| `filesystem-changes-v2` | `WatchManager` | `CollectionsModel` + `FolderRefNode` views + `FolderRefReadiness` | Cursor validation → snapshot reconcile on gap/overflow → `invalidateNoteLinkCache` → `editorStore.handleFilesystemChange` (+ auto-reload if clean) → FolderRef reload + auto-retry broken retryable child. |
| `collection-delta-v2` | `AppServices::apply_collection_mutation_v2` | `CollectionsModel` | Revision check → incremental `applyCollectionDelta` (or snapshot reconcile on gap) → `invalidateNoteLinkCache` → `editorStore.applyMetadataContinuity` → `watchActiveCollection`. |

---

### 8.4 Cross-Platform Windows & Linux Decoupling Blueprint

#### 1. App Data Directory Resolution (`AppPaths`, Identifier: `com.collection.note`)
To stay 100% data-compatible with existing Tauri `app.path().app_data_dir()` installs (`tauri.conf.json` `"identifier": "com.collection.note"`):

- **Windows:**
  - Use `directories::BaseDirs::new()` or `dirs::data_dir()` (which queries `FOLDERID_RoamingAppData` = `%APPDATA%`), joined with `"com.collection.note"` → `%APPDATA%\com.collection.note`.
  - Fallback if env-based: `std::env::var_os("APPDATA")`.
- **Linux:**
  - Respect XDG Base Directory spec: `$XDG_DATA_HOME/com.collection.note` if `XDG_DATA_HOME` is non-empty and absolute, else `$HOME/.local/share/com.collection.note` (exact match with `dirs::data_dir()` and Tauri v2's `app_data_dir()` on Linux!).
- **Directory Layout inside `<app_data_dir>`:**
  - `.collections/` (JSON manifests, `.transactions/`, `metadata-v1.sqlite`)
  - `settings.json`
  - `fonts/`
  - `custom-templates.sqlite`
  - `quick-notes.sqlite`
  - `startup-theme.json` *(new GPUI startup theme cache)*
  - `ui-state.json` *(new GPUI persisted UI prefs)*
  - `recovery/editor-drafts.json` *(new GPUI editor recovery drafts)*
  - `recovery/quick-notes/<uuid>.json` *(new GPUI 32-entry quick-note recovery journal)*

#### 2. Platform Dialogs (`@tauri-apps/plugin-dialog` → `rfd` / GPUI Native Dialogs)
- Replace `src/platform/dialogs.ts` (`pickFiles`, `pickDirectory`, `pickZipFile`, `saveZipDialog`, `pickThemeFile`, `saveThemeDialog`, `saveDocumentDialog`, `pickFontFile`, `ask`, `message`):
  - **File/Folder Pickers & Save Dialogs:** `rfd::AsyncFileDialog` (uses Win32 COM IFileDialog on Windows; XDG Desktop Portal / GTK3 on Linux) — or GPUI's `cx.prompt_for_paths` / `cx.prompt_for_new_path` backed by native OS pickers. Always run off the UI thread so GPUI never stalls.
  - **Confirm / Alert (`ask`, `message`):** GPUI in-app modal dialogs (consistent with theme + keyboard navigation) or `rfd::AsyncMessageDialog` fallback for fatal pre-window errors.
  - Preserve exact filter presets:
    - Files: `All files (*)` + `Common text files (FILE_PICKER_EXTENSIONS)`
    - ZIP: `ZIP Archives (zip)`, default save name `"collection.zip"`
    - Theme: `Theme Files (json)`, default save name `"theme.json"`
    - Fonts: `Font Files (ttf, otf, woff, woff2)`

#### 3. External URL / File Opener (`tauri-plugin-opener` → `open` crate)
- Use `open::that_detached(target)` (ShellExecuteW on Windows; `xdg-open` on Linux) for opening external hyperlinks or revealing files/folders on disk.

#### 4. Asset & Font Loading (`convertFileSrc` → Direct `std::fs` + GPUI)
- No `asset://` protocol or CSP needed in GPUI:
  - Custom fonts in `<app_data_dir>/fonts/` are read as `Vec<u8>` directly via `std::fs::read` and registered with `cx.text_system().add_fonts(vec![Cow::Owned(bytes)])`.
  - Local images referenced in Markdown render directly from filesystem paths via GPUI `img(PathBuf)`.

#### 5. Multi-Window Support (`WebviewWindow` → GPUI `cx.open_window`)
- **Main Window:** borderless/custom titlebar (`WindowOptions { titlebar: Some(TitlebarOptions { appears_transparent: true, .. }), .. }`), initial 800×600+ with close-request interception via `window.on_window_should_close`.
- **Quick Notes Companion Window:**
  - Single-instance lookup by stored `Option<WindowHandle<QuickNotesView>>` (if open: unminimize/activate/focus).
  - Geometry calculation ported from `src/platform/quickNotesWindow.ts`:
    - Restore `quickNotesPosition` if within any connected display's work area; else center on current display.
    - `width = clamp(avail_w / 4.0, 280.0, avail_w - 32.0)`, `height = clamp(avail_h / 2.0, 260.0, avail_h - 64.0)`.
    - Clamp restored `(x, y)` with `8 px` margin inside monitor work area.
  - Always-on-top (`WindowKind::PopUp` or platform topmost flag on Win32 `HWND_TOPMOST` / Linux X11 `_NET_WM_STATE_ABOVE`; gracefully report error and revert toggle if Wayland compositor forbids topmost).

#### 6. Windows vs. Linux Filesystem Subtleties to Preserve
- **Document replacement (`repositories/documents.rs`):** Already cleanly split with `#[cfg(windows)]` (`ReplaceFileW` + backup verification/rollback) and `#[cfg(not(windows))]` (`std::fs::rename` + parent dir `sync_all`). Both platforms work out-of-the-box.
- **Symlink / Reparse detection (`documents.rs`, `fs_ops.rs`):** Already uses `#[cfg(windows)]` (`file_attributes() & 0x400`) and `#[cfg(not(windows))]` (`is_symlink()`).
- **Path normalization & comparison:**
  - Backend stores forward-slash paths (`normalize_path` replaces `\` → `/`).
  - On Windows, path identity comparison is case-insensitive (`.to_lowercase()`).
  - On Linux, filesystems are case-sensitive: audit `isSameTabPath`, `normalizeFolderRefPath`, `makeRecoveryDraftId`, and `App.tsx` path matching to avoid false collisions when two files differ only by case on Linux (`#[cfg(windows)]` case-fold vs exact match on `#[cfg(unix)]`).
- **`file-id` crate:** Supports both Windows (`GetFileInformationByHandle` volume serial + file index) and Linux (`stat` `(dev, ino)`), so `FileIdentityCache` and move detection work on both platforms.
- **Linux `notify` inotify watch limits:** Expanding very large FolderRef trees recursively can hit `fs.inotify.max_user_watches`; ensure `WatchManager` surfaces `notify` watch errors cleanly without crashing or poisoning the mutex.
