# 02 — Editor & Markdown Engine Specification (GPUI Rewrite)

**Scope:** Exhaustive behavioral, visual, and architectural audit of the Collectives Editor & Markdown Engine subsystem for the Rust GPUI frontend rewrite (Windows & Linux, branch `GPUI`).  
**Audit Sources:** `src/components/editor/*`, `src/lib/cm-extensions/*`, `src/lib/wikilink/*`, `src/lib/charts/*`, `src/lib/editorCommands.ts`, `src/lib/editorRefresh.ts`, `src/lib/documentFormatting.ts`, `src/shared/fileCapabilities.generated.ts`, `src/shared/htmlPreview.ts`, `src/features/builtin/editorContributions.ts`, `src/features/editor/documentSession.ts`, `src/features/links/*`, `src/App.tsx`, `src/workflows/AppLifecycleWorkflow.ts`, `src-tauri/src/application/services.rs`, and `decisions.md` (`DEC-001`, `DEC-002`, `DEC-004`, `DEC-017`, `DEC-018`, `DEC-019`, `DEC-020`, `DEC-022`).

> [!IMPORTANT]
> This specification reflects the **exact verified runtime behavior** of the current codebase. Where existing assumptions or legacy CSS differ from actual code (for example: Render Refresh button placement, task list checkbox rendering, slash command inventory, or WikiLink `|` alias parsing), those discrepancies are called out explicitly as **Audit Notes** so the GPUI implementation makes deliberate, lossless choices.

---

## 1. Editor Modes, File-Kind Rules & Chrome

### 1.1 File Classification (`src/shared/fileCapabilities.generated.ts`, `src/shared/htmlPreview.ts`)

Every opened path is classified by its lowercased last extension (`FILE_CAPABILITIES_VERSION = "file-capabilities.v1"`):

| `FileKind` | Canonical Extensions (`FILE_PICKER_EXTENSIONS`: **94 total**) | Fallback Rule |
|---|---|---|
| `"markdown"` | **2**: `md`, `markdown` | Exact extension match only. |
| `"text-source"` | **92**: `txt`, `cs`, `json`, `jsonc`, `toml`, `yaml`, `yml`, `xml`, `html`, `htm`, `js`, `mjs`, `cjs`, `ts`, `mts`, `cts`, `tsx`, `jsx`, `css`, `scss`, `sass`, `less`, `uss`, `rs`, `py`, `java`, `kt`, `kts`, `swift`, `dart`, `c`, `h`, `cpp`, `cc`, `cxx`, `hpp`, `hh`, `go`, `rb`, `php`, `lua`, `r`, `scala`, `hs`, `ex`, `exs`, `zig`, `gd`, `hlsl`, `hlsli`, `glsl`, `vert`, `frag`, `comp`, `wgsl`, `shader`, `cginc`, `svelte`, `vue`, `astro`, `graphql`, `gql`, `tf`, `tfvars`, `hcl`, `nix`, `prisma`, `sol`, `sh`, `bash`, `zsh`, `fish`, `ps1`, `psm1`, `psd1`, `bat`, `cmd`, `sql`, `diff`, `patch`, `proto`, `cmake`, `mk`, `csproj`, `xaml`, `uxml`, `asmdef`, `env`, `ini`, `cfg`, `conf`, `log` | Any non-empty unknown extension or extensionless filename (e.g., `README`, `Dockerfile`, `.env`) classifies as `"text-source"` (native file read validates text/non-binary content). |

Standalone HTML predicate (`isHtmlFilePath` / `isHtmlPreviewMode`):
- `isHtmlFilePath(path)` is `true` iff `fileExtension(path)` is `"html"` or `"htm"`.
- `isHtmlPreviewMode(fileKind, path, mode)` is `true` iff `fileKind === "text-source" && isHtmlFilePath(path) && mode === "view"`.

### 1.2 Mode Matrix & Transition Rules (`documentSession.ts`, `markdown-mode.ts`)

The three `EditorMode` values are `"edit-render"` (**Write**), `"view"` (**Read**), and `"edit-source"` (**Source**).

| File Category | Read-Only? | Initial Mode on Open | Allowed Modes | Mode Persistence |
|---|---|---|---|---|
| **Markdown** (`.md`, `.markdown`) | Editable | `state.lastMarkdownMode` (default `"edit-render"`) | `view` (Read), `edit-render` (Write), `edit-source` (Source) | Switching updates `lastMarkdownMode`. |
| **Markdown** | Read-only | `"view"` | `view` (Read) only | `setMode` ignores non-`view`. |
| **Standalone HTML** (`.html`, `.htm`) | Editable | Always `"view"` (Read preview) | `view` (Read), `edit-source` (Source) — **skips `edit-render`** | `setMode` rejects `"edit-render"`; `lastHtmlMode` resets to `"view"` on close/FolderRef reset; every fresh `openFile` / `commitFolderRefSnapshot` opens HTML in `"view"`. |
| **Standalone HTML** | Read-only | `"view"` | `view` (Read) only | `setMode` rejects `"edit-source"` and `"edit-render"`. |
| **Other Code / Text** (`text-source`) | Editable | `"edit-source"` | `edit-source` (Source) only (`setMode` ignores non-`edit-source`) | Always `"edit-source"`. |
| **Other Code / Text** | Read-only | `"view"` (renders as read-only Source editor) | Locked to read-only `view` (`EditorState.readOnly = true`, `EditorView.editable = false`, `editorModeFacet = "edit-source"`) | No Markdown/render widgets mounted. |

Additional behavioral invariants:
- **HTML inside Markdown is NEVER rendered.** Raw HTML blocks/tags (e.g., `<div class="raw">not rendered</div>`) remain plain source text in Write, Read, and Source modes.
- **Standalone HTML Source ↔ Read switching:** The underlying text editor instance remains mounted (hidden with `is-hidden` / `inert` / `aria-hidden` while in Read preview) so switching `Source → Read → Source` reflects unsaved dirty edits immediately in the preview and preserves full undo/redo history and cursor state.
- **Search navigation into HTML:** `pendingSearchPosition` on an editable HTML file in Read preview automatically switches the mode to `"edit-source"` before jumping to `(lineNumber, columnUtf16)`.
- **Read-only mutation barrier:** A base `transactionFilter` drops any `docChanged` transaction carrying a `Transaction.userEvent` annotation when `startState.readOnly === true`.
- **Line wrapping:** Enabled (`EditorView.lineWrapping`) in Markdown `edit-render` and `view`; **disabled** (horizontal scroll) in `edit-source` and all `text-source` code files.

### 1.3 Standalone HTML Preview (`src/components/editor/HtmlPreview.tsx`)

- Renders standalone `.html`/`.htm` documents in an isolated sandboxed container (currently `<iframe sandbox="" referrerpolicy="no-referrer" srcdoc={content}>` on a `#ffffff` light surface).
- Security contract: **blocks script execution, popups, top-level navigation, network referrer leakage, and any access to application/native APIs**, while rendering HTML5/CSS3/SVG cleanly.
- Refreshing re-mounts the preview cleanly by changing `renderKey = "${sessionKey}:${htmlRenderVersion}"`.
- Reads live dirty buffer (`editorStore.getCurrentContent()`) when the editor view is synced to `sessionKey` and `isDirty === true`, otherwise uses `currentContent || openFileContent`.

### 1.4 Mode Switcher UI (`src/components/editor/EditorModeSwitcher.tsx`, `Editor.css`)

- Floating pill positioned at the **bottom-right** of `.editor-writing-pane`:
  - `position: absolute; right: 16px; bottom: 16px; z-index: 25`
  - Lifts to `bottom: 64px` whenever the in-editor search bar (`.cm-search`) is open.
  - Styling: `padding: 5px; gap: 4px; border-radius: 10px; border: 1px solid var(--color-border-subtle); background: var(--bg-secondary); box-shadow: var(--shadow-md)`.
- Each button (`.editor-mode-icon`) is `36×36px`, `border-radius: 6px`, `18×18` stroke icon (`stroke-width: 1.7`):
  - **Read** (`"view"`): open-book icon.
  - **Write** (`"edit-render"`): pencil icon.
  - **Source** (`"edit-source"`): `</>` code icon.
- Active button has `aria-pressed="true"`, `background: var(--bg-primary)`, `color: var(--color-accent)`, `box-shadow: var(--shadow-sm)`.
- Displayed button sets:
  - Editable Markdown: `["Read", "Write", "Source"]`
  - Read-only Markdown: `["Read"]`
  - Editable HTML: `["Read", "Source"]`
  - Read-only HTML: `["Read"]`
  - Non-HTML `text-source`: `["Source"]` (always `aria-pressed="true"`).

### 1.5 Render Refresh Button (`src/lib/editorRefresh.ts`, `src/App.tsx`, `Editor.tsx`, `Editor.css`)

- **Visibility rule (`isRenderMode()`):** Shown iff a file is open AND:
  - `(fileKind === "markdown" && mode !== "edit-source")` (Markdown Write or Read), **OR**
  - `isHtmlPreviewMode(fileKind, openFilePath, mode)` (HTML Read).
  - Hidden in Markdown Source, HTML Source, and all non-HTML code/text files.
- **Behavior (`handleRefreshRender`):**
  - If `isHtmlPreview()`: increments `htmlRenderVersion`, forcing a fresh HTML preview render.
  - Otherwise (Markdown Write/Read): runs `forceParsing(view, view.state.doc.length, 500)`, reconfigures `modeCompartment` with `getExtensionsForMode(mode, fileKind)`, and calls `view.requestMeasure()` immediately and on the next animation frame. Preserves document text, dirty state, selection, and undo history.
- **Visual feedback:** Triggers a `360deg` spin animation (`360ms ease-out`, suppressed under `prefers-reduced-motion: reduce`; state resets after `380ms`).
- **Audit Note (Placement):** In the current live DOM (`src/App.tsx:919-943`), the Render Refresh button (`aria-label="Refresh render"`, `title="Refresh render"`) is rendered in the top-left `WindowFrame` `leftSlot` directly beside the sidebar toggle button. Legacy CSS for a bottom-left floating button (`.editor-refresh-island`: `left: 16px; bottom: 16px; 36×36px`, lifting to `bottom: 64px` with `.cm-search`) still exists in `Editor.css:512-565` but is not mounted in JSX. The GPUI rewrite should align placement with the target shell spec (`01-shell-navigation.md`) while keeping the exact visibility rule and refresh semantics above.

### 1.6 Custom Vertical Scrollbar (`src/components/editor/EditorScrollbar.tsx`, `Editor.css`)

- Native scrollbars on `.editor-workspace .editor-managed-scroll` are completely hidden (`scrollbar-width: none`, `::-webkit-scrollbar { display: none }`).
- Hidden entirely when `isHtmlPreviewMode(...)` is true, or when scrollable `maximum <= 1px`.
- Geometry:
  - Track: `position: absolute; top: 24px; bottom: 24px; right: 4px; width: 12px; z-index: 20`.
  - Thumb: `left: 3.5px; width: 5px; border-radius: 2px; min-height: 28px`; size = `min(trackHeight, max(28, trackHeight * clientHeight / max(1, scrollHeight)))`; color `--color-border-hover` (idle) → `--color-text-secondary` (hover / dragging).
- Interactions:
  - **Pointer drag:** Left button (`button === 0`) captures pointer; clicking thumb preserves grab offset, clicking track centers thumb on pointer; updates `scrollTop` proportionally to `travel = trackHeight - thumbSize`.
  - **Mouse wheel on track:** Applies `deltaY * (deltaMode === 1 ? 24 : deltaMode === 2 ? clientHeight : 1)`.
  - **Keyboard (when track focused):** `ArrowUp/Down` (`±40px`), `PageUp/Down` (`±0.9 * clientHeight`), `Home` (`0`), `End` (`maximum`).
  - **A11y:** `role="scrollbar"`, `aria-orientation="vertical"`, `aria-valuemin=0`, `aria-valuemax`, `aria-valuenow`, `aria-controls`.

### 1.7 Editor Context Menu (`src/components/editor/EditorSurface.tsx`)

- **Triggers:** Right-click (`onContextMenu` inside `.cm-editor`), `ContextMenu` key, or `Shift+F10`.
- **Selection handling:**
  - If `button === 2` pointerdown occurs while a non-empty selection exists, default right-click collapse is prevented so the selection stays intact.
  - If main selection is empty on mouse right-click, caret moves to `posAtCoords(clientX, clientY)`.
  - Keyboard trigger anchors menu at `(caretBounds.left, caretBounds.bottom)`.
- **Stale guard:** Every menu action verifies `snapshot.generation === editorStore.state.generation` and `view.dom.isConnected` (plus doc/selection equality across async clipboard calls).
- **Menu Items (in exact order):**

| # | Item | Separator | Enabled Condition | Action |
|---|---|---|---|---|
| 1 | `Search in notes` (icon `search`) | — | Always | Normalizes whitespace in selected text (`replace(/\s+/g, ' ').trim()`) and opens Note Content Search prefilled with that query. |
| 2 | `Save selection as new template` | — | Editable main view AND `!selection.main.empty` | Opens `SaveSelectionTemplateDialog` with exact selected raw text. |
| 3 | `Copy` | — | `Boolean(text)` | Copies selected text (CodeMirror ranges joined by `\n`, falling back to DOM selection inside view). Reports `"Could not access the clipboard."` (4s toast) on failure. |
| 4 | `Cut` | — | `Boolean(text)` AND editable AND `!selection.main.empty` | Writes clipboard, verifies doc/selection/generation unchanged, deletes selection with `userEvent: 'delete.cut'`, refocuses. |
| 5 | `Paste` | — | Editable AND clipboard readable AND `pasteAvailable !== false` | Reads clipboard; verifies doc/selection/generation unchanged; in `markdown` files tries `buildSmartUrlPasteSpec(state, value)` first, otherwise `replaceSelection(value)` with `userEvent: 'input.paste'`. |
| 6 | `Select All` | Before | Always | Selects entire document and focuses editor. |
| 7 | `Heading` → `Header 1`, `Header 2`, `Header 3` | Before | Editable Markdown outside code blocks (`canInsert`) | Runs `setMarkdownHeading(view, level)` on all selected lines (`userEvent: 'input.heading'`). |
| 8 | `Table` | — | `canInsert` | Inserts 2-column Markdown table (`insertMarkdownTemplate(view, 'table')`). |
| 9 | `Chart` → `Bar`, `Line`, `Area`, `Pie`, `Doughnut` | — | `canInsert` | Direct click inserts `chart-bar`; submenu inserts `chart-<kind>`. Failure toast: `"Place the cursor in editable Markdown outside a code block."` |

### 1.8 Auxiliary Editor Chrome, Layout & Services

- **Document Layout & Typography (`Editor.css`):**
  - Default centered column: `max-width: var(--note-column-width, 760px); margin: 0 auto`; wide layout (`data-note-layout="wide"`) sets `max-width: none`.
  - Padding: `.cm-scroller` `24px 40px` (Markdown), `0` (source editor with `.cm-content` `padding: 12px 8px 64px`); `.editor-writing-pane .cm-content` `padding-bottom: 88px` so the bottom floating mode switcher never obscures the last lines.
- **View-State LRU Cache (`Editor.tsx`):** Stores `{ anchor, head, scrollTop, scrollLeft }` for up to **24** recently visited file paths (clamped to `doc.length` on restore).
- **Auto-save & Manual Save (`Editor.tsx`):**
  - `Mod-S` triggers immediate `editorStore.saveFile()`.
  - Dirty, writable, conflict-free edits schedule a **2-second** debounced auto-save and a **15-second** force-save ceiling.
- **Document Formatter (`src/lib/documentFormatting.ts`, `Editor.tsx`, `App.tsx`):**
  - Available in topbar (`canFormatDocument`) for editable `text-source` non-preview `.json`, `.html`, and `.htm` files.
  - JSON formatter validates with `JSON.parse` then reformats token-by-token (preserving original numeric literals, 2-space indent, original `\r\n` vs `\n` line endings, trailing newline).
  - HTML formatter uses 2-space indent, `printWidth: 100`, `htmlWhitespaceSensitivity: 'css'`, `endOfLine: 'auto'`.
  - Rejects if document/generation changed during async formatting; dispatches as single undoable transaction (`userEvent: 'input.format'`, `isolateHistory: 'full'`).
- **Word Occurrence Highlighting (`src/lib/cm-extensions/word-occurrences.ts`):**
  - Active when single selection range is either empty caret on a word (`wordAt`) or non-empty word matching `/^[\p{L}\p{N}_$]+$/u` (length `1..256`).
  - Controlled independently by `data-highlight-code` (for code files and Markdown `FencedCode`/`CodeBlock`/`InlineCode`) and `data-highlight-markdown` (for Markdown prose); enabled by default unless `'false'`.
  - Highlights whole-word matches across visible ranges with `.cm-word-occurrence` (16% accent tint + 20% inset border).
- **Footnote Annotations (`src/lib/cm-extensions/annotation.ts`):**
  - Matches inline `[^id]` references (excluding lines beginning with `[^id]:` definitions).
  - Styles reference with `.cm-footnote-ref` (superscript, `0.75em`, weight 600, dashed accent underline).
  - Hides `[^` and `]` atomically (`EmptyWidget` + `atomicRanges`) when caret is NOT on that line; reveals them when caret is on the line.
  - Hover tooltip (`.cm-annotation-tooltip`) displays the matching `^\[\^id\]:\s*(.*)$` definition content, or `"No definition found for [^id]"`.
- **Reference Side Panel (`Editor.tsx`):**
  - **Outline tab:** Iterates `ATXHeading1..6` and `SetextHeading1..6` (max 500 headings, 160ms debounce), shows indented heading titles and line numbers, click jumps & centers in viewport.
  - **Backlinks tab:** Calls `searchNoteContent(collectionId, "[[<currentFileName>", 0, 100)`, excludes current file path (case-insensitive), displays displayName/path/snippet; click opens note.
- **Static Built-in Contributions Registry (`src/features/builtin/editorContributions.ts`, DEC-020):**
  - Trusted static registry of 5 contributions: `chart`, `note-links`, `block-references`, `fixed-templates`, `editor-commands`.
  - Per-view installation provides `isCurrent` and `isWritable` guards and returns a single LIFO disposer invoked on editor unmount.

---

## 2. Write-Mode Live Markdown Rendering & Active Syntax Reveal (`DEC-001`, `DEC-002`)

Live Markdown rendering runs in `"edit-render"` (Write, `editable = true`) and `"view"` (Read, `editable = false`). In `"edit-source"` (Source), none of the render decorations, widgets, or inline-exit filters are active.

### 2.1 Active Intersection Predicates (`render-decorations.ts`)

Decorations and atomic ranges rebuild on `docChanged`, `selectionSet`, `viewportChanged`, syntax tree replacement (background parsing completion), or compartment reconfiguration.

- **Inline span active check (`isActive(from, to)`):**
  ```text
  editable && selection.ranges.some(r =>
    r.empty ? (r.head > from && r.head <= to)
            : (r.from < to && r.to > from)
  )
  ```
  *Crucial boundary rule:* `r.head <= to` (inclusive closing boundary) ensures that placing the caret immediately after a closing marker (including at EOF) keeps the span revealed so native typing/IME has a valid cursor target. `r.head > from` (strict opening boundary) means resting immediately *before* an opening marker does not pop open the span prematurely.
- **Heading active check:**
  ```text
  editable && selection.ranges.some(r =>
    r.empty ? (r.head >= heading.from && r.head <= heading.to)
            : (r.from < heading.to && r.to > heading.from)
  )
  ```
- **Blockquote line active check (`isLineActive(lineFrom, lineTo)`):**
  ```text
  editable && selection.ranges.some(r =>
    r.empty ? (r.head >= lineFrom && r.head <= lineTo)
            : (r.from <= lineTo && r.to >= lineFrom)
  )
  ```
- **Multi-cursor support:** All predicates check `.some(...)` across `selection.ranges`, so every span/heading/quote touched by any cursor in a multi-selection reveals its own syntax independently.

### 2.2 Inline Spans & Marker Hiding (`render-decorations.ts`, `Editor.css`)

| Markdown Syntax | Parser Node | Content Style Class & Visuals | Marker Nodes Hidden When Inactive / Read | Active Write Behavior |
|---|---|---|---|---|
| `**bold**`, `__bold__` | `StrongEmphasis` | `.cm-strong` (`font-weight: 700`) | `EmphasisMark` (`**` / `__`) | Markers revealed; entire span retains `.cm-strong`. |
| `*italic*`, `_italic_` | `Emphasis` | `.cm-emphasis` (`font-style: italic`) | `EmphasisMark` (`*` / `_`) | Markers revealed; entire span retains `.cm-emphasis`. |
| `~~deleted~~` | `Strikethrough` | `.cm-strikethrough` (`line-through`) | `StrikethroughMark` (`~~`) | Markers revealed; entire span retains `.cm-strikethrough`. |
| `` `code` ``, ``` ``a ` b`` ``` | `InlineCode` | `.cm-inline-code` (mono, `0.9em`, bg, border, `2px 6px` padding, `4px` radius) | `CodeMark` (supports multi-backtick runs) | Markers revealed; entire span retains `.cm-inline-code`. |
| `[label](url)` | `Link` | `.cm-link-text` on `openBracket.to..closeBracket.from` (accent color, underline, pointer cursor) | `[` (`openBracket`) and `](url)` (`closeBracket.from..nodeTo`) | Markers & URL revealed; `label` retains `.cm-link-text`. |

Edge cases:
- **Empty-label links `[](url)`:** Because hiding requires `openBracket.to < closeBracket.from`, empty-label links are **never hidden** (so newly inserted `[](url)` never vanishes).
- **Nested formatting (`**bold *italic***`):** Placing caret inside `*italic*` intersects both `StrongEmphasis` and `Emphasis`, revealing all nested markers while keeping an unrelated `**other**` span on the same line hidden.
- **Empty `****` / `____` formatting runs:** CommonMark/Lezer parses `****`, `____`, `** **`, `__ __`, `1. ****`, `- ****` as `HorizontalRule`. When `isActive(nodeFrom, nodeTo)` is `true` AND the slice matches `/^([*_])(?:[\t ]*\1){3,}[\t ]*$/`, `RenderPlugin` marks it `.cm-strong` instead of `.cm-hr` so the user can type inside an empty bold/italic pair. When inactive, in Read mode, or for `---`, it renders as `.cm-hr`.
- **Atomic ranges:** Every hidden marker (`Decoration.replace({ widget: EmptyWidget })`) is simultaneously registered in `EditorView.atomicRanges` so cursor movement skips hidden delimiters cleanly when inactive/Read and reaches every delimiter character individually when active in Write.

### 2.3 Trailing-Whitespace Draft Projection & Commit on Exit / Enter (`inline-formatting.ts`, `formatting-keymap.ts`, DEC-002)

Typing a space before a closing emphasis/strike marker (e.g. `**hello |**`) breaks standard CommonMark right-flanking delimiter rules. Collectives solves this **without relaxing the saved Markdown grammar**:

1. **Same-length draft projection (`inlineFormattingAt(state, position)`):**
   - Skips draft recovery if `position` sits inside any opaque node: `FencedCode`, `CodeBlock`, `InlineCode`, `HTMLBlock`, `CommentBlock`, `HTMLTag`, `LinkResource`, `URL`, `Escape`, `Table`.
   - Scans the current line with `/[\t ]+([*_]{1,3}|~{2})(?![*_~])/g`.
   - For each match ending at or after `position`, replaces the single whitespace character immediately preceding the closing marker with `'x'` (preserving exact string length & byte/UTF-16 offsets) and parses the projected line with `parser.configure(Strikethrough)`.
   - Any resulting `StrongEmphasis`, `Emphasis`, or `Strikethrough` span containing `position` (and not inside an opaque node or already covered by a real outer span of the same type) is returned with `draft: true`.
   - `RenderPlugin` styles active `draft: true` spans in Write mode with `inlineClasses[span.name]` **without altering the document text**.
2. **Exit normalization (`inlineFormattingExitExtension`):**
   - Runs **only** in `edit-render`, on selection-only transactions (`!docChanged`), single empty cursor before and after, writable state.
   - When the caret moves outside a `draft: true` span (`after >= span.to || after <= span.from`):
     - Collects all spans (outer + nested, e.g., `***both |***`) within that draft whose non-empty content ends with `[ \t]+`.
     - Computes `from = min(closeFrom - trailingWs.length)` and `suffix = doc.slice(from, draft.to)`.
     - Verifies `/^[*_~\t ]+$/` on `suffix`.
     - Appends a sequential transaction (`userEvent: 'input'`, `isolateHistory: 'full'`) replacing `from..draft.to` with `delimiters + whitespace` (`suffix.replace(/[\t ]/g, '') + suffix.replace(/[^\t ]/g, '')`), preserving `newSelection`.
     - Example: `**hello |** after` → caret moves out → `**hello**  after` (single-step Undo restores `**hello ** after`).
   - Moving within the draft content or editing in Source mode leaves the whitespace untouched.
3. **Enter normalization (`finishInlineFormattingOnEnter`):**
   - Runs **only** in `edit-render`, single empty cursor, not composing, writable.
   - Also detects empty emphasis pairs that have no Lezer inline node (checking markers `['***', '**', '__', '~~', '*', '_']` surrounding optional spaces/tabs around the caret, rejecting escaped openers or adjacent same-marker runs, outside fenced code).
   - Selects the outermost non-`InlineCode` span on the current line where `head ∈ [openTo, closeFrom]`, only horizontal whitespace follows `span.to` to `line.to`, and only whitespace or closing markers lie between `head` and `span.to`.
   - **If empty content (`content.trim().length === 0`):** deletes the entire empty emphasis span (`span.from..span.to → ""`), places caret at `span.from` (e.g., `**|**` + Enter → `\n`; `1. **|**` + Enter → `""` exiting the empty list item!).
   - **If non-empty content:** moves trailing whitespace before `head` outside all closing markers, places caret at `line.to` (e.g., `1. **bold |**` + Enter → `1. **bold**\n2. `; `- [ ] **bold |**` + Enter → `- [ ] **bold**\n- [ ] `).
   - Composes the prepared edit sequentially with `continueTaskListOnEnter || insertNewlineContinueMarkup || insertNewlineAndIndent` into **one single undoable transaction** (`isolateHistory: 'full'`).
   - Mid-content Enter (`**bo|ld**`), inline code (`` `code|` ``), fenced code, and Source mode fall through to ordinary Enter.

### 2.4 Block Elements in Write & Read Modes (`render-decorations.ts`, `Editor.css`)

- **Headings (`ATXHeading1`..`ATXHeading6`):**
  - Line class: `cm-heading cm-heading-{level}`.
  - Font weights (all `>= SemiBold` / `600`): base `.cm-heading` `600`, H1 `800` (with `border-bottom: 1px solid var(--color-border)`), H2 `700`, H3 `600`, H4 `600`, H5/H6 inherit `600`. Padding: `padding-top: 1.2em; padding-bottom: 0.4em; line-height: 1.3`.
  - `HeaderMark`: when inactive or Read, replaces `nodeFrom..min(nodeTo + 1, line.to)` (the `#` run plus following space) with `EmptyWidget` + atomic range.
  - Empty heading guard: in editable Write mode, if the line matches `/^ {0,3}#{1,6}[\t #]*$/`, `HeaderMark` is **kept visible** so typing lands after `# ` rather than before an invisible marker.
- **Blockquotes (`Blockquote`, `QuoteMark`):**
  - Nesting depth counted by ancestor `Blockquote` nodes, clamped to `1..4`.
  - Line classes: `cm-blockquote-line` (depth 1: `3px` left border `--color-border-hover`, `16px` left padding, italic, `--color-text-secondary`), plus `cm-blockquote-depth-2` (`margin-left: 14px`, border `--color-accent`), `cm-blockquote-depth-3` (`margin-left: 28px`), `cm-blockquote-depth-4` (`margin-left: 42px`).
  - `QuoteMark`: hides `>` plus one optional trailing space atomically unless `isLineActive(line.from, line.to)` in Write mode.
- **Bullet, Ordered & Task Lists (`ListMark`):**
  - Nesting depth counted by ancestor `BulletList` / `OrderedList`, clamped to `1..6`.
  - Line classes: `cm-list-line`, `cm-bullet-line` or `cm-ordered-line`, `cm-list-depth-{1..6}`.
  - Visual left padding progression: depth 1 `1.25em`, depth 2 `1.75em`, depth 3 `2.25em`, depth 4 `2.75em`, depth 5 `3.25em`, depth 6 `3.75em`; `2px` vertical padding per item; `4px` margin at transitions between list and non-list lines.
  - Marker span: `.cm-list-mark` (`--color-text-secondary`, `font-weight: 600`, `margin-right: 0.25em`).
  - **Audit Note (Task Checkboxes):** In the current CodeMirror implementation, `render-decorations.ts` does **not** replace `[ ]` / `[x]` with an interactive HTML `<input type="checkbox">` widget — task items display as styled list lines with literal `[ ]` / `[x]` text, toggled via `Mod-Enter` in Write/Source and blocked in Read mode. In the GPUI rewrite, interactive clickable checkboxes in Write mode (and read-only rendered checkboxes in Read mode) may be rendered as inline replacement elements **provided** they toggle only the single `[ ]` ↔ `[x]` character in source (`userEvent: 'input'`, single undo step), reveal raw syntax when active if desired, and strictly block mutation in Read mode.
- **Horizontal Rules (`HorizontalRule`):**
  - `.cm-hr`: `display: block`, centered `1px` gradient line in `--color-border`, transparent text (except active empty `*`/`_` formatting pairs in Write mode, §2.2).

### 2.5 Displayed-Text Pointer Selection (`pointer-selection.ts`)

- Active in `edit-render` when writable (`!readOnly`) for left-button clicks (`button === 0`) inside `.cm-line` (excluding buttons/inputs/nested `[contenteditable]` such as table cells).
- Resolves clicked position from displayed glyphs (`caretPositionFromPoint` / `caretRangeFromPoint` → `posAtDOM`) *before* layout re-measure can shift the viewport.
- Click multiplicity:
  - Single click (`detail === 1`): caret.
  - Double click (`detail === 2`): word range via `state.charCategorizer` & grapheme cluster breaks.
  - Triple click (`detail >= 3`): full line including trailing newline (`line.from .. min(doc.length, line.to + 1)`).
- Supports drag extension, `Shift`-click extend, and multi-cursor (`Ctrl`/`Alt` click) add/toggle-remove.

---

## 3. Complete Keyboard Shortcut & Typing QoL Matrix

`Mod` = `Ctrl` on Windows/Linux (`Cmd` on macOS).

### 3.1 Formatting, Structure & Navigation Keymap (`formatting-keymap.ts`, `formatting-utils.ts`, `block-ref.ts`, `Editor.tsx`)

| Shortcut | Prec | Scope | Blocked in Fenced Code? | Exact Behavior |
|---|---|---|---|---|
| `Mod-b` | Default | Markdown (Write/Source) | Yes | `toggleWrap("**", "**")`. See §3.2. |
| `Mod-i` | Default | Markdown (Write/Source) | Yes | `toggleWrap("*", "*", { singleChar: true })`. Parity check avoids matching `**` so bold+italic chains cleanly (`**a**` ↔ `***a***`). |
| `Mod-e` | Default | Markdown (Write/Source) | Yes | `toggleWrap("`", "`", { singleChar: true })`. |
| `Mod-Shift-s` | Default | Markdown (Write/Source) | Yes | `toggleWrap("~~", "~~")`. |
| `Mod-k` | Default | Markdown (Write/Source) | Yes | `insertMarkdownLink`: empty → `[]()` (caret at `from+1`); trims outer `[ \t]*` on selection; if trimmed inner passes `isHttpUrl` → `[](url)` (caret at `innerFrom+1`); else → `[inner]()` (caret inside `()`). |
| `Mod-0` | Default | Markdown (Write/Source) | Yes | Strips leading `^#{1,6}(?:[ \t]+\|$)` from all selected lines; maps selection forward. |
| `Mod-1`..`Mod-6` | Default | Markdown (Write/Source) | Yes | Multi-line heading toggle: if ALL selected lines already have that exact level, strips headings; otherwise replaces/prepends `#..###### ` on lines that differ. Maps selection forward. |
| `Mod-Enter` | Default | Markdown (Write/Source) | Yes | `toggleTaskList`: single line acts even if blank; multi-line filters to non-blank lines. If ALL active lines match `TASK_LIST_LINE` (`^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?=[ \t]\|$)`), toggles all to `" "` if all checked (`x`/`X`), else `"x"`. Otherwise converts non-task lines: unordered bullet inserts `[ ] ` after bullet+space; ordered replaces `N. ` with `- [ ] `; plain inserts `- [ ] ` after leading indent. Maps selection forward. |
| `Mod-`` ` `` | Default | Markdown (Write/Source) | **No** | `toggleCodeBlock`: if selection sits inside an enclosing ` ``` ` block (innermost pair), removes fence lines and trims leading/trailing empty lines inside, selecting inner text. Else wraps empty caret as ```` ```\n\n``` ```` (caret at `from+4`) or selection as ```` ```\n<sel>\n``` ```` (selecting `<sel>`). |
| `Mod-Shift-7` | Default | Markdown (Write/Source) | Yes | `toggleLinePrefix("ordered")`: if all selected lines match `^(\s*)(\d+\.\s)`, removes prefixes; else numbers sequentially `1. `, `2. `, ... (replaces unordered bullets instead of stacking). |
| `Mod-Shift-8` | Default | Markdown (Write/Source) | Yes | `toggleLinePrefix("unordered")`: if all selected lines match `^(\s*)([-*+]\s)`, removes prefixes; else prepends `- ` (replaces ordered prefixes instead of stacking). |
| `Mod-Shift->` | Default | Markdown (Write/Source) | Yes | `toggleLinePrefix("blockquote")`: if all selected lines match `^(\s*)(>\s?)`, removes prefix; else prepends `> ` at `line.from`. |
| `Enter` | **Highest** | Markdown (Write/Source) | Partial (see chain) | Blocked in Read mode (`return true`). Yields if composing or autocomplete active. Runs in exact priority order: (1) `autoCloseFencedCodeOnEnter`, (2) `finishInlineFormattingOnEnter` (Write only), (3) `continueTaskListOnEnter`, (4) standard `insertNewlineContinueMarkup` / `insertNewlineAndIndent`. See §3.3. |
| `Shift-Enter` | **Highest** | Markdown (Write/Source) | Yes | `insertSoftContinuationNewline`: aligned soft break inside blockquotes, task lists, bullet lists, and ordered lists. See §3.3. |
| `Tab` | **High** (MD) / Default (Code) | Markdown & Code | Body-aware | Yields if autocomplete active or readOnly. In Code files or strictly inside a Markdown fenced code body (`selStartLine > openLine && selEndLine < closeLine`): `indentCodeSelection(+2)`. In Markdown outside code body: `indentListItem(+2)`. See §3.4. |
| `Shift-Tab` | **High** (MD) / Default (Code) | Markdown & Code | Body-aware | Same routing as `Tab` with delta `-2` (always returns `true` for code outdent so focus does not escape editor). |
| `Alt-ArrowUp` / `Alt-ArrowDown` | **Highest** | Markdown | No | `moveLineUp` / `moveLineDown` + `requestMeasure()`. (`preventDefault: true`). |
| `Shift-Alt-ArrowUp` / `Shift-Alt-ArrowDown` | **Highest** | Markdown | No | `copyLineUp` / `copyLineDown` (blocked if `readOnly`) + `requestMeasure()`. (`preventDefault: true`). |
| `Backspace` | **High** (MD) / Default (Code) | Markdown vs Code | No | **Markdown (`delimiter-pairs.ts`):** asymmetric delete of opening char only when between empty pair. **Code (`closeBrackets`):** symmetric delete of both chars of empty pair. See §3.5. |
| `Delete` | **High** | Markdown | No | `asymmetricForwardDelete`: deletes closing char only when caret is between matching empty pair. |
| `Mod-Shift-l` | Default | Markdown Write | No | `copyBlockLink`: reuses existing ` ^id` on current line or appends new 6-char `[a-z0-9]` ID, copies `[[<currentFileName>#^<id>]]` to clipboard. |
| `Mod-s` | DOM handler | All editable files | No | Prevents default and calls `editorStore.saveFile()`. |
| `F1` / `Escape` | DOM handler | Markdown Write/Read | Code excluded | `F1` opens WikiLink preview popover at caret; `Escape` dismisses popover. |
| `Mod-z` / `Mod-y` / `Mod-Shift-z` | Default | All editable files | No | Undo / Redo (`historyKeymap`; also intercepted inside table cells to flush cell draft first). |
| `Mod-f` / `Mod-h` / etc. | Default | All files | No | In-editor search/replace (`searchKeymap`). |

### 3.2 `toggleWrap` Exact Algorithm (`formatting-utils.ts`)

1. **Empty selection (`from === to`):**
   - If immediately between `open` and `close` (`isEmptyPairAt`): removes both `open` and `close`, caret at `from - open.length`.
   - Else inserts `open + close`, caret at `from + open.length`.
2. **Outer-wrapped (`isWrappedBy(doc, from, to, open, close, options)`):**
   - Checks `doc[from - open.len .. from] === open` and `doc[to .. to + close.len] === close`.
   - If `options.singleChar`: counts contiguous backward run of `open` from `from` and forward run of `close` from `to`; requires **both** runs to be **odd** (so `**bold**` has even run `2` and is not unwrapped by `Mod-i`, while `***bold***` has odd run `3` and unwraps to `**bold**`).
   - Removes outer markers and keeps inner text selected (`from - open.len .. to - open.len`).
3. **Marker-inclusive selection (`isSelectionSelfWrapped`):**
   - If selected text starts with `open`, ends with `close`, has non-empty interior (`len > open.len + close.len`), and satisfies `singleChar` odd-run parity: strips markers and selects remaining inner text (`from .. to - open.len - close.len`).
4. **Horizontal whitespace trimming:**
   - If selection contains non-whitespace, trims leading/trailing `[ \t]*` to `innerFrom..innerTo`.
   - Re-checks `isWrappedBy` and `isSelectionSelfWrapped` on `innerFrom..innerTo` (unwrapping cleanly if matched).
   - Otherwise wraps `innerFrom..innerTo` as `open + inner + close`, keeping leading/trailing spaces outside markers, and **preserves inner text selection** (`innerFrom + open.len .. innerFrom + open.len + inner.len`).

### 3.3 Smart `Enter` & `Shift-Enter` Rules (`formatting-keymap.ts`)

1. **`autoCloseFencedCodeOnEnter`:**
   - Requires: `!readOnly`, `!composing`, single empty cursor at `line.to`, line matches `^([ \t]{0,3})(`{3,}|~{3,})([^\r\n]*)$`, and if fence char is `` ` `` then info string contains no `` ` ``.
   - Scans lines `1 .. line.number - 1` to ensure no outer fence is currently open.
   - Scans lines `line.number + 1 .. doc.lines`: returns `false` if a matching closing fence (`^[ \t]{0,3}(`{3,}|~{3,})[ \t]*$` with same char and length `>= fence.length`) already exists; stops scanning early if another info-tagged opening fence is encountered (so creating a new fence above an existing ` ```js ` block still auto-closes!).
   - Inserts `\n${indent}\n${indent}${fence}`, caret at `head + 1 + indent.length`, `isolateHistory('full')`.
2. **`continueTaskListOnEnter`:**
   - Matches `^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?:([ \t]+)(.*)|([ \t]*))$` outside fenced code.
   - If task text `content.trim().length === 0` and `head >= checkboxEnd`: clears the entire line to `""` (exits task list), caret at `line.from`.
   - Else if `head >= contentStart`: trims trailing spaces before caret if nothing non-blank follows caret on that line, inserts `\n${indent}${bullet}${spaceAfterBullet}[ ] `, always unchecked (`[ ]`), `isolateHistory('full')`.
3. **`insertSoftContinuationNewline` (`Shift-Enter`):**
   - Outside fenced code, single selection (may be non-empty; replaces selection):
     - Blockquote `^([ \t]*(?:>[ \t]?)+)`: continues with matched prefix (appends `" "` if prefix ends with `>`).
     - Task list `^([ \t]*)([-*+][ \t]+)\[[ xX]\](?:[ \t]+|$)`: continues with `indent + " ".repeat(bulletAndSpace.length)` (e.g. `- [ ] task` → `\n  `).
     - Bullet/ordered list `^([ \t]*)((?:[-*+]|\d+\.)[ \t]+)`: continues with `indent + " ".repeat(markerAndSpace.length)` (e.g. `  1. item` → `\n     `).
     - Plain paragraph / fenced code: returns `false` → falls through to normal newline.

### 3.4 Indentation Rules (`Tab` / `Shift-Tab`)

- **`outdentLength(lineText)`:** removes `2` if line starts with `"  "`, `1` if line starts with `"\t"` or `" "`, else `0`.
- **`indentCodeSelection(delta)`:**
  - `delta > 0` with empty selection: inserts `"  "` directly at `sel.head` (`head + 2`).
  - Non-empty selection or `delta < 0`: operates on all lines in selection (`lineNumbersInSelection`, excluding trailing line if `sel.to === line.from`), prepending `"  "` or removing `outdentLength` per line, mapping `anchor`/`head` forward (`mapPos(pos, 1)`).
- **`indentListItem(delta)`:**
  - `isListLine`: `/^(\s*)([-*+]|\d+\.)\s/`.
  - Single line: must match `isListLine`; indents by `"  "` at `line.from` or outdents `outdentLength`.
  - Multi-line: skips blank lines; returns `null` if ANY non-blank line is not a list line; otherwise indents/outdents all non-blank list lines and maps selection.

### 3.5 Delimiter Pairing: Markdown vs Code (`delimiter-pairs.ts`, `markdown-mode.ts`, `code-brackets.test.ts`)

| Aspect | Markdown (`delimiter-pairs.ts`, shared with Table cells) | Code / `text-source` (`@codemirror/autocomplete` `closeBrackets`) |
|---|---|---|
| Paired characters | `()` `[]` `{}` `**` `__` `~~` `` `` `` `""` `''` | `()` `[]` `{}` `""` `''` (**NOT** `*`, `_`, `~`) |
| Selection wrapping | `char + selected + close`, caret placed at `from + 1 + selected.length` (collapsed after wrapped text) | Wraps selection and preserves inner selection (`from + 1 .. to + 1`) |
| Empty italic → bold expansion | Typing `*`, `_`, `~` inside `*|*`, `_|_`, `~|~` (unescaped, no prior unclosed strong on line) expands to `**|**`, `__ |__`, `~~|~~` | Not applicable |
| Overtype closer | Typing any closing char when `text[from] === char` advances caret to `from + 1` | Overtypes closing bracket/quote |
| WikiLink `[[` guard | Typing `[` immediately after `[` inserts single `[` (so `[]` → `[[]]` is avoided; `[|]` → `[[|]`) | Standard bracket pairing |
| Apostrophe guard | `'` after `[\p{L}\p{N}_]` inserts literal `'` | Language-aware closeBrackets |
| Unclosed symmetric marker guard | `hasUnclosedMarker` prevents re-pairing when an unclosed `*`/`_`/`~`/`` ` ``/`"`/`'` precedes caret (ignoring escapes, inline code spans, intraword `_`, and bullet `* `) | Standard closeBrackets |
| `Backspace` in empty pair | **Asymmetric:** deletes ONLY the opening character (`pos - 1 .. pos`), leaving the closing char | **Symmetric:** deletes BOTH opening and closing characters (`{|}` → `""`) |
| `Delete` in empty pair | **Asymmetric:** deletes ONLY the closing character (`pos .. pos + 1`) | Standard forward delete |
| Paste / Drop / IME guard | Suppressed during `paste`, `drop`, and `compositionstart`..`compositionend` / `view.composing` | Suppressed during IME composition |

### 3.6 Smart URL Paste (`smart-paste.ts`, `EditorSurface.tsx`)

Triggered on both keyboard/native `paste` events and Context Menu → Paste in Markdown files:
1. Requires `!readOnly`, `editable`, single non-empty selection (`from < to`).
2. `url = rawClipboardText.trim()` must satisfy `isHttpUrl(url)` (`/^https?:\/\/\S+$/i`, valid `new URL(text)`, protocol `http:` or `https:`, non-empty `hostname`).
3. Selected text must be single-line (no `\r` or `\n`).
4. Strips outer leading/trailing `[ \t]*` to obtain `inner` (`innerFrom..innerTo`).
5. Rejects if `!inner`, `isHttpUrl(inner)`, `/[[\]]/.test(inner)`, or if `innerFrom` or `innerTo` sits inside any excluded node: `FencedCode`, `CodeBlock`, `InlineCode`, `LinkResource`, `URL`, `HTMLTag`, `HTMLBlock`.
6. Dispatches replacement `innerFrom..innerTo → "[inner](url)"`, caret at `innerFrom + insert.length`, `userEvent: 'input.paste'`, `isolateHistory: 'full'`, `scrollIntoView: true`.

---

## 4. Syntax Highlighting & Fenced Code Blocks

### 4.1 Supported Languages, 94 Canonical Extensions & Custom Grammars (`code-languages.ts`, `code-presentation.ts`)

All standalone code files, previews, and Markdown fenced code blocks share the unified `codeLanguages` registry (`baseLanguages` from `@codemirror/language-data` with targeted overrides + `extraLanguages`).

**Filename-based resolution (`sourceLanguageDescription`):**
- Matches `LanguageDescription.matchFilename(codeLanguages, name)` then lowercased `name`.
- Explicit filename fallbacks:
  - `cmakelists.txt` → `CMake`
  - `dockerfile`, `dockerfile.*` → `Dockerfile`
  - `gemfile`, `rakefile`, `podfile`, `vagrantfile` → `Ruby`
  - `jenkinsfile` → `Groovy`
  - `Makefile`, `GNUmakefile`, `makefile`, `Justfile`, `justfile` → `Makefile` (custom grammar)
  - `.env`, `.env.*`, `.gitignore`, `.dockerignore`, `.editorconfig`, `.gitattributes` → `Dotenv` (custom grammar)

**Extended / Overridden Built-in Grammars (`baseLanguages`):**
- **C#** (`cs`, aliases `csharp`, `cs`): custom `StreamParser` wrapping legacy `clike` C# mode — adds `qualifier` for 22 C# modifiers (`public`, `private`, `async`, `readonly`, `required`, `scoped`, etc.), `annotation` for `[Attribute]`, `namespace` after `using`/`namespace`, `type` for built-in/PascalCase type positions, `variableName.function` before `(`, `propertyName` after `.`.
- **Shell** (`sh`, `bash`, `zsh`, `fish`, `bashrc`, `zshrc`; alias `shellscript`).
- **PowerShell** (`ps1`, `psm1`, `psd1`; aliases `pwsh`, `ps1`, `powershell`).
- **XML** (`xml` + `.NET`/Unity/Apple extensions: `csproj`, `fsproj`, `vbproj`, `props`, `targets`, `xaml`, `uxml`, `plist`, `manifest`, `resx`, `svg`).
- **CSS** (`css` + Unity `uss`).
- **YAML** (`yaml`, `yml` + Unity asset extensions: `unity`, `prefab`, `mat`, `asset`, `meta`, `anim`, `controller`).
- **LRLanguage Role Overrides (`languageRoles`):**
  - `Java`: annotations, class/interface/enum defs (`definition(typeName)`), method/constructor defs (`function(definition(variableName))`).
  - `Rust`: macro invocations/defs (`macroName`), `#[attr]` meta items (`annotation`).
  - `Python`: decorators (`annotation`), `TypeDef` (`typeName`).
  - `C++`: `AttributeName/Identifier` (`annotation`).

**Custom Stream Grammars & Aliases (`extraLanguages` — 17 definitions):**

| Language | Aliases | Extensions | Grammar Implementation |
|---|---|---|---|
| **HLSL** | `hlsl`, `shaderlab`, `shader`, `cg`, `cginc`, `fx` | `hlsl`, `hlsli`, `fx`, `shader`, `cginc`, `compute` | `createSimpleStreamLanguage` (`//`, `/* */`, `#macro`, ShaderLab + HLSL/CG keywords, modifiers, vector/matrix/texture types, intrinsics) |
| **GLSL** | `glsl`, `vert`, `frag`, `comp`, `geom` | `glsl`, `vert`, `frag`, `geom`, `tesc`, `tese`, `comp`, `vs`, `fs` | `createSimpleStreamLanguage` (`//`, `/* */`, `#macro`, GLSL keywords, qualifiers, `vec*`/`mat*`/`sampler*`, `gl_*` builtins) |
| **WGSL** | `wgsl` | `wgsl` | `createSimpleStreamLanguage` (`//`, `/* */`, `@annotation`, `fn`/`let`/`var`/address spaces, `f32`/`vec3f`/`mat4x4f`/textures) |
| **Zig** | `zig` | `zig`, `zon` | `createSimpleStreamLanguage` (`//`, `@builtin`, `'char'`, `comptime`/`defer`/`errdefer`/`orelse`, `i8`..`f128`/`anytype`, `undefined`) |
| **GDScript** | `gdscript`, `gd` | `gd` | `createSimpleStreamLanguage` (`#` comments, `@annotation`, `'str'`, `func`/`signal`/`preload`, Godot types `Vector2/3`/`Node*`/`PackedScene`, `PI`/`TAU`/`INF`/`NAN`) |
| **Elixir** | `elixir`, `ex`, `exs` | `ex`, `exs` | `createSimpleStreamLanguage` (`#` comments, `@attr`, `'charlist'`, `def`/`defp`/`defmodule`/`defmacro`/`with`/`receive`, `nil`) |
| **GraphQL** | `graphql`, `gql` | `graphql`, `gql` | `createSimpleStreamLanguage` (`#` comments, `@directive`, `query`/`mutation`/`subscription`/`fragment`/`schema`, `ID`/`String`/`Int`/`Float`/`Boolean`) |
| **Terraform** | `terraform`, `tf`, `hcl` | `tf`, `tfvars`, `hcl` | `createSimpleStreamLanguage` (`//`, `/* */`, `#`, `resource`/`data`/`module`/`provider`/`locals`/`for_each`, HCL types) |
| **Nix** | `nix` | `nix` | `createSimpleStreamLanguage` (`#`, `/* */`, `let`/`in`/`with`/`rec`/`inherit`, `builtins`/`derivation`/`fetchurl`) |
| **Prisma** | `prisma` | `prisma` | `createSimpleStreamLanguage` (`//`, `@attr`/`@@attr`, `datasource`/`generator`/`model`/`enum`/`view`, Prisma scalar types) |
| **Solidity** | `solidity`, `sol` | `sol` | `createSimpleStreamLanguage` (`//`, `/* */`, `'str'`, `pragma`/`contract`/`modifier`/`emit`/`mapping`, `payable`/`calldata`, `uint256`/`address`/`bytes32`) |
| **Makefile** | `makefile`, `make`, `mk`, `just`, `justfile` | `mk`, `mak`, `just` (+ filename regex) | `createSimpleStreamLanguage` (`#`, `'str'`, `ifeq`/`define`/`PHONY`, `shell`/`wildcard`/`patsubst`) |
| **Batch** | `bat`, `batch`, `cmd`, `dos` | `bat`, `cmd` | `createSimpleStreamLanguage` (case-insensitive, `::` comments, `echo`/`setlocal`/`errorlevel`/`goto`) |
| **Dotenv** | `dotenv`, `env`, `gitignore`, `editorconfig` | `env`, `gitignore`, `dockerignore`, `editorconfig`, `gitattributes` (+ filename regex) | `createSimpleStreamLanguage` (`#` and `;` comments, `'str'`, `export`/`root`, `lf`/`crlf`/`unset`) |
| **Svelte** | `svelte` | `svelte` | Delegates to `HTML` grammar |
| **Astro** | `astro` | `astro` | Delegates to `HTML` grammar |
| **JSONC** | `jsonc`, `asmdef`, `asmref` | `jsonc`, `asmdef`, `asmref` | Delegates to `JavaScript` grammar |

*Note on `createSimpleStreamLanguage` heuristics:* After checking block comments, line/hash/semicolon comments, `#macro` at SOL, `@annotation`, quoted strings (with backslash escape), hex/octal/binary/float/integer numbers, and keyword/modifier/type/atom/builtin sets, identifiers followed by `(` classify as `variableName.function`, preceded by `.` as `propertyName`, and PascalCase (`^[A-Z][a-zA-Z0-9_]*$`) as `type`.

### 4.2 Token Highlight Categories & Theme Palette (`code-presentation.ts`, `code-presentation.css`)

| Category | CSS Class | Lezer Tags / Context Roles | Dark Default | Light Default |
|---|---|---|---|---|
| Text / Background | `.cm-source-editor` / `.cm-codeblock-line` | Base text / bg | `#e6e3dd` / `#22201e` | `#191919` / `#f4f1ea` |
| Keyword | `.cm-token-keyword` | `keyword`, `controlKeyword`, `definitionKeyword`, `moduleKeyword`, `operatorKeyword` | `#d798c6` | `#8a286b` |
| Modifier | `.cm-token-modifier` | `modifier` | `#e891bd` | `#813994` |
| Type | `.cm-token-type`, `.cm-code-role-type` | `typeName`, `className`, `tagName`, `namespace`, class/interface/enum/typedef defs | `#7fbfdf` | `#185c88` |
| Function | `.cm-token-function`, `.cm-code-role-function` | `function(variableName/propertyName)`, `definition(variableName)`, `standard(variableName)`, method/fn/call AST roles | `#e5c07b` | `#795514` |
| Variable | `.cm-token-variable` | `variableName`, `self`, `special(variableName)`, `local(variableName)` | `#c2a7ec` | `#6b3999` |
| Property | `.cm-token-property` | `propertyName`, `attributeName`, `labelName` | `#b5c5ec` | `#355b96` |
| String | `.cm-token-string` | `string`, `character`, `attributeValue`, `special(string)`, `regexp` | `#a8c97b` | `#3b6622` |
| Number / Atom | `.cm-token-number` | `number`, `bool`, `null`, `atom`, `unit`, `color` | `#e8b86e` | `#8f540f` |
| Comment | `.cm-token-comment` (italic) | `comment`, `docComment`, `lineComment`, `blockComment` | `#a4a098` | `#6d6a65` |
| Annotation | `.cm-token-annotation`, `.cm-code-role-annotation` | `annotation`, `meta`, `escape`, decorators/attributes | `#d6bc80` | `#806015` |
| Macro | `.cm-token-macro`, `.cm-code-role-macro` | `macroName`, `processingInstruction`, `special(name)`, Rust macros | `#76c7ba` | `#17695e` |
| Diff Inserted | `.cm-token-inserted` | `inserted` | `--syntax-string` | `--syntax-string` |
| Diff Deleted | `.cm-token-deleted` | `deleted` | `--color-danger` | `--color-danger` |
| Diff Changed | `.cm-token-changed` | `changed` | `--syntax-function` | `--syntax-function` |
| Invalid | `.cm-token-invalid` | `invalid` | wavy underline `--color-danger` | wavy underline `--color-danger` |

Standalone source editors (`.cm-source-editor`) additionally enable: line-number gutter (`min-width: 3ch`, left-click moves caret to `line.from` and focuses), fold gutter, bracket matching, and active-line / active-line-gutter highlight (`--syntax-active-line-number: var(--color-accent)`).

### 4.3 Fenced Code Blocks & `CodeLanguageWidget` (`code-block-widget.ts`, `Editor.css`)

- **Source-owned body:** Fenced code bodies remain ordinary editable text lines styled with `.cm-codeblock-line` (`font-family: var(--font-mono)`, `0.9em`, `padding: 0 16px`, `white-space: pre-wrap`, `overflow-wrap: anywhere`), `.cm-codeblock-line-first` (`padding-top: 24px`, top `4px` radius), `.cm-codeblock-line-last` (`padding-bottom: 24px`, bottom `4px` radius). **No atomic ranges** are added to code blocks.
- **Exclusions:** Skips `Table` nodes (DEC-018) and `chart` fenced blocks (`/^ {0,3}(?:`{3,}|~{3,})chart\s*$/`).
- **Unterminated fences:** If no matching closing fence (`/^ {0,3}(`+|~+)\s*$/` with same char and length >= opening) exists, the final line of the block stays visible as a normal body line.
- **Fence reveal & drag stability:**
  - In Read mode (`view`): opening fence line (+ newline) is always replaced with `CodeLanguageWidget` (height `28px`), and closing fence line (+ newline) with `HiddenFenceWidget` (height `0`, `display: none`).
  - In Write mode (`edit-render`): when a collapsed selection lies inside a fenced block, both opening and closing fence lines are revealed as `.cm-codeblock-fence-edit` (`--syntax-comment`) so the user can edit the fence or language tag.
  - **Pointer-drag stability:** `codePointerTracker` sets `pointerSelectionEffect(true)` on `pointerdown` (`button === 0`) and resets on `pointerup`/`pointercancel`/window `blur`. While dragging OR while selection is non-empty, the set of expanded blocks is preserved (mapped across edits) so block heights never jump mid-drag.
- **`CodeLanguageWidget` click-to-copy button:**
  - Header bar (`28px` height, `--syntax-background`, top `4px` radius) with lowercase button `.cm-codeblock-language-name` positioned at `top: 16px; right: 16px`.
  - Display label mapping: `cpp`/`c++`/`cxx`/`cc` → `C++`, `csharp`/`c#`/`cs` → `C#`, `c` → `C`, `json` → `JSON`, `jsonc` → `JSONC`, `text`/`txt`/`plaintext`/`plain`/empty → `Text`, `js`/`javascript` → `JavaScript`, `jsx` → `JSX`, `ts`/`typescript` → `TypeScript`, `tsx` → `TSX`, `py`/`python` → `Python`, `rs`/`rust` → `Rust`, `html` → `HTML`, `css` → `CSS`, `sql` → `SQL`, `yaml`/`yml` → `YAML`, `sh`/`shell` → `Shell`, `bash` → `Bash`, `md`/`markdown` → `Markdown`, `java` → `Java`, `go` → `Go`; other tags display as-is.
  - `title="Copy code"`, `aria-label="Copy <label> code to clipboard"`. Stops `pointerdown` propagation and prevents `mousedown` default so clicking does not move caret into the block.
  - **Copy extraction:** Resolves the live `FencedCode` block via `view.posAtDOM(header)` (surviving earlier document edits). Slices `opening.to + 1` to `(hasClosingFence ? last.from - 1 : last.to)` — **excludes opening and closing fence lines while preserving all body whitespace, indentation, and blank lines**.
  - **Temporary feedback & A11y:**
    - Disables button while async clipboard write is in flight.
    - Success: label → `"Copied!"`, `title="Code copied"`, `data-copy-state="success"` (`--color-success`), `announcer.polite("Code copied to clipboard.")`.
    - Error: label → `"Copy failed"`, `title="Could not copy code. Click to retry."`, `data-copy-state="error"` (`--color-danger`), `announcer.alert("Could not copy code to the clipboard.")`.
    - Reverts to original language label and clears `data-copy-state` after **1500 ms** (timer cleared on widget `destroy`).

---

## 5. Interactive Markdown Tables (`DEC-018`)

Files: `table-markdown-extension.ts`, `table-model.ts`, `table-widget.ts`, `Editor.css`.

### 5.1 Parsing & Caching (`table-markdown-extension.ts`, `table-model.ts`)

- **Pipe-in-code-span safety:** Custom GFM leaf block parser (`TableLeafParser`, registered `before: "SetextHeading"`) tracks backtick runs and backslash escapes so `|` inside matched inline code spans (e.g., `` `a | b` ``) or escaped `\|` stays cell content instead of splitting columns.
- **Delimiter validation:** Delimiter line must match `/^\|?(\s*:?-+:?\s*\|)+(\s*:?-+:?\s*)?$/` and have the exact same column count as the header row.
- **Alignment parsing:** `:---:` → `"center"`, `---:` → `"right"`, `:---` or `---` → `"left"`.
- **Inline cell AST (`InlineTableNode`):** Parses `text`, `escape` (strips leading `\`), `code` (`InlineCode`), `emphasis`, and `strong` (recursively nested) while recording exact document UTF-16 `from`/`to` offsets on every leaf span.
- **Weak parser-owned cache (DEC-018):**
  - `modelsByState: WeakMap<EditorState, { tree: Tree; tables: TableModel[] }>` reuses results only when `syntaxTree(state) === previous.tree` (handles background parser completion).
  - `modelByTree: WeakMap<Tree, { source: string; table: TableModel }>` verifies exact `state.doc.sliceString(node.from, node.to) === cached.source` before reuse, then calls `shiftTable(cached.table, node.from - cached.table.from)` to offset all nested cell/inline ranges.
- **Mutation draft ownership:** `sourceData(table)` clones `alignments` (`[...table.alignments]`) so structural edits never mutate cached models.
- **Serialization (`serializeTable`):** Escapes unescaped `|` outside backtick spans to `\|`; outputs `| c1 | c2 |` rows and `:---` / `:---:` / `---:` separator row; preserves trailing newline if original table ended with `\n`.

### 5.2 Column Width Layout (`1–4` vs `5+` Columns)

`TableWidget` sets `data-column-count` and `data-wide-columns`:
- **`1–4` columns (`data-wide-columns="false"`):**
  - Table fits editor column width (`width: 100%; table-layout: auto; min-width: 0`), cells use `min-width: 0; padding: 8px 10px; word-break: break-word; white-space: pre-wrap; overflow-wrap: anywhere` (text-width fit, no unnecessary horizontal scrolling).
- **`5+` columns (`data-wide-columns="true"`):**
  - Table uses `width: max-content; min-width: 100%` inside `.cm-table-scroll` (`overflow-x: auto`, thin `4px` scrollbar), cells enforce `min-width: 132px; padding: 8px 12px` for comfortable horizontal scrolling.

### 5.3 Write-Mode Cell Editing & Read-Mode Mutation Block (`table-widget.ts`)

- **Strict Read-mode block:** When `readOnly === true`, `editable = false`: cells render read-only inline DOM without `contenteditable`, no editing/paste/keydown handlers attach, no hover row/column controls are rendered, and every mutator (`persistCell`, `commitCellDraft`, `changeRows`, `changeColumns`, `replaceTable`) exits immediately if `view.state.readOnly`.
- **Entering a cell (Write mode):**
  - Mouse down (`button === 0`) maps click coordinates via `caretRangeFromPoint` + `data-source-from`/`data-source-to` leaf spans (`escape` nodes map offset 0 to `from+1`, else `to`) to exact raw Markdown offset; double-click (`detail >= 2`) selects the word (`[\p{L}\p{N}_]`).
  - Keyboard focus enters edit mode with caret at end of raw cell text.
  - Activation sets `data-editing="true"`, `contenteditable="true"`, populates raw `model.source`, syncs editor selection (without adding to history), and highlights active row/column.
- **Editing & normalization:**
  - `beforeinput` runs shared `getDelimiterEdit` (`delimiter-pairs.ts`) for pairing/wrapping/overtype inside cells.
  - `paste` strips newlines to spaces (`replace(/[\r\n]+/g, " ")`), inserts plain text, persists, and commits isolated history.
  - `persistCell` collapses newlines to spaces, escapes unescaped `|` outside backticks (`normalizeTableCell`), and updates the underlying document with `addToHistory: false` while editing.
  - `commitCellDraft` (called on blur, paste, delimiter edit, and undo/redo) atomically commits one clean undo step: restores `originalSource` without history, then dispatches `original → current` with `isolateHistory: 'full'` and `userEvent: 'input.type'`.
- **Cell keyboard controls:**
  - `Enter`: commits & blurs cell (returns to rendered inline formatting).
  - `Escape`: reverts text to `originalSource`, restores original selection, persists, and blurs.
  - `Tab` / `Shift-Tab`: moves focus sequentially to next / previous cell across headers and body rows (`[data-cell-index]`).
  - `Mod-z` / `Mod-y` / `Mod-Shift-z`: commits pending cell draft, runs editor `undo`/`redo`, then restores focus and caret to the corresponding cell on next animation frame.

### 5.4 Hover Row/Column Controls, Highlights & Tooltips

- Container reserves `padding-right: 60px` for floating row controls; column controls float above (`top: -3px; translateY(-100%)`) and below (`bottom: -3px; translateY(100%)`) with `8px` invisible hover bridges (`::after`/`::before`).
- Hovering or focusing any cell:
  - Highlights entire row (`.cm-table-cell-active-row`) and column (`.cm-table-cell-active-col`) with `6%` accent tint (`11%` at intersection, `12%` on `<th>`).
  - Positions the active row's control group at the right edge of `.cm-table-scroll` (`+6px`), vertically centered on the row:
    - Header row (`row === -1`): `+` button (`title` & `aria-label`: `+ Add row below header row`).
    - Body row (`row >= 0`): `+` (`+ Add row below row N`) and `−` (`− Delete row N`).
  - Positions top & bottom column control groups centered on the active column (hidden if column center scrolls outside `.cm-table-scroll` viewport):
    - `+` (`+ Add column right of column N`) — inserts `"Column K"` header, `"left"` alignment, empty cells.
    - `−` (`− Delete column N`) — disabled when `table.headers.length <= 1`.
- **Leave grace delay:** Leaving the container (when focus is not inside) starts a **`160ms`** timer before hiding controls and clearing highlights; `pointerenter`, `pointermove`, or `focusin` cancels the timer.
- **Focus preservation:** Control button `mousedown` calls `event.preventDefault()` so clicking `+`/`−` does not trigger cell blur/re-render before `click` executes.
- **Structural edits** dispatch `userEvent: 'input.table'`, `isolateHistory: 'full'`, and focus the newly created or adjacent cell.

---

## 6. Charts (`chart` Fenced Code Blocks)

Files: `chart-widget.ts`, `src/lib/charts/chartModel.ts`, `src/lib/charts/chartPresentation.ts`, `src/components/editor/ChartActions.tsx`, `src/components/editor/ChartEditorDialog.tsx`, `ChartEditorDialog.css`, `Editor.css`.

### 6.1 Detection & Supported Spec

- Detected as `FencedCode` whose opening line matches `/^ {0,3}(`{3,}|~{3,})chart\s*$/` AND has a matching closing fence (`closing.number > opening.number`, same fence char, length >= opening).
- Replaced with a block `ChartWidget` + atomic range (`chartWidgetField`).
- Parsed via `js-yaml` (`parseChartConfiguration`), supporting both **YAML** and **JSON** configuration objects (rejects primitives/arrays with `"Chart source must define a configuration object."`).
- **Supported `type` values (`ChartKind`):** `bar` (default if omitted), `line`, `area`, `pie`, `doughnut`.
  - `area` is normalized at render time to `line` with `fill: true` and `0.25`-alpha area fill (`color(series.color).alpha(0.25)`).
- **Spec fields:**
  - `type`: `ChartKind`
  - `data.labels`: `string[]`
  - `data.datasets`: `Array<{ label?: string, data: number[] | object[], backgroundColor?: string | string[], borderColor?: string | string[], pointBackgroundColor?: string, fill?: boolean | string | object, type?: string, parsing?: { key?: string } }>`
  - `options.plugins.title`: `{ display?: boolean, text?: string }`
  - `options.plugins.legend`: `{ display?: boolean, position?: string }` (default position `'bottom'`)
  - `options.scales`, `options.parsing`, `options.animation`
  - `collectives.showPercentages`: `boolean` (default `true` for `pie`/`doughnut`)
- **Default 7-color palette (`CHART_COLORS`):** `#4f8ef7`, `#f59e0b`, `#10b981`, `#ec4899`, `#8b5cf6`, `#06b6d4`, `#ef4444`.

### 6.2 Rendering & Interactive Pie/Doughnut Presentation

- Container: `.cm-chart-widget-container` (`margin: 24px 0; padding: 16px; border-radius: 8px; background: var(--bg-secondary); border: 1px solid var(--color-border)`), plot wrapper `height: 250px; width: 100%` (estimated widget height `330px` valid, `180px` error).
- Invalid YAML/config displays `.cm-chart-error` (`role="alert"`, heading `"Chart Config Error:"` + `<pre>` error message).
- **Pie & Doughnut enhancements (`chartPresentation.ts`):**
  - Disables built-in canvas legend and mounts an interactive `.chart-percentage-legend` button list (hidden when `options.plugins.legend.display === false`).
  - Layout responds to container width: `@container chart-layout (min-width: 420px)` places the vertical legend beside the plot (`grid-template-columns: minmax(0, 1fr) clamp(140px, 25%, 220px); gap: 20px`); narrower widths stack legend below in an auto-fit grid.
  - Clicking a legend item calls `toggleDataVisibility(index)` + `update()`, crossing out hidden items (`.is-hidden`) and dynamically recalculating remaining shares (`pieShares`: positive finite visible values, formatted with max 1 decimal place `%`).
  - When `showPercentages !== false`, draws centered `600 12px` percentage labels directly on slices whose sweep angle `>= 0.2 rad`, selecting `#000000` vs `#ffffff` text using sRGB relative luminance (`> 0.179` → black, else white).
  - Updates canvas `aria-label` with `"Pie chart. <name>: <pct>; ..."`.

### 6.3 Session-Verified Edit / Delete Actions (`chart-widget.ts`, `ChartActions.tsx`, `ChartEditorDialog.tsx`)

- In Write mode (`!readOnly`), mounts a top-right `⋯` menu button (`.chart-menu-trigger`, `32×32px`, fades in on container hover/focus-within or touch `@media (hover: none)`). Hidden in Read mode.
- Menu items: **Edit**, **Delete**.
- **Session & range verification (`currentRange(view)`):** Before opening the dialog, saving, or deleting, verifies:
  1. `container.isConnected` and `view.dom.isConnected`
  2. `!readOnly` and `editable`
  3. `isEditorSessionCurrent(view, this.sessionKey)` (prevents cross-document stale mutations)
  4. Live decoration at `view.posAtDOM(container)` matches in `chartWidgetField`, recomputing exact `opening.from..closing.to` and `bodyRange = opening.to + 1 .. closing.from`.
- **Edit dialog (`ChartEditorDialog`):**
  - Two tabs (`ArrowLeft/Right/Home/End` keyboard navigation): **Chart settings** (visual editor) and **YAML** (raw textarea). Opens on **YAML** automatically if source uses unsupported types, mixed dataset types, object data, or invalid YAML.
  - Visual controls: Chart type (`bar`/`line`/`area`/`pie`/`doughnut`), Title, `Show legend` checkbox, `Show percentages` checkbox (pie/doughnut only), Series add/rename/color/remove (`min 1`), Data rows add/label/numeric value/per-slice color (for `bar`/`pie`/`doughnut`)/remove (`min 1`), plus sticky 120ms-debounced live preview.
  - Validation: non-empty labels, finite numbers, non-negative values for pie/doughnut.
  - Auto-saves on close/Done when valid and modified. `updateDocument` re-verifies `currentRange` and `range.source === expectedSource`, then replaces **only the YAML body** (`range.bodyRange`, ensuring trailing `\n`), preserving original fences (`userEvent: 'input.chart'`, `isolateHistory: 'full'`).
- **Delete:** Removes `range.from..range.to`, sets caret to `range.from`, `userEvent: 'delete.chart'`, `isolateHistory: 'full'`, refocuses editor.

---

## 7. Slash Commands & Custom Templates (`DEC-022`)

Files: `slash-template-autocomplete.ts`, `editor-template-context.ts`, `src/lib/editorCommands.ts`, `src/features/builtin/editorContributions.ts`, `src/features/templates/application.ts`, `completion-theme.css`.

### 7.1 Activation & Context Guards

- Enabled in **both** `edit-render` (Markdown Write) and `edit-source` (Markdown Source **and** editable `text-source` Code files). Disabled in Read (`view`) mode.
- Autocompletion config: `activateOnTyping: true`, `icons: false`, `interactionDelay: 0`. **No command expands automatically without explicit user selection/acceptance.**
- **Trigger regex (`slashQuery`):** `/(?:^|\s)\/(?!\/)([^\r\n]*)$/u` on current line text before `context.pos`.
  - Requires `/` at start of line or immediately after whitespace.
  - Explicitly rejects `//` (code comments) and mid-token slashes like `https://example.com/a` or `src/lib/foo`.
- **File-kind & Markdown fence guard (`canInsertTemplateAt(state, from, to)`):**
  - Rejects if `readOnly`, `!editable`, or invalid range.
  - If `editorFileKindFacet === 'text-source'` (code files): returns **`true`** (literal insertion everywhere in code files).
  - If `editorFileKindFacet === 'markdown'`: runs `ensureSyntaxTree(state, to, 30)` and walks ancestors from `tree.resolveInner(from, 1)`; returns **`false`** if inside `FencedCode`, `IndentedCode`, or `InlineCode`.

### 7.2 Builtin Slash Commands (`slashTemplateCompletionSource`, `editorCommands.ts`)

Sorted ahead of custom templates (`boost: 50 - index`), case-insensitive prefix match (`label.startsWith(query)`), `filter: false`:

| Command | Display | Detail | Inserted Markdown Source | Caret Placement |
|---|---|---|---|---|
| `/heading` | `/heading` | `Insert a level 2 heading` | `## ` | End of insertion (`from + 3`) |
| `/checklist` | `/checklist` | `Insert an unchecked task` | `- [ ] ` | End of insertion (`from + 6`) |
| `/table` | `/table` | `Insert a two-column table` | `\| Column 1 \| Column 2 \|\n\| --- \| --- \|\n\|  \|  \|` (+ leading/trailing `\n` if not at line boundary) | Inside first body cell (`before.len + insert.len - 3`) |
| `/code` | `/code` | `Insert a fenced code block` | ```` ```text\n\n``` ```` (+ leading/trailing `\n` if needed) | On empty middle line (`before.len + indexOf('\n\n') + 1`) |
| `/chart` | `/chart` | `Insert a Markdown chart block` | Default `bar` chart fenced block (see below) | Outside closing fence (`before.len + insert.len + 2`) |
| `/chart-bar` | `/chart-bar` | `Insert a bar chart` | `type: bar` chart block | Outside closing fence |
| `/chart-line` | `/chart-line` | `Insert a line chart` | `type: line` chart block | Outside closing fence |
| `/chart-area` | `/chart-area` | `Insert a area chart` | `type: area` chart block | Outside closing fence |
| `/chart-pie` | `/chart-pie` | `Insert a pie chart` | `type: pie` chart block | Outside closing fence |
| `/chart-doughnut` | `/chart-doughnut` | `Insert a doughnut chart` | `type: doughnut` chart block | Outside closing fence |

Chart block template body:
````markdown
```chart
type: <kind>
data:
  labels: [A, B, C]
  datasets:
    - label: Series
      data: [3, 7, 5]
```
````
Chart block padding rule: prepends `\n` if not at start of line; appends `""` if followed by `\n\n`, `"\n"` if followed by `\n`, else `"\n\n"` — keeping caret cleanly outside the fence without adding redundant blank lines. In code files, chart commands insert their explicit Markdown source literally.

> [!NOTE]
> **Audit Note (Builtin Slash Inventory):** The current codebase implements **exactly the 10 builtin slash commands above** (`heading`, `checklist`, `table`, `code`, `chart`, `chart-bar`, `chart-line`, `chart-area`, `chart-pie`, `chart-doughnut`). Commands such as `/h1`–`/h6`, `/bullet`, `/numbered`, `/task`, `/quote`, and `/divider` are **not** present in `slash-template-autocomplete.ts` (heading levels, lists, tasks, and quotes are bound to keyboard shortcuts and the context menu). Keep all 10 existing commands intact in GPUI; only add extra slash aliases if explicitly requested.

### 7.3 Custom Template Discovery, Revision Revalidation & Insertion (`customTemplateCompletionSource`)

- **Matching rules (DEC-022):**
  - Parses namespace: `/^template(?:[:\s]+(.*)|$)/i` on lowercased `request.query`.
  - Also checks `namespacePrefix = 'template'.startsWith(request.query)` (so `/`, `/t`, `/te`, ..., `/template` list all saved templates).
  - Effective filter query:
    - `/template:foo` or `/template foo` → filters saved templates by `name.toLowerCase().startsWith("foo")`.
    - `/template` or partial prefix of `"template"` → lists all saved templates (`query = ""`).
    - `/foo` → direct case-insensitive prefix match `name.toLowerCase().startsWith("foo")`.
  - **Collision handling:** Every custom template uses `label: "template:" + item.name`, `displayLabel: item.name`, `detail: "Saved template"`. Builtin/template name collisions remain **separate visible choices**, with builtins boosted above custom templates and `/template:<name>` unambiguously filtering to saved templates.
- **Revision & state revalidation on accept:**
  1. Captures `session = context.state.facet(editorSessionKeyFacet)` when suggestions open.
  2. On selection, verifies `view.state.facet(editorSessionKeyFacet) === session`, then asynchronously calls `listCustomTemplates()`.
  3. On resolve, verifies `view.dom.isConnected`, `view.state.doc === state.doc`, `view.state.selection.eq(state.selection)`, and `sessionKey === session`. If any changed, aborts silently.
  4. Looks up `live = current.find(c => c.id === item.id)`. If missing, `live.revision !== item.revision`, or `live.name !== item.name`, aborts and announces: `"Template changed or was deleted. Open suggestions again."`.
  5. On IPC failure, announces: `"Could not load template. Try again."`.
- **Literal single-step undo insertion (`insertCustomTemplate`):**
  - Checks `canInsertTemplateAt(state, from, to)`.
  - Inserts `live.content` **literally** (no block newline padding, no placeholder expansion, no reformatting).
  - Places caret at `from + state.toText(content).length`.
  - Dispatches with `annotations: isolateHistory.of('full')` and `userEvent: 'input.template'`, then focuses view.

---

## 8. WikiLinks & Block References (`DEC-004`, `DEC-019`)

Files: `src/lib/wikilink/parser.ts`, `src/lib/wikilink/resolver.ts`, `wikilink-decoration.ts`, `wikilink-autocomplete.ts`, `wikilink-preview.ts`, `block-ref.ts`, `src/features/links/noteLinkServices.ts`, `src/components/editor/NoteLinkCandidates.tsx`, `src/App.tsx`, `src-tauri/src/application/services.rs`.

### 8.1 Syntax & Parsing (`src/lib/wikilink/parser.ts`)

- Regex: `/^\[\[([^\]#]+?)(?:#(?:\^([a-zA-Z0-9]+)|([^\]]+)))?\]\]$/`
- Supported forms:
  - `[[note]]` → `{ noteName: "note", fragment: null }`
  - `[[note.md]]` / `[[note.MD]]` → strips case-insensitive trailing `.md` and trims (`noteName: "note"`).
  - `[[note#Heading Text]]` → `{ noteName: "note", fragment: { type: "heading", value: "Heading Text" } }`
  - `[[note#^abc123]]` → `{ noteName: "note", fragment: { type: "block", value: "abc123" } }`
- Invalid forms returning `null`: `[[]]`, `[[   ]]`, `[[.md]]`, `[[#^abc]]`.
- **Audit Note (`[[note|alias]]`):** The current `parseWikilink` regex does **not** split on `|` for display aliases — `[[note|alias]]` is currently parsed with `noteName = "note|alias"`. If GPUI preserves exact compatibility, match `parser.ts`; if alias support is added later, coordinate with backend link indexing.

### 8.2 Code-Span / Fence Exclusion & Visual States (`wikilink-decoration.ts`, `wikilink-preview.ts`, `Editor.css`)

- **Code exclusion:**
  - `wikilink-preview.ts` (`tokenAtPosition`) walks the syntax tree from `from` and returns `null` if inside `FencedCode`, `IndentedCode`, or `InlineCode`.
  - **Audit Note:** `wikilink-decoration.ts` currently scans visible range text with `/\[\[([^\]]+)\]\]/g` without checking code syntax nodes. The GPUI implementation should enforce `FencedCode` / `IndentedCode` / `InlineCode` exclusion consistently across **both** decoration/click handling and hover preview!
- **Visual rendering (Write & Read modes):**
  - Replaces `[[`, `]]`, and `#fragment` (from `#` to before `]]`) with `EmptyWidget` + `atomicRanges`.
  - Marks visible `noteName` span (`matchStart + 2 .. noteNameEnd`) with:
    - **Resolved / Valid:** `.cm-wikilink` (`color: var(--color-link)`, underline `1px`, `underline-offset: 2px`, hover `--color-link-hover` + `2px` underline, `cursor: pointer`).
    - **Missing / Broken:** `.cm-wikilink cm-wikilink-broken` (`color: var(--color-danger, #ef4444)`, `text-decoration-style: dashed`, `cursor: not-allowed`).
    - **Ambiguous (2+ matches):** Currently receives `.cm-wikilink` (valid, since `candidates.length > 0`), while hover preview receives `{ ambiguous: true, candidates }` and click opens the candidate picker.
- **Status cache (`noteLinkServices.ts`):**
  - Bounded FIFO cache (`MAX_CACHED_LINK_STATUSES = 1000`), keyed by `JSON.stringify([collectionId, noteName])`.
  - Cache miss optimistically paints valid (`true`) and kicks off async `resolveCandidates`; on completion, verifies `!isDisposed`, `collectionId`, `sourcePath`, `sessionKey`, and `cacheEpoch` match before storing `candidates.length > 0` (or `false` on error) and dispatching `refreshWikilinkDecorations`.
  - Collection/filesystem mutations invoke `invalidateNoteLinkCache()`, clearing both status & preview caches, bumping `invalidationEpoch`, and notifying active views to refresh.

### 8.3 WikiLink Autocomplete (`wikilink-autocomplete.ts`)

- Active in Markdown Write (`edit-render`) only.
- Trigger: `context.matchBefore(/\[\[[^\]]*$/)`.
- Queries `noteLinkContext.searchIndex(collectionId, query, 20)` (`filter: false`), filters to `entryType === "file"`.
- Accepting inserts `[[${completion.label}]]` and moves caret to `from + 2 + label.length + 2`.

### 8.4 Hover & Keyboard Preview Popover (`wikilink-preview.ts`, `App.tsx`, `App.css`)

- **Mouse hover:** Hovering `.cm-wikilink` waits **`260ms`** before resolving and showing the popover anchored at `(rect.left, rect.bottom + 6)` (clamped inside viewport: `left ∈ [12, innerWidth - 332]`, `top ∈ [12, innerHeight - 252]`). Leaving waits **`120ms`** before hiding (cancelled if pointer moves into `.cm-wikilink-preview` or another `.cm-wikilink`).
- **Keyboard:** Pressing **`F1`** with caret on a wikilink (outside code) immediately opens the preview at caret coordinates; **`Escape`** dismisses it.
- **Preview cache (`noteLinkServices.ts`):** LRU of **`100`** entries, **`30,000 ms` TTL**, keyed by `[collectionId, folderRefRootPath ?? null, candidate.path]`. Stores first **8 lines**, truncated to **700 characters**.
- **Popover states (`.cm-wikilink-preview`, `width: min(320px, 100vw - 24px)`, `max-height: 232px`):**
  - **Resolved (1 candidate):** Header (`displayName` + close `×`), monospace `path`, `<pre>` preview snippet (`max-height: 150px`, selectable text).
  - **Missing (0 candidates):** Message `"This note is missing from the active collection."` + `"Create target note…"` primary button (launches New Note dialog prefilled with `noteName`).
  - **Ambiguous (2+ candidates):** `wikilink-preview.ts` emits `{ noteName, ambiguous: true, candidates: [{ displayName, path }] }`. *(Audit Note: `App.tsx` currently does not render a dedicated `<Show when={preview().ambiguous}>` branch; GPUI should render the candidate list clearly in the popover!)*
  - **Error:** `"Preview unavailable: <error>"` in `--color-danger`.

### 8.5 Click Navigation, Backend Ranking & Duplicate Candidate Picker (`DEC-004`, `DEC-019`)

- **Click activation (`wikilink-decoration.ts`):**
  - Read mode (`view`): plain left-click on `.cm-wikilink`.
  - Write mode (`edit-render`): **`Ctrl+Click`** (Windows/Linux) or **`Cmd+Click`** (macOS); plain click places caret normally.
- **Backend candidate resolution (`src-tauri/src/application/services.rs` `resolve_wikilink`):**
  - Queries SQLite link index + recursively scans all `FolderRef` roots in the collection (even if collapsed/unwatched), validating files within `NOTE_LINK_CANDIDATE_SCAN_CAP` and byte validation budget.
  - **Fail-closed:** Hitting the scan cap returns `Err("note_link_scan_incomplete: ...")` rather than partial results.
  - Deduplicates by canonical file identity.
  - **Deterministic ranking (DEC-004):** (1) same directory as `sourcePath`, (2) shortest relative/canonical path, (3) deterministic lexicographical tie-break.
- **Navigation outcomes & stale cancellation (`noteLinkServices.ts`, `App.tsx`):**
  - **1 candidate:** Auto-claims and opens immediately — directly via `openQuickCandidate` for collection files, or via the `FolderRef` watch/readiness handshake for `FolderRef` children — then calls `editorStore.navigateTo(fragment)` if present.
  - **2+ candidates (`NoteLinkCandidates.tsx`):** Opens modal `"Choose a note for [[<noteName>]]"` (`role="listbox"`):
    - Full keyboard navigation: `ArrowDown`, `ArrowUp`, `Home`, `End`, `Enter` to open, `Escape` or `Cancel` button settles `"cancelled"` (distinct from `"missing"` and restores editor focus).
    - Displays `displayName` + full `path` for every candidate in ranked order; disables buttons with `"Opening the selected note…"` while pending.
  - **0 candidates:** Emits `collectives:wikilink-missing` → opens Missing Link prompt offering to create the note.
  - **Error:** Emits `collectives:wikilink-error` → shows `"WikiLink lookup failed"` app notice.
  - **Stale guards:** Every navigation tracks `(contextId, requestId, navigationGeneration, collectionId, sessionKey, sourcePath, sourceEntryId, cacheEpoch)`. Switching notes, closing the editor, starting a newer link click, or invalidating the cache settles prior requests as `"stale"` without navigating.

### 8.6 Block References (`block-ref.ts`, `wikilink/resolver.ts`)

- **Syntax:** Trailing ` \^([a-zA-Z0-9]+)$` at the end of a line.
- **Visual decoration (`blockRefDecorationExtension` — Write & Read):**
  - When caret is **not** on the line: hides ` ^blockId` atomically (`EmptyWidget` + `atomicRanges`).
  - When caret **is** on the line: reveals ` ^blockId` with `.cm-block-ref-id` (styled subtle/muted).
- **Create & copy block link (`Mod-Shift-l`, Write mode only via `blockRefExtension`):**
  - If current line already ends with ` ^([a-zA-Z0-9]+)$`, reuses that ID.
  - Otherwise scans entire document for existing `/ \^([a-zA-Z0-9]+)/g` IDs, generates a unique **6-character** lowercase alphanumeric `[a-z0-9]` ID (`generateBlockId`), appends ` ^<id>` at `line.to`.
  - Copies `[[<currentFileName>#^<id>]]` to clipboard.
- **Fragment navigation (`navigateToFragment`):**
  - `type: "block"`: scans lines `1..doc.lines` for `/\^([a-zA-Z0-9]+)$/` matching `fragment.value`; moves caret to `line.from`, scrolls into view, focuses editor.
  - `type: "heading"`: scans lines `1..doc.lines` for `/^(#{1,6})\s+(.+)$/` where `match[2].trim() === fragment.value`; moves caret to `line.from`, scrolls into view, focuses editor.

---

## 9. GPUI Implementation Architecture Notes (Windows & Linux)

To achieve 100% behavioral parity in Rust GPUI without WebView/CodeMirror dependencies:

1. **Text Buffer & Transaction Model (`editor_core`):**
   - Use a UTF-8 rope (`ropey` or custom piece-tree/rope) with UTF-16 ↔ UTF-8 offset helpers for IPC compatibility (e.g., `pendingSearchPosition.columnUtf16`).
   - Model edits as atomic `Transaction { changes, selection, user_event, add_to_history, isolate_history }` with a transaction-filter pipeline (enforcing read-only barriers and `inlineFormattingExitExtension`).
   - History stack must support grouped vs `isolate_history = Full` boundaries (required by smart Enter, delimiter exit, smart URL paste, table edits, chart edits, template insertion, and document formatting).
2. **Incremental Parsing & Syntax Highlighting:**
   - **Markdown:** Use a CommonMark + GFM strikethrough + custom pipe-in-code-span GFM table parser producing byte-exact AST ranges for all `HeaderMark`, `EmphasisMark`, `StrikethroughMark`, `CodeMark`, `LinkMark`, `QuoteMark`, `ListMark`, `HorizontalRule`, `FencedCode`, and `Table` nodes, plus a line-level same-length draft projection for DEC-002.
   - **Code Languages:** Map all 94 canonical extensions + extra extensions/filenames (§4.1) to `tree-sitter` grammars (primary languages) + a lightweight Rust `SimpleStreamLexer` implementing the exact keyword/modifier/type/atom/builtin/comment/annotation specs for the 17 extra grammars (`HLSL`, `GLSL`, `WGSL`, `Zig`, `GDScript`, `Elixir`, `GraphQL`, `Terraform`, `Nix`, `Prisma`, `Solidity`, `Makefile`, `Batch`, `Dotenv`, etc.) and C# role refinements, emitting the exact 15 semantic token categories (§4.2).
3. **GPUI Rendering & Custom Inline/Block Elements:**
   - Maintain a **source-owned layout** where hidden markers (`EmptyWidget` equivalents) map display columns ↔ source byte offsets and register atomic caret-skip ranges when inactive/Read, while revealing markers on active selection intersection in Write mode.
   - **Fenced Code Blocks:** Render as native styled editor lines (selectable & editable directly) with an inline-block `CodeLanguageHeader` element (`28px`, copy button + 1500ms feedback + clipboard write) replacing inactive opening fences and height-0 collapse for inactive closing fences, freezing active-block expansion during pointer drag.
   - **Interactive Tables:** Render as a custom GPUI `TableBlockView` embedded in the editor flow, caching parsed `TableModel`s keyed by `(doc_version, syntax_tree_id)` with source-slice verification and offset shifting (DEC-018), enforcing `1–4` fit vs `5+` horizontal scroll, inline cell editor with shared `getDelimiterEdit`, and `160ms` hover-grace floating `+`/`−` controls.
   - **Charts:** Render natively in GPUI (`gpui::canvas` / path painting) supporting `bar`, `line`, `area`, `pie`, `doughnut`, WCAG luminance slice percentage labels, interactive toggleable percentage legend (`>= 420px` side-by-side grid), and the 2-tab `ChartEditorModal` (Visual + YAML) with session-verified body-only writes.
   - **Standalone HTML Preview (Windows & Linux):** Since GPUI renders natively without a browser DOM, standalone `.html`/`.htm` Read preview requires either an embedded sandboxed webview child surface (WebView2 on Windows, WebKitGTK on Linux with scripts/navigation/external network strictly disabled) OR an explicit sandboxed HTML renderer; must honor `sandbox=""` (no JS execution, no native IPC bridge, white background) and clean re-render on Render Refresh.
4. **Platform Parity Checklist (Windows & Linux):**
   - `Mod` maps to `Ctrl` on both Windows and Linux.
   - IME composition (`InputHandler` / preedit state) must suppress delimiter pairing and smart Enter while composing.
   - Native clipboard integration must preserve exact newlines/whitespace in code block copy and support smart URL paste on `Ctrl+V` and context menu Paste.
