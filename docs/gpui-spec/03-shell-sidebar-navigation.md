# 03 — Shell, Sidebar & Navigation GPUI Specification

> **Source audit scope:** SolidJS/Tauri frontend on branch `GPUI` (Windows & Linux target).
> **Reference files audited:**
> - `src/components/shell/`: `WindowFrame.tsx`, `WindowFrame.css`, `AppShell.tsx`, `AppShell.css`, `WorkspaceHeader.tsx`, `WorkspaceHome.tsx`, `EmptyWorkspace.tsx`, `ActivityStatus.tsx`, `appShell.test.tsx`
> - `src/components/sidebar/`: `Sidebar.tsx`, `Sidebar.css`, `CollectionPicker.tsx`, `CollectionItem.tsx`, `CollectionList.tsx`, `Sidebar.a11y.test.tsx`
> - `src/components/tree/`: `TreeNode.tsx`, `FileNode.tsx`, `GroupNode.tsx`, `FolderRefNode.tsx`, `FolderRefChildRow.tsx`, `Tree.css`, `treeAccessibility.ts`, `FolderRefSelection.test.tsx`
> - `src/components/editor/`: `EditorToolbar.tsx`, `Editor.tsx` (reference panel & outline/backlinks), `Editor.css`
> - `src/features/editor/editorTabs.ts`
> - `src/components/common/`: `FileTypeIcon.tsx`, `FileTypeIcon.css`, `Icon.tsx`, `ContextMenu.tsx`, `ToolbarMenu.tsx`, `Common.css`, `FolderRefReadinessNotice.tsx`, `MoveTargetRadioGroup.tsx`
> - `src/shared/fileTypePresentation.ts`, `src/shared/fileCapabilities.generated.ts`
> - `src/assets/logo.svg`, `src/assets/file-types/vscode-seti.json`, `src/assets/file-types/seti.woff`
> - `src/styles/variables.css`, `src/styles/design-tokens.css`, `src/styles/workspace-polish.css`, `src/App.css`, `src/App.tsx`, `src/stores/ui.ts`, `src/lib/themeEngine.ts`, `src/workflows/AppLifecycleWorkflow.ts`

---

## Color & Theme Token Baseline

GPUI theme struct should mirror `src/styles/variables.css` and `src/styles/design-tokens.css`.

| Token | Dark Default | Light Default |
|---|---|---|
| `--bg-primary` (canvas) | `#191816` | `#fbfaf8` |
| `--bg-secondary` (surface / chrome) | `#22201e` | `#f4f1ea` |
| `--bg-active` | `#2d2b27` | `#eae6db` |
| `--bg-hover` | `rgba(255,255,255,0.05)` | `rgba(0,0,0,0.04)` |
| `--bg-modal` | `rgba(25,24,22,0.95)` | `rgba(251,250,248,0.95)` |
| `--color-text-primary` | `#e6e3dd` | `#191919` |
| `--color-text-secondary` / `--color-text-muted` | `#a39f96` | `#706b64` |
| `--color-accent` | `#e57e54` | `#c44e24` |
| `--color-accent-hover` | `#ee9570` | `#b8441e` |
| `--color-accent-bg` / subtle | `rgba(229,126,84,0.12)` | `rgba(217,98,54,0.08)` |
| `--color-on-accent` | `#191816` | `#ffffff` |
| `--color-border` | `#33312e` | `#e6e2d8` |
| `--color-border-hover` | `#484541` | `#d2cdc0` |
| `--color-border-subtle` | `rgba(255,255,255,0.02)` | `rgba(0,0,0,0.03)` |
| `--color-arrow-hover-bg` | `rgba(255,255,255,0.06)` | `rgba(0,0,0,0.05)` |
| `--color-danger` | `#e8654c` | `#b8441e` |
| `--color-danger-bg` | `rgba(232,101,76,0.12)` | `rgba(207,75,48,0.08)` |
| `--color-warning` | `#e0ac2b` | `#8a5a00` |
| `--color-warning-bg` | `rgba(224,172,43,0.12)` | `rgba(194,136,0,0.08)` |
| `--color-success` | `#5bb37d` | `#2d6f4b` |
| Window close hover | `#c42b1c` (fg `#ffffff`) | `#c42b1c` (fg `#ffffff`) |
| Radius tokens | `sm: 5px`, `md: 8px`, `lg: 12px` | same |
| Island outer background | `mix(canvas 86%, black)` | `mix(surface 70%, canvas)` |
| Island gap (`--island-gap`) | `12px` (`8px` when viewport ≤ `900px`) | same |

---

## 1. WindowFrame & Unified 40px Topbar

### 1.1 Outer Window Frame (`WindowFrame.tsx` / `WindowFrame.css`)
- **Custom frameless window** (`data-window-frame="custom"`):
  - Full viewport flex column, `overflow: hidden`.
  - Outer border: `1px solid --color-border`.
  - Corner radius: `8px` when restored, `0px` when maximized (`is-maximized`).
  - **Linux/Windows note:** On GPUI, configure `TitlebarOptions` with `appears_transparent: true` / custom client-side titlebar decorations. On Windows, implement `WindowControlArea` (`Min`, `Max`, `Close`, `Drag`) or explicit custom button handlers calling `window.minimize_window()`, `window.zoom_window()`, `window.remove_window()`.
- **Overlay offset under custom titlebar:**
  - Modal overlay top offset: `41px` (`40px` bar + `1px` border).
  - Global toast notice (`app-notice`) top offset: `54px`.

### 1.2 Unified Topbar Dimensions & Zones
- **Height:** Fixed `40px` (`--window-titlebar-height: 40px`), `flex: 0 0 40px`.
- **Background:** `--bg-secondary`, bottom border `1px solid --color-border`, foreground `--color-text-secondary`, `user-select: none`.
- **Horizontal flex layout (`align-items: stretch`):**
  1. **Left Zone (`window-titlebar-left-zone`):**
     - Width: `flex: 0 0 calc(--sidebar-width + 24px)`, `min-width: 76px`.
       - Purpose: Aligns the start of the tab strip with the left edge of the editor island (`sidebar-width` + `12px` left island padding + `12px` island gap = `sidebar-width + 24px`).
       - Responsive (viewport ≤ `760px`): shrinks to `flex: 0 0 auto`.
     - Contains `leftSlot` (`padding-left: 8px`, `gap: 3px`, `align-items: center`) followed by a `window-drag-spacer` (`flex: 1 1 24px`, `min-width: 16px`).
     - **Controls in `leftSlot` (`src/App.tsx`):**
       - **Left Sidebar Toggle:** `panel-left` icon (`15px`), `28×28px`, tooltip `"Collapse sidebar"` / `"Expand sidebar"`. Calls `uiStore.toggleSidebar()`.
       - **Refresh Render (conditional):** Visible only when `isRenderMode()` is true (active file is markdown in non-`edit-source` mode, OR file is in HTML preview mode). Custom circular arrow SVG (`14×14px`, `stroke-width: 2`, `<path d="M21 12a9 9 0 1 1-2.64-6.36" /><polyline points="21 3 21 9 15 9" />`), tooltip `"Refresh render"`. Triggers render refresh and spins 360° over `380ms` (`360ms ease-out` CSS animation; suppressed when reduced-motion is preferred).
  2. **Center Zone (`window-titlebar-center` — Open-File Tab Strip):**
     - `flex: 0 1 auto`, `min-width: 0`.
     - `max-width: max(180px, calc(100vw - --sidebar-width - 320px))`.
     - Responsive (viewport ≤ `760px`): `max-width: calc(100vw - 290px)`, `padding-left: 6px`.
     - Mounted only when `openFilePath || activeCollectionTabs.length > 0`.
     - **No topbar logo or app title** when `centerSlot` is present (in the legacy `WindowFrame`, title text renders inside `window-drag-region` only when `!centerSlot && title`; in GPUI, keep the unified topbar free of logo/title when workspace tabs are active, and consider omitting title completely in workspace mode as requested).
  3. **Drag Region (`window-drag-region`):**
     - `flex: 1 1 24px`, `min-width: 16px`, `padding: 0 6px`.
     - Left `mousedown`: double-click (`detail === 2`) toggles maximize/restore; single-click starts window drag (`startDragging`).
     - Action slots (`leftSlot`, `centerSlot`, `rightSlot`) stop propagation of `mousedown` and `dblclick` so clicking buttons/tabs never drags or maximizes the window.
  4. **Right Zone (`window-titlebar-right-actions`):**
     - `padding-right: 4px`, `gap: 3px`, `flex: 0 0 auto`.
     - **Controls in `rightSlot` (`src/App.tsx`):**
       - **Format button (conditional):** Visible only when `canFormatTopbarDocument()` (`fileKind === "text-source"`, not read-only, not HTML preview, and language supports formatting). Text pill button (`"Format"` / `"Formatting…"` while pending), `height: 28px`, `padding: 5px 8px`, `font-size: 12px`, `border-radius: 6px`.
       - **Quick Notes launch:** `edit` icon (`15px`), `28×28px`, tooltip `"Quick Notes"`, opens separate Quick Notes companion window.
       - **Outline / Right Sidebar toggle (conditional):** Visible only when `fileKind === "markdown"`. `panel-right` icon (`15px`), `28×28px`, tooltip `"Outline and backlinks"`. Active/expanded state uses `--color-accent` foreground and `color-mix(--color-accent 14%, transparent)` background.
       - **Settings:** `settings` icon (`15px`), `28×28px`, tooltip `"Settings"`. Opens Settings panel (or Settings recovery dialog if `settingsLoadIssue` is non-null).
     - Followed by **Separator** (`window-titlebar-sep`): `width: 1px`, `height: 16px`, `margin: 0 4px 0 2px`, `--color-border`, `opacity: 0.7`.
  5. **Window Controls (`window-controls`):**
     - Three buttons, each `width: 44px`, full `40px` bar height, `border: 0`, `background: transparent`, `color: --color-text-primary`, `12×12px` single-stroke (`stroke-width: 1`) icons:
       - **Minimize:** `<path d="M1 6h10" />` — hover `--bg-hover`.
       - **Maximize / Restore:**
         - Restored: `<rect x="1.5" y="1.5" width="9" height="9" />`
         - Maximized: `<path d="M4 1.5h6.5V8M1.5 4h6.5v6.5H1.5z" />`
         - Hover `--bg-hover`.
       - **Close:** `<path d="m2 2 8 8m0-8-8 8" />` — hover `#c42b1c` with `#ffffff` icon.
     - On Windows/Linux GPUI: tag window control areas appropriately so Aero Snap / double-click / native maximize menu work on Windows 11.

### 1.3 Unified Topbar Icon Button Metrics
- Size: `28×28px` (`min-width: 28px`), `border-radius: 6px`, `padding: 0`, `border: 0`.
- Default: `transparent` bg, `--color-text-secondary` fg.
- Hover: `--bg-hover` bg, `--color-text-primary` fg (`140ms ease`).
- Active / expanded (`aria-expanded="true"` or `.is-active`): `--color-accent` fg, `color-mix(--color-accent 14%, transparent)` bg.

### 1.4 Open-File Tab Strip (`EditorToolbar.tsx` & `editorTabs.ts`)

#### State Model (`editorTabs.ts`)
- Stored **per collection**: `tabsByCollection: Record<string, EditorTab[]>`.
- `EditorTab`: `{ entryId: string, path: string, label: string }`.
- Path comparison (`normalizeTabPath`): `path.replace(/\\/g, "/").toLowerCase()` (handles Windows case-insensitivity and mixed slashes).
- Label (`tabLabelForPath`): basename with trailing `.md` stripped case-insensitively (`/\.(md)$/i`). Non-`.md` files keep their extension.
- `displayTabs`: if `activePath` is set and not yet in the collection's tab list, append a synthetic transient tab `{ entryId: active, path: active, label: tabLabelForPath(active) }` immediately so there is no flicker before the effect calls `ensureTab`.
- `ensureTab(collectionId, entryId, path)`: deduplicates by normalized path; updates in-place if `entryId`, `path`, or `label` changed; otherwise appends to the end.
- `getNextTabAfterClose(collectionId, path)`: returns the **right neighbor** (`index + 1`) first; if closing the rightmost tab, returns the **left neighbor** (`index - 1`); if closing the last tab, returns `null`.
- Close flow (`App.tsx` `handleCloseTab`):
  - If closing an **inactive** tab: remove immediately from tab list (no save check needed since only one active editor session exists in the current app).
  - If closing the **active** tab and a `nextTab` exists: attempt to switch to `nextTab` first (which flushes/saves the closing document); remove the closed tab **only if** the switch succeeded and `openFilePath` changed.
  - If closing the **active** tab and it is the **only** tab: call `closeEditorForTransition()` (save/flush); remove tab only on success.
- `Ctrl+W` (non-shift, non-alt, non-composing, no modal open): closes the active tab via `handleCloseActiveTab()`.

#### Visual Layout & Behavior
- Container (`editor-tabs-strip`): horizontal flex, `gap: 4px`, `height: 100%`, `align-items: center`, `overflow-x: auto`, `overflow-y: hidden`, hidden scrollbar (`scrollbar-width: none`).
- **Vertical mouse wheel scrolling:** When `|deltaY| > |deltaX|`, prevent default vertical scroll and add `deltaY` to horizontal `scrollLeft`.
- **Auto-reveal active tab:** Whenever `activePath` changes, scroll the active tab into view horizontally (`inline: 'nearest'`).
- **Fixed equal tab width (non-shrinking):**
  - Controlled by `--tab-width` setting (`Settings.tabWidth`), clamped to **`100px..280px`**, default **`160px`**.
  - `flex: 0 0 var(--tab-width)`, exact `width` / `min-width` / `max-width` all equal to `--tab-width` so tabs never compress when many files are open.
- **Individual Tab (`editor-tab`):**
  - Height: `28px`.
  - Padding: `0 6px 0 10px`, `gap: 6px`.
  - Border radius: `7px`, border `1px solid transparent`.
  - Tooltip: full absolute `tab.path`.
  - Inactive: `transparent` bg, `--color-text-secondary` fg, `font-weight: 500`, `font-size: 12px`.
  - Hover: `--bg-hover` bg, `--color-text-primary` fg.
  - Active: `--bg-primary` bg, `--color-text-primary` fg, `border-color: --color-border`, `--shadow-sm`, `font-weight: 600`.
  - **Contents left-to-right:**
    1. **12px `FileTypeIcon`** (`size: 12`, non-shrinking, `aria-hidden`).
    2. **Title label**: `min-width: 0`, `overflow: hidden`, `text-overflow: ellipsis`, `white-space: nowrap`, `gap: 6px` (note: `Editor.css` sets `gap: 8px`, overridden to `6px` by `workspace-polish.css`).
    3. **Unsaved dirty / attention dot** (shown only on the active tab when `isDirty || isSaving || error || conflictKind`):
       - `6×6px` circle (`border-radius: 50%`, `flex: none`).
       - Default (`isDirty` or `isSaving`): `--color-accent`. Tooltip: `"Unsaved changes"` or `"Saving"`.
       - Attention (`error` or `conflictKind`): `--color-danger`. Tooltip: `"Save needs attention"`.
    4. **Read-only badge** (shown only on the active tab when `isReadOnly`): `"Read only"`, `font-size: 10px`, `padding: 2px 6px`, `border-radius: 4px`, `--color-warning-bg` bg, `--color-warning` fg, `1px solid --color-warning`.
    5. **Close `×` button** (`editor-tab-close`): `18×18px`, `border-radius: 4px`, `close` icon (`12px`), `--color-text-muted`.
       - Opacity `0` when inactive & idle; `0.8` when tab is active, hovered, or focused; `1.0` with `--bg-hover` bg and `--color-text-primary` fg when hovered directly.
       - Tooltip: `"Close <label> (Ctrl+W)"`.
       - Stops click propagation so closing never activates the tab first.
  - **Middle-click (`auxclick` button 1):** `preventDefault()` and closes the clicked tab directly.
  - **Left-click:** activates the tab (no-op if already active).

---

## 2. AppShell & Workspace Surfaces

### 2.1 Island Layout (`AppShell.tsx` / `AppShell.css` / `workspace-polish.css`)
- Root fills remaining window height below the 40px topbar.
- **Padding & Gap:** `--island-gap: 12px` (`8px` when viewport ≤ `900px`).
- **Two primary sibling islands:**
  1. **Left Sidebar Slot (`app-shell-sidebar-slot`):**
     - Width: `--sidebar-width` (default `280px`, persisted, clamped `180px..480px`, capped at `min(480px, 48vw)` and `calc(100vw - 24px)`).
     - Sidebar card: `border: 1px solid --island-surface-edge`, `border-radius: 10px`, `--island-shadow`.
     - Width/margin transition: `220ms ease` (disabled while actively resizing or under reduced motion).
     - Transform/opacity transition: `transform 220ms cubic-bezier(0.22, 1, 0.36, 1), opacity 180ms ease`.
  2. **Main Workspace Island (`app-shell-main`):**
     - `flex: 1`, `min-width: 0`, `min-height: 0`, vertical flex column.
     - Body container (`app-shell-body`): `border: 1px solid --island-edge`, `border-radius: 10px`, `background: --ds-canvas`, `--island-shadow`, `overflow: hidden`.

### 2.2 Left Sidebar Collapse & Hover-Reveal Edge Trigger
- Enabled when `sidebarCollapsed && sidebarHoverEnabled` (`settings.sidebarHoverReveal ?? true`).
- **Collapsed resting state:**
  - Slot collapses to `width: 0`, `margin-right: -12px` (cancels the island flex gap so the main island expands flush to the left padding).
  - Sidebar translates off-screen: `translateX(calc(-100% - 12px))`, `opacity: 0`, `pointer-events: none`, non-interactive.
- **Edge trigger zone (`sidebar-hover-edge`):**
  - Invisible absolute strip pinned to left edge: `left: 0`, `top: 0`, `bottom: 0`, `width: 14px`, `z-index: 41`.
- **Reveal behavior:**
  - Mouse pointer enters `0 <= x <= 14` (within window height; ignored for touch pointers).
  - Clears any pending hide timer.
  - Starts a **`65ms` debounce reveal timer**; when elapsed, if still enabled and near edge, sets `peeking = true`.
  - Peeking sidebar floats over the main island with `transform: none`, `opacity: 1`, `pointer-events: auto`, elevated `--ds-shadow-lg`.
  - **HTML Preview / Embedded Surface fix:** While peeking (`is-hover-open`), disable pointer events on embedded HTML preview frames (`.editor-html-preview-frame { pointer-events: none; }`) so the overlay never loses mouse tracking to an iframe/webview. In GPUI, ensure the overlay sits at a higher stacking/hit-test layer above the editor or preview surface.
- **Auto-retraction behavior:**
  - Triggered when pointer leaves the sidebar area (`x > sidebar.right + 10` or `y < sidebar.top - 8` or `y > sidebar.bottom + 8`), leaves the window, or clicks/presses outside the sidebar.
  - Uses a **`200ms` hide timer** so brief overshoots don't flicker-close the drawer.
  - **Outside pointer-down:** Immediately cancels timers and hides the peeking sidebar.
  - **Suppression guards (keep peeking open and reschedule hide):**
    - A context menu / dropdown menu is open.
    - A modal focus scope is open.
    - Focus is inside the sidebar **and** either the user navigated via keyboard inside it or an `input` / `select` / `textarea` inside it has focus.
  - **Keyboard Escape:** Immediately sets `peeking = false` and returns focus to the topbar `"Expand sidebar"` button.
  - **Pin button in sidebar top bar:** When `isSidebarOpen` is false (peeking), the sidebar top bar shows a `panel-left` icon button (`"Pin sidebar"`) to permanently dock the sidebar open again.

### 2.3 Right Sidebar Panel (Outline & Backlinks) (`Editor.tsx` / `Editor.css`)
- Visible only for Markdown documents (`fileKind === "markdown"`), toggled via the topbar `panel-right` button (`uiStore.isReferencePanelOpen`).
- **Dimensions & Island Styling:**
  - Inside `editor-main-layout` (flex row next to editor canvas).
  - Width: `260px` (`workspace-polish.css` overrides `min(300px, 34vw)`), `min-width: 220px`, `margin: 12px`, `border: 1px solid --island-surface-edge`, `border-radius: 8px`, `background: --ds-surface`, `--island-shadow`.
  - Responsive (container/viewport ≤ `680px` / `720px`): overlays as an absolute drawer anchored top/right/bottom, `width: min(280px, 90%)`, elevated `--ds-shadow-lg`.
  - Hidden state: `width: 0`, `min-width: 0`, `margin-inline: 0`, `border-width: 0`, `opacity: 0`, `transform: translateX(16px)`, `pointer-events: none` (`220ms ease` / `opacity 180ms ease`; disabled under reduced motion).
- **Header (`editor-reference-header`):**
  - `min-height: 56px`, `padding: 16px`, bottom border `1px solid --color-border`.
  - Left: `"This note"` (`13px`, `font-weight: 600`).
  - Right: close button (`close` icon `16px`, `30×30px`, label `"Close note tools"`) — closes panel and restores focus to the topbar toggle button.
- **Segmented Tabs (`editor-reference-tabs`):**
  - `margin: 0 12px`, `padding: 3px`, `border: 1px solid --ds-border`, `border-radius: 7px`, `background: --ds-canvas`, `gap: 2px`.
  - Two equal-width (`flex: 1`) tabs, `min-height: 32px`, `font-size: 12px`: **`Outline`** and **`Backlinks`**.
  - Active tab: `background: --ds-surface`, `--ds-text-primary`.
  - Keyboard: `ArrowLeft`, `ArrowRight`, `Home`, `End` switch tabs and move focus.
- **Outline Tab (`editor-outline-list`):**
  - `padding: 12px`, `gap: 3px`, vertical scroll.
  - Populated from headings `H1`–`H6` (ATX and Setext), debounced `160ms` on document revisions, capped at **`500` headings**.
  - Strips leading `#` markers and trims title text.
  - Each row (`editor-outline-item`):
    - Full-width button, `min-height: 36px`, `padding: 8px 6px`, left indent `6px + (level - 1) * 10px`, `gap: 8px`, `border-radius: 5px`.
    - Title: `13px`, ellipsis. Right-aligned line number (`small`): `11px`, `--color-text-muted`.
    - Hover: `--bg-hover`, `--color-text-primary`.
    - Click: places cursor at heading start, scrolls heading to **center** of viewport, focuses editor.
  - Empty state: `"No headings in this note yet."` (`12px`, muted).
- **Backlinks Tab (`editor-backlinks-panel`):**
  - `padding: 12px`, `gap: 3px`, vertical scroll.
  - Refreshes automatically when panel opens on `Backlinks` tab, or when `activeCollectionId`, `openFilePath`, or `versionToken` changes.
  - Searches collection content for `[[<currentFileName>` (limit `100` results), filtering out the currently open file (case-insensitive path match). Cancels stale requests via incrementing `backlinkRequestId`.
  - Top button: `"Refresh backlinks"` / `"Searching…"` (`disabled` while loading).
  - Status/error messages: loading `"Searching this collection in the background…"`, truncation warning `"The scan reached its safety limit; refresh after narrowing the collection."`, or error in `--color-danger`.
  - Each backlink card (`editor-backlink-item`):
    - Full-width button, `padding: 12px`, `gap: 3px`, `border-radius: 5px`, vertical stack left-aligned.
    - Bold title (`displayName`, `13px`, ellipsis).
    - Path (`small`, `12px`, monospace, `--color-text-muted`, ellipsis).
    - Snippet (`span`, `12px`, `--color-text-secondary`, max 3 lines clamped).
    - Click: selects entry and opens the linking note.
  - Empty state: `"No backlinks found."`.

### 2.4 Main Workspace Body States

1. **Startup Splash (`workspace-startup-shell`):**
   - Shown while `startupProgress.blockingShell` is true and no active collection is loaded.
   - Centered column (`gap: 14px`): `logo.svg` (`40×40px`), progress bar (`148×3px`, pill, `--color-border` track, `--color-accent` fill with `140ms ease-out` width transition), status label (`12px`, muted).
2. **`EmptyWorkspace` (No active collection, startup complete):**
   - Centered flex column (`gap: 16px`, `padding: clamp(24px, 6vw, 64px)`).
   - **Collectives logo presentation:** `logo.svg` at **`43×43px`** inside a **`72×72px`** rounded container (`border-radius: 20px`, `border: 1px solid --ds-border`, `background: --ds-surface`, `margin-bottom: 8px`).
   - Eyebrow: `"A place for your ideas"` (`12px`, `font-weight: 600`, `--ds-accent`).
   - Heading: `"Welcome to Collectives"` (`clamp(24px, 3vw, 32px)`, `font-weight: 650`, `letter-spacing: -0.6px`).
   - Copy: `"Start a collection for your notes, or bring in the Markdown files you already use."` (`15px`, max-width `440px`, `--ds-text-secondary`, `line-height: 1.7`).
   - Actions row (`flex-wrap`, `gap: 12px`, `margin-top: 12px`, button `min-height: 40px`, `font-size: 13px`):
     - Primary: `plus` (`16px`) + `"New Collection"`
     - Secondary: `folder-plus` (`16px`) + `"Import Folder"`
     - Secondary: `file` (`16px`) + `"Import ZIP"`
   - Footnote: `"Your notes stay in local files that you own."` (`12px`, `--ds-text-secondary`, `margin-top: 16px`).
3. **`WorkspaceHome` (Active collection, no file & no group/folder selected):**
   - Centered container: `width: min(100%, 680px)`, `margin: auto`, `padding: 24px 12px`.
   - Eyebrow: `"Your workspace"` (`12px`, `font-weight: 600`, `--ds-accent`).
   - Heading: active `collectionName` (`clamp(24px, 3vw, 30px)`, `font-weight: 600`, `letter-spacing: -0.6px`).
   - Subtitle: `"Pick up an idea, or start a new one."` (`15px`, `--ds-text-secondary`).
   - Action row (`gap: 12px`, `margin: 20px 0 28px`, button `min-height: 38px`):
     - Primary: `plus` (`16px`) + `"New note"`
     - Secondary: `search` (`16px`) + `"Find a note"`
   - **Notes overview list** (shows first `5` `.md` notes in collection; bordered card `border: 1px solid --ds-border`, `border-radius: 10px`, `background: --ds-surface`):
     - Section heading: `folder` (`16px`) + `"Notes in this collection"` (`13px`, `font-weight: 550`, `--ds-text-secondary`).
     - Each row (`workspace-home-note`):
       - **Grid:** `12px minmax(0, 1fr) 16px`, `align-items: center`, `gap: 12px`, `min-height: 64px`, `padding: 12px 14px`, bottom border `1px solid --ds-border` (none on last row).
       - Column 1: **`12px FileTypeIcon`**.
       - Column 2: vertical stack (`gap: 4px`, `min-width: 0`) — `displayName` (`14px`, `font-weight: 550`, primary, ellipsis) + full `path` (`12px`, secondary, ellipsis).
       - Column 3: `chevron-right` (`16px`).
       - Hover / focus-visible: `--ds-surface-hover`.
       - Tooltip: full `note.path`.
   - **Empty collection fallback card:** dashed border `1px dashed --ds-border`, `border-radius: 10px`, `padding: 28px`, `file` (`24px`), `"A little space for your ideas"`, helper text.
   - Footer tip: `<kbd>Ctrl P</kbd> to find a note · <kbd>Ctrl N</kbd> to start writing` (`12px`, `<kbd>` pill `11px`, `padding: 2px 5px`, `border: 1px solid --ds-border`, `border-radius: 4px`).
   - **GPUI note on `CollectionOverview`:** Preserve the compact aligned row geometry (`12px` icon + name + path ellipsis) for both `WorkspaceHome` and any group/folder overview sections. Group/folder cards should align cleanly with the same icon column rather than mixing unaligned plain buttons.
4. **Selected Group / FolderRef Overview (`selected-entry-panel`):**
   - Shown when a `group` or `folder-ref` is selected and no file is open.
   - `padding: clamp(24px, 4vw, 48px)`, scrollable.
   - Header: `title` (`28px`, `font-weight: 650`), meta (`"Virtual group"` / `"Folder reference"` / `"Local note"`).
   - For **Group**: explanation paragraph + card `"Notes in this group (N)"` (capped at `100` nested files; render rows with `12px FileTypeIcon` + name + path ellipsis in GPUI for parity) + `"New note in this group"` button.
   - For **FolderRef**: explanation paragraph + monospace `<code>` path block + `"New note…"` button.
   - Error banner above overview when `editorStore.state.error` is non-null, with `"Clear"` button.
5. **FolderRef Readiness Notice (`FolderRefReadinessNotice.tsx`):**
   - Shown at top of workspace body when the active FolderRef child readiness record has `status === "broken"`.
   - `padding: 12px 16px`, bottom border `1px solid --ds-danger`, `background: --ds-danger-subtle`, `color: --ds-danger`, optional `"Retry"` button when `retryable`.
6. **Floating `ActivityStatus` (`ActivityStatus.tsx`):**
   - During background startup hydration (`!blockingShell && stage === "hydrating"`), rendered as a floating pill anchored bottom-left (`left: 14px`, `bottom: 14px`, `z-index: 24`, `border-radius: 999px`, `border: 1px solid --ds-border`, `background: --bg-secondary`, `min-height: 24px`, `padding: 2px 10px`, `font-size: 11px`, `pointer-events: none`).
   - Dot: `6×6px` circle (tone colors: `neutral` muted, `success` `--ds-success`, `warning` `--ds-warning`, `danger` `--ds-danger`; startup dot uses `--color-accent`).
   - Also supports optional `detail` text rendered in `--ds-text-muted`.
7. **Global Notice & WikiLink Preview Overlays (`app-notice`, `cm-wikilink-preview`):**
   - `app-notice`: fixed top-right (`top: 54px` under custom titlebar, `right: 16px`, `width: min(420px, calc(100vw - 32px))`), `warning` icon (`16px`), bold title + message, dismiss `close` button (`14px`), border `1px solid --color-danger`.
   - `cm-wikilink-preview`: floating tooltip clamped within viewport (`12px` margin), `width: min(320px, calc(100vw - 24px))`, `max-height: 232px`, header + path + preview text or `"Create target note…"` action if missing.
   - `app-shell-global-error`: top-right error card with optional expandable stack trace (`max-height: 150px`) and `"Dismiss"` button.

---

## 3. Left Sidebar, Sticky Files Bar, FileTree & Footer CollectionPicker

### 3.1 Sidebar Shell & Resize Handle (`Sidebar.tsx` / `Sidebar.css`)
- **Width bounds:** Default `280px`, min `180px`, max `480px` (also CSS `max-width: min(480px, 48vw)`). Persisted to settings/local storage.
- **Background:** `--bg-secondary`, `overflow: hidden`, `user-select: none`.
- **Resize handle (`sidebar-resizer`):**
  - Right edge, `width: 4px` (island mode; `6px` base), `top: 16px`, `height: calc(100% - 32px)`, `col-resize` cursor.
  - Hover / dragging: highlighted with `--color-accent`.
  - Keyboard resizing (when sidebar open & handle focused): `ArrowLeft` `-16px`, `ArrowRight` `+16px`, `Home` `180px`, `End` `480px`.
  - While resizing, disable width transition on the sidebar slot to avoid lag.

### 3.2 Compact Top Action Row (`sidebar-primary-actions`)
- Fixed height `40px`, `padding: 0 8px`, `gap: 4px`, bottom border `1px solid --ds-border`, horizontal flex.
- Aligns visually with the `40px` window topbar above it.
- **When a collection is active:**
  1. **`New note`** primary pill button (`flex: 1`, `height: 28px`, `border-radius: 7px`, `font-size: 12.5px`, `gap: 6px`, `padding: 0 10px`, `plus` icon `14px` + `"New note"`). Tooltip: `"New note (Ctrl+N)"`.
  2. **`Quick Open`** icon button (`28×28px`, `border-radius: 6px`, `search` icon `14px`). Tooltip: `"Find a note… (Ctrl+P)"`.
  3. **`Search in notes`** icon button (`28×28px`, `border-radius: 6px`, `file-search` icon `14px`). Tooltip: `"Search in notes (Ctrl+Shift+F)"`.
- **When NO collection is active:** displays `"Workspace"` label (`12px`, `font-weight: 600`, `--ds-text-secondary`, `padding-left: 4px`).
- **When sidebar is unpinned (`!isSidebarOpen`, hover-peeking):** appends `Pin sidebar` icon button (`28×28px`, `panel-left` icon `15px`).

### 3.3 Inline Status Banners (Between Top Row and Sticky Files Bar)
- **Recovered drafts reminder:** Shown when `recoveryDraftCount > 0`. `"{N} recovered draft(s) need review."` + `"Review"` text button.
- **Deferred move prompt reminder:** Shown when `movePrompt && movePromptDeferred`. `"Moved file needs attention."` + `"Review"` text button.
- **Action error alert (`sidebar-action-error`):** Border `1px solid --color-danger`, bold title, human message, collapsible `"Technical details"` monospace code block, `"Dismiss"` button.

### 3.4 Sticky `Files` Action Bar (`active-col-actions`)
- Sticky at top of the scrollable `tree-content-container` (`position: sticky; top: 0; z-index: 4`).
- Background `--bg-secondary`, `padding: 5px 10px 5px 12px`, bottom border `1px solid --ds-border`.
- Left label: **`FILES`** (`"Files"`, uppercase, `11px`, `font-weight: 600`, `letter-spacing: 0.04em`, `--color-text-muted`).
- Right icon buttons (`gap: 2px`, each `24×24px` min size, `btn-text btn-icon`):
  1. **Add Markdown files** (`file-plus` `14px`, tooltip `"Add Markdown files"`):
     - Opens native multi-file picker (`"Select Markdown Notes"`).
     - **CRITICAL Windows edge-case behavior (must preserve in GPUI):** Windows native file pickers can return a newly typed `.md` path that does not exist on disk yet. For every selected path where `isMarkdownPath(path)`:
       1. Call `readFile(path)`.
       2. If it fails with `stale_read` and `details.reason === "absent_or_create_rename"`, call `createFile(path, "")` (exclusive create — **never overwrite an existing file**).
       3. If `createFile` fails with `external_change_conflict` (file appeared concurrently), re-run `readFile(path)` instead of overwriting.
       4. Propagate any other error to the inline `actionError` banner.
     - After all missing `.md` files exist, call `collectionsStore.addFiles(selected)`.
  2. **Add folder reference** (`folder-plus` `14px`, tooltip `"Add Folder reference"`):
     - Opens directory picker (`"Select Folder to Reference"`), calls `collectionsStore.addFolderRef(selected)`.
  3. **Create virtual group** (`plus` `14px`, tooltip `"Create virtual group"`):
     - Opens input dialog (or inline create input in GPUI) to create a root virtual group via `collectionsStore.createGroup(name, [])`. Empty name shows `"Group name cannot be empty"`.

### 3.5 Recursive `FileTree` (`TreeNode.tsx`, `FileNode.tsx`, `GroupNode.tsx`, `FolderRefNode.tsx`, `FolderRefChildRow.tsx`)

#### Tree Container & Empty States
- Scroll container: `padding: 4px 8px` inside `tree-content-container` (`scrollbar-gutter: stable`, `overscroll-behavior: contain`).
- **No active collection (`sidebar-empty`):** `folder` icon (`22px`, `opacity: 0.55`), `"Choose a collection or start from your local notes."`, `"Create collection"` button (`max-width: 180px`).
- **Active collection with 0 entries (`tree-empty`):** `file-plus` icon (`22px`, `opacity: 0.55`), `"No notes here yet."`, stacked `"Add Files"` and `"Add Folder"` buttons.

#### Common Row Metrics (`tree-node`)
- `min-height: 28px`, `margin-bottom: 2px`, `padding: 6px 8px`, left indent: **`depth * 16 + 8` px**.
- `border-radius: 5px`, `font-size: 13px`, `user-select: none`.
- Default: `--color-text-secondary`.
- Hover: `--bg-hover`, `--color-text-primary`.
- Selected: **`--ds-accent-subtle` bg, `--ds-accent` fg, `font-weight: 500`** (`.tree-node-icon` also `--color-accent`).
- Broken: `text-decoration: line-through`, `--color-text-muted`, `opacity: 0.7`, icon colored `--color-danger` (`warning` `14px`). Hover restores `--color-text-primary`.
- Unsupported: `cursor: not-allowed`, `opacity: 0.62`, click disabled.
- Name label: single-line ellipsis (`padding: 0 4px`, `flex: 1`).
- Spinner (`tree-node-loading-spinner`): `12×12px`, `2px` border `--color-text-muted` with transparent top, `0.8s linear infinite` spin, `margin-right: 4px`.
- Expand chevron (`tree-node-arrow`): `18×18px`, `chevron-right` (`12px`), rotates `90deg` when expanded, hover `--color-arrow-hover-bg`, `opacity: 0.3` if broken. **Note:** chevron is placed on the **right** side of Group/FolderRef rows in the current app.

#### Node Kinds & Exact Behavior

1. **`File` (`FileNode.tsx`):**
   - Display name: basename; strips extension if `isMarkdownPath(path)`.
   - Icon: `warning` (`14px`) if broken, otherwise `FileTypeIcon` (`12px`, `margin-inline-end: 4px`).
   - Selection: `uiStore.selectedEntryId === entry.id`.
   - Click: if supported, calls `requestSelect(entry.id)`.
   - Tooltip: unsupported message, `"File not found: <path>"` if broken, else full path.
   - **Context menu items:**
     - *(only if broken)* **`Relink...`** (`edit`) — opens file picker, calls `collectionsStore.relinkEntry(entry.id, selected[0])`.
     - **`Copy path`** (`copy`)
     - **`Move to...`** (`chevron-right`) — opens destination radio dialog listing `"Collection Root (Top Level)"` + all virtual groups indented by depth; calls `collectionsStore.moveEntry(entry.id, targetPath, 0)`.
     - *(separator before if broken)* **`Remove from Collection`** (`trash`, danger) — if selected, calls `editorStore.closeFile()` first (abort if cancelled/failed), then `collectionsStore.removeEntry(entry.id)` and clears selection.

2. **`Group` (`GroupNode.tsx`, virtual group):**
   - Icon: `virtual-folder` (`14px`, tinted `--color-accent`).
   - Always `aria-selected="false"` (groups are containers, never co-highlighted with open children).
   - Click: toggles expansion (`uiStore.toggleExpand(entry.id)`).
   - Children rendered recursively inside `role="group"` at `depth + 1` when expanded and non-empty.
   - **Context menu items:**
     - **`New Group`** (`folder-plus`) — creates nested subgroup at `myPath()`, auto-expands parent.
     - **`Rename`** (`edit`) — renames group (`collectionsStore.renameGroup(entry.id, newName)`).
     - **`Move to...`** (`chevron-right`) — destination radio dialog **excluding self and all descendants** to prevent cycles.
     - **`Delete Group (Promote children)`** (`trash`, danger) — confirm dialog explaining children are promoted to parent level; calls `collectionsStore.deleteGroupAndPromote(entry.id)`.

3. **`FolderRef` (`FolderRefNode.tsx`, external linked directory):**
   - Display name: final path segment (falling back to full path).
   - Icon: `warning` (`14px`) if broken, else `folder` (`14px`).
   - **Single-selection invariant:** `FolderRefNode` **always** has `selected = false` / `aria-selected="false"`. Selecting or opening a child inside the folder must **never** co-highlight the parent folder row.
   - Broken state: `localBroken || brokenEntries.some(b => b.id === entry.id)`. When broken, clicking does not expand and chevron is dimmed (`opacity: 0.3`).
   - **Lazy loading & live watching:**
     - Expanding calls `watchFolder(path, entry.id)` and `readFolderChildren(path)` (shows spinner while loading; reconciles children with `reconcileFolderRefChildren`).
     - Collapsing calls `unwatchFolder(path)`.
     - On mount, if persisted as expanded and not broken, starts watcher and loads children immediately.
     - Subscribes to `folder-changed` and `filesystem-changes-v2` events to reload children and retry readiness probes.
     - Cleans up watcher and readiness timers on unmount.
   - **Context menu items:**
     - *(only if broken)* **`Relink...`** (`edit`) — opens directory picker, calls `collectionsStore.relinkEntry(entry.id, selected)`.
     - **`Move to...`** (`chevron-right`) — destination radio dialog listing root + all virtual groups.
     - *(separator before if broken)* **`Remove from Collection`** (`trash`, danger) — closes file if selected, removes entry, clears selection.

4. **`FolderRefChildRow` (`FolderRefChildRow.tsx`, lazy file/subfolder inside `FolderRef`):**
   - **Display name:** basename; strips extension if `isMarkdownPath(path)`.
   - **Icon:** `warning` (`14px`) if broken or readiness status is `"broken"`; else `folder` (`14px`) for dir; else `FileTypeIcon` (`12px`) for file.
   - **Single-selection highlight invariant (CRITICAL — verified by `FolderRefSelection.test.tsx`):**
     ```
     isOpenSelected = !item.isDir && selectedEntryId === item.path && openFilePath === item.path
     ```
     Only the single actually open file row is highlighted — never its parent `FolderRef`, never a sibling file even if its readiness status is `"ready"`.
   - **Readiness states:**
     - `"checking"`: shows spinner (`"Checking file readiness"`).
     - `"broken"`: `folder-ref-child-ghost` (`opacity: 0.62`, `cursor: not-allowed`), disabled. Clicking a broken file calls `retryFolderRefChild(current)`.
   - **Directory child:** click lazily fetches `readFolderChildren(item.path)` and expands inline at `depth + 1`.
   - **File child:** click checks `isSupported`, retries if broken, else dispatches `requestSelect` with `{ collectionId, folderRefEntryId, rootPath, childPath, streamId, subscriptionEpoch }` watch cursor.
   - **Context menu items:** **`Copy path`** (`copy`). (For GPUI, consider adding quick actions like Reveal in Explorer/File Manager if desired in follow-up.)

#### Keyboard Navigation (`treeAccessibility.ts` + GPUI Target Additions)
- **Currently implemented in `treeAccessibility.ts`:**
  - Roving tabindex across visible, non-disabled tree items (with fallback focus reconciliation when a focused node disappears).
  - `ArrowDown` / `ArrowUp`: move focus to next / previous visible non-disabled row.
  - `Home` / `End`: jump to first / last visible non-disabled row.
  - `ArrowRight`: if expandable and collapsed, expand; otherwise focus first child.
  - `ArrowLeft`: if expandable and expanded, collapse; otherwise focus parent row.
  - `Enter` / `Space`: activate focused row (open file, toggle group/folder).
  - `ContextMenu` / `Shift+F10`: open context menu anchored near `(rect.left + min(width, 24), rect.top + min(height, 18))`.
  - **Typeahead search:** printable single characters (no Ctrl/Meta/Alt) accumulate with diacritic-stripping (`NFD` normalized, lowercase), **`700ms` reset timeout**, wraps around from `index + 1`.
- **Target GPUI additions / parity notes:**
  - Wire **`F2`** to trigger rename on the focused node (Group rename inline or dialog; File/FolderRef relink/rename if supported).
  - Wire **`Delete`** to trigger the node's remove/delete confirmation flow (`Remove from Collection` for File/FolderRef, `Delete Group (Promote children)` for Group).
  - Support **inline rename/create text inputs** directly in the tree row or sticky bar (Enter commits, Escape cancels) while keeping `Move to...` dialog and destructive confirmation dialogs modal.
  - Note: in the Solid baseline, `F2`, `Delete`, and inline tree rename are *not* yet implemented (only dialog-based rename on Groups and Collections).

### 3.6 Footer `CollectionPicker` (`CollectionPicker.tsx`, `CollectionItem.tsx`, `WindowFrame.css`)
- Docked in `.sidebar-footer.sidebar-footer-collection`: `min-height: 44px`, `padding: 7px 8px`, `border-top: 1px solid --color-border`, `background: --bg-secondary`.
- **Prominent accent-tinted pill trigger (`sidebar-collection-trigger`):**
  - Full width, `height: 30px`, `padding: 0 10px`, `gap: 7px`, `border-radius: 7px`.
  - Default: `border: 1px solid mix(--color-accent 34%, --color-border)`, `background: mix(--color-accent 11%, --bg-primary)`.
  - Hover / open: `border-color: mix(--color-accent 52%, --color-border)`, `background: mix(--color-accent 18%, --bg-primary)`.
  - Contents left-to-right:
    1. `folder` icon (`13px`, `--color-accent`).
    2. Kicker label: **`COLLECTION`** (`10px`, uppercase, `font-weight: 650`, `letter-spacing: 0.05em`, `--color-accent`, `opacity: 0.92`).
    3. Active collection name (or `"Choose a collection"`): `flex: 1`, `font-size: 12.5px`, `font-weight: 650`, `--color-text-primary`, ellipsis.
    4. `chevron-down` icon (`12px`, `--color-text-secondary`, `opacity: 0.8`).
- **Upward Popover Menu (`sidebar-collection-dropdown`):**
  - Anchored **above** the trigger: `bottom: calc(100% + 6px)`, `left: 0`, `right: 0`, `min-width: 100%`, `max-height: min(440px, 72vh)`, `z-index: 300`, `border-radius: 8px`, `border: 1px solid --color-border`, `background: --ds-surface`, `--shadow-lg`, `padding: 6px`.
  - Sections separated by `1px` dividers:
    1. **Header:** `"COLLECTIONS"` (`10px`, uppercase, `font-weight: 600`, muted).
    2. **Listbox** (`max-height: 240px`, scrollable): list of collections (`folder` `14px` + truncated name). Active item uses `--bg-active` and `font-weight: 500`.
    3. **Active collection management** *(when a collection is active)*:
       - `Rename collection` (`edit` `14px`) → expands inline form (`collection-rename-form`: label, text input, validation error, `Cancel` & `Save name` / `Saving…` buttons; Enter submits, Escape cancels back to trigger).
       - **Note on Export / Delete gap:** In the Solid baseline, `CollectionPicker` only exposes Switch, Rename, New Collection, Import Local Folder, and Import ZIP Archive; **Export to Folder**, **Export as ZIP**, and **Delete** live only in the unused/separate `CollectionItem.tsx` context menu (`Rename`, `Export to Folder`, `Export as ZIP`, separator, `Delete` [danger]). **In GPUI, expose `Export ZIP`, `Export Folder` (optional), and `Delete collection` (danger, with confirmation dialog) directly inside the upward `CollectionPicker` menu** for the active collection so users can manage collections from the primary UI without needing a hidden list view.
    4. **Collection creation/import actions** (kept outside the listbox):
       - `New Collection` (`plus` `14px`)
       - `Import Local Folder` (`folder-plus` `14px`)
       - `Import ZIP Archive` (`file` `14px`)
  - **Export folder name sanitization (`CollectionItem.tsx`):** `name.replace(/[<>:"/\\|?*]/g, "_").trim().replace(/[. ]+$/g, "") || "Collection"`.
  - **Keyboard handling:**
    - On trigger: `ArrowDown` / `Home` opens & focuses first option; `ArrowUp` / `End` opens & focuses last option; `Enter` / `Space` toggles & focuses active collection.
    - Inside listbox: `ArrowDown`/`ArrowUp` move (clamped), `Home`/`End` jump, `Enter`/`Space` switches & closes & restores focus, `Escape` closes & restores focus, `Tab` closes.
    - Clicking outside closes dropdown (and clears pending rename unless save is in-flight).

---

## 4. Menus: ContextMenu & ToolbarMenu

### 4.1 `ContextMenu` (`ContextMenu.tsx` / `Common.css`)
- Portal / top-level overlay (`z-index: 1000`), `width: 192px`, `max-height: calc(100vh - 16px)`, `overflow-y: auto`, `padding: 6px`, `gap: 2px`, `border-radius: 8px`, `border: 1px solid --color-border`, `background: --bg-primary`, `--shadow-md`.
- Viewport clamping:
  - `left = clamp(x, 8, viewport_w - 200)`
  - Estimated height `h = items.len * 38 + separators * 9 + 14`
  - `top = clamp(y, 8, viewport_h - min(h, viewport_h - 16) - 8)`
- Item (`context-menu-item`): `padding: 8px 12px`, `gap: 10px`, `font-size: 13px`, `border-radius: 5px`, optional `14px` icon, optional `chevron-right` (`14px`) on right for submenus.
  - Danger item: `--color-danger` text, `--color-danger-bg` hover.
  - Disabled item: `opacity: 0.5`, `not-allowed`.
  - Separator: `1px` `--color-border`, `margin: 4px 6px`.
- Submenus: open to right (`rect.right + 4`), flip to left (`rect.left - 196`) if `rect.right + 196 > viewport_w`, `top = rect.top - 6`.
- Keyboard: `ArrowDown`/`ArrowUp` wrap modulo length, `Home`/`End`, `ArrowRight` opens submenu and focuses item 0, `ArrowLeft` closes submenu and returns focus to parent item, `Enter`/`Space` activates (guarded by single-activation lock so double keypress cannot fire twice), `Escape`/`Tab` closes.
- Focus restoration on close: skipped if a modal focus scope is now open or focus already moved elsewhere; otherwise restores opener element if still connected, else falls back to first enabled tree item or sidebar toggle button.
- Closes on outside pointer-down, outside context-menu, window resize, or focus leaving menu root.

### 4.2 `ToolbarMenu` (`ToolbarMenu.tsx` / `Editor.css` / `workspace-polish.css`)
- Anchored dropdown under trigger button: `top: calc(100% + 5px)`, `right: 0`, `width: 210px`, `padding: 6px`, `border-radius: 8px`, `border: 1px solid --color-border`, `background: --ds-surface`, `--shadow-md`, `z-index: 30`.
- Item: `min-height: 36px`, `padding: 8px 10px`, `font-size: 13px`, label left + optional checkmark (`✓`) right when `checked === true`.
- Keyboard: trigger `ArrowDown`/`ArrowUp` opens menu; inside menu `ArrowDown`/`ArrowUp` wrap, `Home`/`End`, `Escape`/`Tab` closes and restores focus to trigger.
- Closes on outside pointer-down or focus leaving menu wrapper (deferred one microtask so focus moving between items never cancels clicks).

---

## 5. File-Type Icons & UI Icon Catalog

### 5.1 File-Type Icon System (`fileTypePresentation.ts`, `FileTypeIcon.tsx`, `FileTypeIcon.css`)
- **Icon font:** Bundled VS Code Seti font (`src/assets/file-types/seti.woff`, `37,284` bytes, family `'Collectives VSCode Seti'`).
  - Metadata: `src/assets/file-types/vscode-seti.json` (`57,146` bytes) containing:
    - `383` `iconDefinitions` (each `{ fontCharacter: "\\E0XX", fontColor?: "#rrggbb" }`)
    - `101` `fileNames` exact matches (lowercase)
    - `238` `fileExtensions` matches (supports compound extensions like `.d.ts`, `.test.js`)
    - `83` `languageIds` matches
    - Defaults: dark `_default` (`\E023`, `#d4d7d6`), light `_default_light` (`\E023`, `#bfc2c1`).
- **GPUI embedding strategy:** Bundle `seti.woff` (or extract/convert to TTF/OTF if GPUI's font loader prefers it — verify `cosmic-text` / `fontdb` support for WOFF vs TTF in the GPUI spike) and load `vscode-seti.json` at build/startup time via `include_str!` + `serde_json` (or generate a static Rust PHF/match table).
- **Consistent sizing:**
  - Container box: **`12×12px`** everywhere (tab strip, FileTree rows, FolderRef child rows, WorkspaceHome rows).
  - Glyph font size: **`1.5 × icon_size` = `18px`** (matches Seti's `"size": "150%"` metadata so the icon glyph visually fills the `12×12px` box crisply).
  - Tree row spacing: `4px` trailing gap (`margin-inline-end: 4px`).
- **Exact resolution algorithm (`fileTypePresentation(path)`):**
  1. `extension = fileExtension(path)` — last dot segment if `dot > 0`, lowercased; else `""`.
  2. `name = basename(path).toLowerCase()`.
  3. Lookup `type` in the `types` table below (fallback label: `"{EXT} file"` or `"File"`).
  4. Resolve icon ID against `theme` (dark):
     - Exact match in `fileNames[name]`
     - Compound/single extension scan: iterate every `.` in `name` left-to-right, check `fileExtensions[name.slice(dot + 1)]`
     - Fallback to `languageIds[type.language]` if `type.language` is defined
     - Fallback to `theme.file` (`_default`)
  5. Resolve `lightId` against `theme.light` using the same 3-step scan; if none found, use `theme.light.file` when `id === theme.file`, else reuse `id`.
  6. Parse hex codepoint from `fontCharacter` (strip leading `\`).
  7. In light mode use `(lightCharacter, lightColor)`; in dark mode use `(character, color)`. In high-contrast/forced-colors mode, render glyph in system text color.
  8. **Non-file icons:** Virtual groups use UI icon `virtual-folder` (`14px`, `--color-accent`); folder references & child folders use UI icon `folder` (`14px`); broken files & broken folders use UI icon `warning` (`14px`, `--color-danger`).

#### Known File Types & Resolved Seti Glyphs (Representative Sample)

| Extensions | Label | Language ID | Dark Icon ID | Codepoint | Dark Color | Light Color |
|---|---|---|---|---|---|---|
| `md markdown` | Markdown | `markdown` | `_markdown` | `\E060` | `#519aba` | `#498ba7` |
| `txt` | Plain text | — | `_info` | `\E04D` | `#519aba` | `#498ba7` |
| `cs` | C# | `csharp` | `_c-sharp` | `\E00B` | `#519aba` | `#498ba7` |
| `js mjs cjs` | JavaScript | `javascript` | `_javascript` | `\E051` | `#cbcb41` | `#b7b73b` |
| `jsx` | JavaScript JSX | `javascriptreact` | `_react` | `\E07D` | `#519aba` | `#498ba7` |
| `ts mts cts` | TypeScript | `typescript` | `_typescript` | `\E099` | `#519aba` | `#498ba7` |
| `tsx` | TypeScript TSX | `typescriptreact` | `_react` | `\E07D` | `#519aba` | `#498ba7` |
| `c` | C source | `c` | `_c` | `\E00C` | `#519aba` | `#498ba7` |
| `h` | C header | `c` | `_c_1` | `\E00C` | `#a074c4` | `#9068b0` |
| `cpp cc cxx` | C++ source | `cpp` | `_cpp` | `\E01A` | `#519aba` | `#498ba7` |
| `hpp hh hxx` | C++ header | `cpp` | `_cpp_1` | `\E01A` | `#a074c4` | `#9068b0` |
| `rs` | Rust | `rust` | `_rust` | `\E082` | `#6d8086` | `#627379` |
| `py pyw` | Python | `python` | `_python` | `\E07B` | `#519aba` | `#498ba7` |
| `java` | Java | `java` | `_java` | `\E050` | `#cc3e44` | `#b8383d` |
| `kt kts` | Kotlin | `kotlin` | `_kotlin` | `\E058` | `#e37933` | `#cc6d2e` |
| `swift` | Swift | `swift` | `_swift` | `\E092` | `#e37933` | `#cc6d2e` |
| `dart` | Dart | `dart` | `_dart` | `\E021` | `#519aba` | `#498ba7` |
| `go` | Go | `go` | `_go2` | `\E03A` | `#519aba` | `#498ba7` |
| `rb` | Ruby | `ruby` | `_ruby` | `\E081` | `#cc3e44` | `#b8383d` |
| `php` | PHP | `php` | `_php` | `\E070` | `#a074c4` | `#9068b0` |
| `lua` | Lua | `lua` | `_lua` | `\E05E` | `#519aba` | `#498ba7` |
| `r` | R | `r` | `_R` | `\E001` | `#519aba` | `#498ba7` |
| `scala` | Scala | `scala` | `_scala` | `\E086` | `#cc3e44` | `#b8383d` |
| `hs` | Haskell | `haskell` | `_haskell` | `\E044` | `#a074c4` | `#9068b0` |
| `ex exs` | Elixir | `elixir` | `_elixir` | `\E028` | `#a074c4` | `#9068b0` |
| `zig` | Zig | `zig` | `_zig` | `\E0A8` | `#e37933` | `#cc6d2e` |
| `gd` | GDScript | `python` | `_godot` | `\E03B` | `#519aba` | `#498ba7` |
| `hlsl hlsli shader cginc` | HLSL shader | `hlsl` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `glsl vert frag comp` | GLSL shader | `glsl` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `wgsl` | WGSL shader | `rust` | `_rust` | `\E082` | `#6d8086` | `#627379` |
| `svelte` | Svelte | `svelte` | `_svelte` | `\E090` | `#cc3e44` | `#b8383d` |
| `vue` | Vue | `vue` | `_vue` | `\E09D` | `#8dc149` | `#7fae42` |
| `astro` | Astro | `html` | `_html_3` | `\E048` | `#e37933` | `#cc6d2e` |
| `graphql gql` | GraphQL | `graphql` | `_graphql` | `\E03E` | `#f55385` | `#dd4b78` |
| `tf tfvars hcl` | Terraform | `terraform` | `_terraform` | `\E093` | `#a074c4` | `#9068b0` |
| `nix` | Nix | `nix` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `prisma` | Prisma | `prisma` | `_prisma` | `\E075` | `#519aba` | `#498ba7` |
| `sol` | Solidity | `solidity` | `_ethereum` | `\E02D` | `#519aba` | `#498ba7` |
| `json jsonc asmdef` | JSON | `json` | `_json` | `\E055` | `#cbcb41` | `#b7b73b` |
| `yaml yml` | YAML | `yaml` | `_yml` | `\E0A7` | `#a074c4` | `#9068b0` |
| `toml` | TOML | `properties` | `_config` | `\E019` | `#6d8086` | `#627379` |
| `xml csproj xaml uxml` | XML | `xml` | `_xml` | `\E0A5` | `#e37933` | `#cc6d2e` |
| `html htm` | HTML | `html` | `_html_3` | `\E048` | `#e37933` | `#cc6d2e` |
| `css uss` | CSS | `css` | `_css` | `\E01D` | `#519aba` | `#498ba7` |
| `scss` | SCSS | `scss` | `_sass` | `\E084` | `#f55385` | `#dd4b78` |
| `sass` | Sass | `sass` | `_sass` | `\E084` | `#f55385` | `#dd4b78` |
| `less` | Less | `less` | `_less` | `\E059` | `#519aba` | `#498ba7` |
| `sh bash zsh fish` | Shell script | `shellscript` | `_shell` | `\E089` | `#8dc149` | `#7fae42` |
| `ps1 psm1 psd1` | PowerShell | `powershell` | `_powershell` | `\E074` | `#519aba` | `#498ba7` |
| `bat cmd` | Batch script | `bat` | `_windows` | `\E0A2` | `#519aba` | `#498ba7` |
| `sql` | SQL | `sql` | `_db` | `\E022` | `#f55385` | `#dd4b78` |
| `diff patch` | Diff patch | `diff` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `proto` | Protocol Buffers | `proto3` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `cmake` | CMake | `cmake` | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| *(name)* `CMakeLists.txt` | Plain text | — | `_makefile_3` | `\E05F` | `#519aba` | `#498ba7` |
| `mk` | Makefile | `makefile` | `_makefile` | `\E05F` | `#e37933` | `#cc6d2e` |
| `env ini cfg conf config` | Configuration | `properties` | `_config` | `\E019` | `#6d8086` | `#627379` |
| `log` | Log | — | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |
| `csv tsv` | Delimited data | — | `_csv` | `\E01E` | `#8dc149` | `#7fae42` |
| `png jpg jpeg gif webp bmp ico` | Image | — | `_image` | `\E04C` | `#a074c4` | `#9068b0` |
| `svg` | Image | — | `_svg` | `\E091` | `#a074c4` | `#9068b0` |
| `zip rar 7z tar gz` | Archive | — | `_zip_1` | `\E0A9` | `#6d8086` | `#627379` |
| `pdf` | PDF document | — | `_pdf` | `\E06D` | `#cc3e44` | `#b8383d` |
| *(unknown)* | `{EXT} file` / `File` | — | `_default` | `\E023` | `#d4d7d6` | `#bfc2c1` |

*(Compound extensions and exact `fileNames` in `vscode-seti.json` take precedence over the generic extension column — e.g. `CMakeLists.txt` overrides `.txt` to `_makefile_3`.)*

### 5.2 Complete UI Icon Catalog (`src/components/common/Icon.tsx`)

All icons use `viewBox="0 0 24 24"`, `fill="none"`, `stroke="currentColor"`, `stroke-width="2"`, `stroke-linecap="round"`, `stroke-linejoin="round"`, default size `16px`. In GPUI, export each as a standalone SVG asset bundled via `AssetSource` and rendered with `gpui::svg()`.

| Name | Usage / Description | Typical Size |
|---|---|---|
| `file` | Generic file, Import ZIP action, empty notes card | `14–24px` |
| `folder` | External FolderRef, CollectionPicker, section heading | `13–22px` |
| `virtual-folder` | Virtual group row (folder with dashed line `M2 10h20`) | `14px` |
| `warning` | Broken file/folder badge, app notice error icon | `14–16px` |
| `plus` | New note, New Collection, Create virtual group | `14–16px` |
| `trash` | Delete / Remove from Collection (danger actions) | `14px` |
| `edit` | Quick Notes button, Rename, Relink | `14–15px` |
| `settings` | Topbar Settings gear button | `15px` |
| `chevron-right` | Tree expand arrow, Move to..., WorkspaceHome row arrow, submenu arrow | `12–16px` |
| `chevron-down` | CollectionPicker dropdown chevron | `12px` |
| `chevron-left` | Back navigation | `14–16px` |
| `close` / `x` | Tab close button, panel close, dialog close, toast dismiss (identical SVG paths) | `12–16px` |
| `folder-plus` | Add FolderRef, Import Folder, New Group submenu | `14–16px` |
| `file-plus` | Add Markdown files, empty tree icon | `14–22px` |
| `search` | Quick Open (`Ctrl+P`), Find a note | `14–16px` |
| `file-search` | Content Search (`Ctrl+Shift+F`) | `14px` |
| `menu` | Hamburger / menu trigger | `16px` |
| `sun` | Light theme selector | `16px` |
| `moon` | Dark theme selector | `16px` |
| `monitor` | System theme selector | `16px` |
| `download` | Export / download | `16px` |
| `upload` | Import / upload | `16px` |
| `bookmark` | Pin / saved note | `14–16px` |
| `list` | List / outline | `16px` |
| `more` | Overflow menu (`•••`) | `16px` |
| `clock` | Recent / history | `16px` |
| `copy` | Copy path context menu action | `14px` |
| `panel-left` | Left sidebar collapse/expand/pin toggle | `15–16px` |
| `panel-right` | Right outline/backlinks sidebar toggle | `15px` |

*(Additional inline SVGs outside `Icon.tsx`: Window controls Minimize/Maximize/Restore/Close in `WindowFrame.tsx` at `12×12px` `stroke-width: 1`, and Refresh render circular arrow in `App.tsx` at `14×14px` `stroke-width: 2`.)*

### 5.3 Brand Logo (`src/assets/logo.svg`)
- `viewBox="0 0 27 27"`, terracotta diamond-cluster node graph:
  - 4 rotated rounded squares (`8×8`, `rx=2`, `-45°`) and center circle (`cx=13.4347`, `cy=13.435`, `r=4`) in `#D57852`.
  - 4 rotated connector bars (`4×2`, `-45°` / mirrored) in `#97563B`.
- Rendered at `43×43px` in `EmptyWorkspace` (inside a `72×72px` rounded-20px bordered card) and `40×40px` in startup splash. **Not** shown in the topbar.

---

## 6. Global Shell Keyboard Shortcuts (`AppLifecycleWorkflow.ts`)

Ignored when IME composing, when a modal dialog is open, or (for `Alt+ArrowLeft/Right`) inside a text editing control:

| Shortcut | Action |
|---|---|
| `Ctrl+P` | Open Quick Open (shows notice if no active collection) |
| `Ctrl+Shift+F` | Open Content Search (shows notice if no active collection) |
| `Ctrl+N` | Start New Note flow |
| `Ctrl+W` | Close active editor tab (when a file is open) |
| `Alt+ArrowLeft` / `Alt+ArrowRight` | Navigate history back / forward |

---

## 7. GPUI Implementation Notes & Component Split

Suggested Rust module mapping under the GPUI frontend crate:
- `shell/window_frame.rs` — frameless custom 40px titlebar, drag/double-click regions, Windows/Linux window control buttons, overlay offset constants (`41px` / `54px`).
- `shell/app_shell.rs` — island layout (`12px` / `8px` gap), sidebar open/collapsed state, `14px` left hover-reveal edge sensor (`65ms` open / `200ms` close / suppression guards / Escape), floating `ActivityStatus` pill, global notice layer.
- `shell/tab_strip.rs` — per-collection `EditorTabsState`, normalized case-insensitive path matching, fixed equal `--tab-width` (`100..280px`, default `160px`), vertical-to-horizontal wheel scroll, dirty/attention dot, read-only badge, middle-click & `×` & `Ctrl+W` close.
- `shell/workspace_views.rs` — `StartupSplash`, `EmptyWorkspace` (`43px` logo in `72px` card), `WorkspaceHome` (compact `12px` icon + name + path ellipsis rows), `SelectedEntryOverview` (Group & FolderRef), `FolderRefReadinessNotice`.
- `shell/reference_panel.rs` — right collapsible island (`260px`, overlay below `680px`), `Outline` (`H1–H6`, `160ms` debounce, max `500`, jump-to-center) and `Backlinks` (`[[name` search, max `100`, stale-request cancellation).
- `sidebar/mod.rs` — `180..480px` resizable sidebar, `40px` top action row (`New note`, `Quick Open`, `Search in notes`, unpinned `Pin sidebar`), inline recovery/move/error banners, sticky `FILES` action bar (including exclusive create of missing picked `.md` paths before `addFiles`).
- `sidebar/file_tree.rs` — recursive `File`, `Group`, lazy `FolderRef`, `FolderRefChildRow`; strict single-selection invariant (`is_open_selected = !is_dir && selected_id == path && open_path == path`); live watcher subscription & readiness states; keyboard nav (`Arrow*`, `Home`, `End`, `Enter`, `Space`, `F2`, `Delete`, `ContextMenu`/`Shift+F10`, `700ms` typeahead); inline create/rename inputs.
- `sidebar/collection_picker.rs` — accent-tinted bottom pill, upward popover with collection listbox, inline rename, `Export ZIP`, `Delete collection` (with confirm dialog), `New Collection`, `Import Local Folder`, `Import ZIP Archive`.
- `common/icons.rs` & `common/file_type_icons.rs` — bundled SVG assets (`Icon.tsx` catalog + window controls + refresh) and Seti glyph table (`seti.woff` / `vscode-seti.json`) at `12×12px` container / `18px` glyph size.
- `common/menus.rs` — viewport-clamped `ContextMenu` (submenus, focus return, single-activation guard) and anchored `ToolbarMenu` (checkmarks, keyboard nav).

### Key Edge Cases to Preserve
1. **Windows picker non-existent `.md` path:** Create empty `.md` exclusively before adding metadata; on `external_change_conflict`, re-read and keep existing content (never overwrite).
2. **FolderRef single-selection:** Clicking a file inside a `FolderRef` highlights *only* that exact open child row — never the parent `FolderRef` and never any sibling ready row.
3. **Tab close safety:** Closing the active tab saves/flushes first (or switches to right-then-left neighbor first) and only removes the tab after transition succeeds.
4. **Hover-reveal over HTML preview:** When the collapsed sidebar peeks open, pointer hit-testing must stay with the sidebar overlay and not be stolen by the underlying preview/webview surface.
5. **Group move cycle prevention:** Move destination list excludes the moving group itself and all of its descendants.
6. **Collection switch / close during rename or menu:** Dismissing menus must never steal focus from newly opened modal dialogs or wipe an in-flight collection rename request.
7. **Broken entry handling:** Broken `File` / `FolderRef` rows show strikethrough + red `warning` icon and prepend `Relink...` above a separator before `Remove from Collection`. Broken `FolderRefChildRow` items render faded (`0.62` opacity) and clicking retries readiness.
