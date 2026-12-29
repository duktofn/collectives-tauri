# Changelog

## [Unreleased]

**Version:** Unreleased
**Release date:** TBD

### Major changes

### Feature changes

### Bug fixes

## [0.0.2]

**Version:** 0.0.2
**Release date:** 2026-12-29

### Major changes

### Feature changes

- Upgrade Markdown table editing in Write mode to Obsidian-style borderless multi-line wrapping cell editing with `<br>` line-break support (`Shift+Enter`), arrow-key navigation across rows and adjacent blocks, drag-selection highlighting, and a toolbar **Delete table** button.
- Enable soft line wrapping and centered note-column width constraints in Source mode so long lines wrap cleanly and follow the centered editor width setting.

### Bug fixes

- Fix Write-mode keyboard navigation across blocks of different formats (such as headings and paragraphs) so Up/Down/Left/Right arrow keys move smoothly between lines, and pressing Backspace/Delete merges or removes empty lines cleanly without leaving behind a `"Type..."` placeholder.
- Fix text selection and deletion in Write mode so highlighting and pressing Backspace, Delete, Cut, or typing works consistently across active blocks, inactive rendered blocks, multi-block selections, `Ctrl+A`, and Markdown tables.
- Fix pressing Enter after a heading in Write mode so the new line starts cleanly as normal body text instead of staying styled as a heading.
- Fix `![[...]]` media embeds in Write mode so moving off or pressing Enter after an embed line renders the image immediately instead of keeping it as raw underlined link text.

## [0.0.1]

**Version:** 0.0.1
**Release date:** 2026-12-29

### Major changes

- Rewrite the entire Collectives desktop interface in native GPU-accelerated Rust using GPUI for Windows and Linux, eliminating WebView runtime dependencies while preserving all collections, notes, themes, custom templates, Quick Notes, and SQLite workspaces.

### Feature changes
- Add Obsidian-style clipboard paste for images, audio, and video files inside Markdown notes—automatically saving collision-free files locally, inserting `![[...]]` embeds, and registering pasted files into the active Collection—alongside inline Markdown media rendering and standalone in-app viewers/players for `.png`, `.webp`, `.jpeg`, `.jpg`, `.gif` (animated), `.mp3`, `.wav`, and `.mp4`.
- Add native in-app PDF rendering with multi-page scrolling, page navigation, zoom controls, and selectable/copyable text (`Ctrl+A`, `Ctrl+C`, double-click word select, right-click `Copy`/`Search`), plus interactive text selection and clipboard copy inside rendered standalone HTML previews.
- Add horizontal edge-fade indicators on overflowing sides of wide Markdown tables, horizontally scrollable charts, and the topbar open-file tab strip.
- Add in-file Search and Replace in the right sidebar (`Ctrl+Shift+F`), route `Ctrl+P` to focus the left sidebar `"Search Files…"` bar and `Ctrl+F` to focus the right sidebar `"Search in file…"` bar with an animated attention highlight, and update shortcuts (`Ctrl+R` Reload, `Ctrl+\` toggle left sidebar, `Ctrl+Shift+\` toggle right sidebar).
- Make the topbar Settings and Quick Notes buttons toggle open and closed with active visual states matching the sidebar toggles.
- Add a persisted Settings save-mode option under Settings → Behavior & Layout to switch between `Manual Apply` and `Save immediately`, rename the apply button to `Apply`, and remove its checkmark icon.
- Add a Windows system-wide `Ctrl+Shift+Q` global hotkey for Quick Notes, multi-select `Delete selected` and `Delete all` actions in the Quick Notes library, and automatic removal of empty Quick Notes when closing Quick Notes.
- Surface `Search`, `Cut`, `Copy`, and `Paste` in the editor right-click context menu when text is selected across Write, Read, Source, and Code modes.
- Render Markdown live while editing in Write mode using native GPUI components—combining real-time rendered paragraphs, lists, headings, task checkboxes, interactive tables, and YAML/JSON charts with active inline Markdown syntax reveal and whitespace-safe draft editing.
- Support native GPUI Read previews for standalone `.html`/`.htm` files, interactive bar/line/area/pie/doughnut charts with visual and YAML live-preview editing, fit-to-width 1–4 column tables (with horizontal scroll for 5+ columns), and syntax highlighting across 94 file extensions.
- Give every open-file tab an equal fixed width (default 160 px) and add a persisted `Tab width` slider (100–280 px) under Settings → Behavior so users can customize tab width without tabs shrinking or uneven widths.
- Expand programming-language syntax highlighting in both standalone code files and Markdown fenced code blocks: map previously unstyled highlight tags (atoms, standard/local/definition/special variables, regexes, escapes, operator keywords, namespaces, colors, units, diff tokens) and add first-class support for Zig, HLSL/ShaderLab/CG, GLSL, WGSL, GDScript, Elixir, GraphQL, Terraform/HCL, Nix, Prisma, Solidity, Makefile, Windows Batch, Dotenv, Svelte, Astro, JSONC, and Unity/.NET text assets (94 declared file-capability extensions with readable labels and icons).
- Place open-file tabs directly in the top title bar aligned with the editor span (with non-shrinking horizontal scroll), move `[Left Sidebar, Refresh]` to the top-left and `[Quick Notes, Right Sidebar, Settings]` before window controls on the top-right, and place the prominent Collection switcher at the bottom of the left sidebar (opening upward).
- Constrain Markdown tables to the text column width so 1–4 column tables fit cleanly without horizontal scrolling, enabling horizontal scroll only for 5+ column tables.
- Remove the app logo and name from the top title bar so the Collection switcher pill leads cleanly on the top left.
- Float the editor tab strip and top-right utility icons (icon-only Quick Notes on the left, Outline & Backlinks on the right, without the path breadcrumb) as compact floating islands over the full-height editor canvas, matching the bottom Refresh and mode-switcher islands.
- Refine the topbar, sidebar, and editor header into a cleaner, unified 40px-aligned layout: highlight the topbar Collection switcher with a distinct accent-tinted pill, replace ambiguous three-bar icons with distinct `panel-left`, `panel-right`, and `file-search` icons, simplify the editor tab strip into aligned pill tabs merged directly onto the editor canvas, and remove browser-style keyboard focus outlines across UI controls.
- Move the Collectives brand and collection switcher into the top window title bar (`WindowFrame`) so the sidebar devotes nearly all vertical space to the file tree.
- Restyle the editor tab strip in an Obsidian-inspired rounded-tab style and remove the Back/Forward arrow buttons from the tab bar (keyboard history shortcuts remain available).
- Hide inactive Markdown blockquote `>` markers in Write and Read modes (with nested quote indentation) while revealing them when editing the active quote line.
- Expand Markdown tables horizontally to display more columns cleanly, and refine hover `+`/`−` row and column controls with a leave grace delay, active row/column cell highlights, tooltips, and accent/danger hover styling.
- Add a floating bottom-left Refresh render button in render modes (Markdown Write/Read and HTML Read; hidden in Source) to cleanly re-render the current document or HTML preview without losing edits or undo history.
- Compact the sidebar header, collection switcher, and primary actions (New note, Quick Open, Search in notes) into a sleeker layout for more file-tree space, and keep the Files toolbar (add files, add folder, create group) pinned while scrolling.
- Replace the top editor header with a VS Code-style multi-tab bar per collection with file-type icons, active top-accent indicator, unsaved dirty dots, click-to-switch, close buttons, middle-click close, horizontal wheel scroll, and `Ctrl+W` close.
- Open Collectives immediately with a theme-aware boot splash and progressively hydrate background services (event listeners, custom fonts, filesystem watcher, entry validation, and recovery checks) within a 1-second maximum startup budget so the workspace and last note become interactive right away.
- Add visual indentation, nesting depth spacing, marker breathing room, and subtle vertical separation for bullet and ordered list items in Markdown Write and Read modes.
- Support Read (sandboxed rendered HTML preview) and Source modes for standalone `.html` and `.htm` files (skipping Write mode and keeping HTML unrendered inside Markdown notes).
- Continue Markdown task lists (`- [ ]` / `- [x]`) on Enter, exit cleanly on empty task items, and toggle checkboxes or convert lines to tasks with Ctrl+Enter (single and multi-line).
- Auto-close unclosed fenced code blocks (`` ``` `` / `~~~`) on Enter with the cursor placed inside the block, and insert aligned continuation lines in lists and blockquotes with Shift+Enter.
- Wrap selected Markdown text into `[text](url)` automatically when pasting an `http://` or `https://` URL via Ctrl+V or the context menu (outside code spans and blocks).
- Add keyboard shortcuts for inline code (`Ctrl+E`), Markdown links (`Ctrl+K`), heading levels (`Ctrl+1`–`Ctrl+6`, `Ctrl+0` to clear), line duplication (`Alt+Shift+Up/Down`), and `Tab`/`Shift+Tab` indentation inside fenced code blocks, code files, and multi-line lists.
- Preserve inner text selection and keep outer spaces outside markers when toggling inline formatting (`Ctrl+B`, `Ctrl+I`, `Ctrl+Shift+S`, `Ctrl+E`), unwrap marker-inclusive selections cleanly, number multi-line ordered lists sequentially, and switch list prefix types without stacking markers.
- Place New Quick Note at the top left and show the note library as one seamless full-width surface, with clear text and pointer cursors in both themes.
- Give Quick Notes one continuous surface with fewer controls, automatic saving and a bottom-left Delete action beside subtle save status.
- Open Quick Notes in a compact, independent companion window with a minimal draggable top area, native resizing, remembered position and an Always on top control always visible at the bottom right.
- Capture ideas in global Quick Notes; each new companion opening creates a focused blank note, with an existing-note list, automatic saving, derived titles and direct title editing by clicking the name.
- Review recovered Quick Note drafts and confirm permanent deletion; failed saves keep the companion open when closing it.
- Automatically close brackets and language-appropriate quotes in code files, wrap selections and remove empty pairs with Backspace.
- Show compact 12px VS Code Seti language and file-format icons in file navigation, Quick Open and the editor header, including Markdown, code, data and configuration files.
- Use saved templates in code files and discover them beside slash commands with `/name` or `/template:name`; `/template` also lists saved names.
- Insert bar, line, area, pie and doughnut chart source through named slash suggestions, including `/chart`.
- Save selected Markdown as a global custom template, manage templates in Settings, and insert literal content with case-insensitive `/template:name` suggestions and single-step Undo/Redo.
- Confirm template replacement, conflicting renames and permanent deletion; reject stale confirmations without overwriting newer changes.
- Resolve a unique WikiLink target directly; show matching paths in a keyboard-accessible chooser when several notes share a name, with a cancel option.
- Include matching Markdown notes from nested groups and collapsed FolderRefs.
- Show heading hash markers while editing a heading in Write mode, with Bold or Semi Bold text for all heading levels.
- Use the new Collectives logo in the title bar, welcome screen and Windows application icons, with reduced padding for a larger icon appearance.

- Added themed minus/plus controls for Line height and Font scale, with direct typing and keyboard adjustment.
- Removed the Shortcuts section from Settings.
- Click a code block's language label to copy its contents, with keyboard support and success/failure feedback.

### Bug fixes
- Fix PDF viewer scrolling across multi-page documents and eliminate stalled/infinite page loading by using a single-parse prioritized background worker with scroll-triggered lazy page rendering and graceful per-page error recovery.
- Preserve single newlines (`\n`) inside rendered Markdown paragraphs and blockquotes as visible line breaks (Obsidian-style soft breaks) without affecting code blocks, tables, headings, or lists.
- Require `Shift + Scroll` (or horizontal trackpad gestures) to scroll wide Markdown tables and charts horizontally so plain vertical wheel scrolling always scrolls the note smoothly.
- Isolate File Tree and Outline/Backlinks scroll wheel events so scrolling either sidebar never scrolls the open note underneath.
- Hide cluttered overlapping X-axis labels on multi-series charts when a legend is displayed and enable horizontal scrolling for wide charts.
- Place the Write-mode caret directly at the clicked character on the first click on an inactive Markdown block instead of jumping to the end of the line.
- Improve text selection highlight contrast across all built-in and custom themes so selected text remains legible in both dark and light modes.
- Fix Outline click scrolling so it glides directly to the target heading without overshooting or snapping back, and highlights/selects the destination heading text.
- Fix the collapsed hover-reveal sidebar failing to auto-retract when moving the pointer onto or clicking an open standalone HTML preview (`iframe`).
- Fix tab switching for non-Markdown files inside external folder references (such as `.html`, `.ts`, and `.json`) so clicking their tab switches cleanly without closing the editor.
- Fix standalone `.html`/`.htm` files not rendering immediately when opened from another open note; HTML files now open in Read preview with fresh content right away without toggling Source and Read.
- Render inline Markdown links (`[label](url)`) cleanly when inactive or in Read mode, and reveal their editable brackets and URL while the cursor is inside the link in Write mode.
- Keep collection overview file icons beside their names, with compact aligned rows and ellipsis for long titles and paths in both themes.
- Match slash suggestions to light and dark themes with readable labels and descriptions; show saved templates while typing `/t`, `/tem` and other partial template commands in Markdown and code files.
- Show an error rather than offering partial WikiLink choices when a bounded candidate scan cannot complete.
- Improve editing responsiveness in Markdown notes containing many tables and code blocks.
- Hide application-owned temporary files and backups from folder listings and filesystem change notifications.
- Keep drafts when their parent folder disappears and clean temporary files after failed saves.
- Require explicit disk-version checks for document writes.
- Treat committed saves as successful when backup cleanup fails, with a dismissible warning.
- Read mode prevents list continuation and table edits after switching from Write mode.
- Folder file highlighting follows the currently open document.
- Newly named Markdown picker files are created before being added to a collection.
- Typing a closing formatting marker no longer creates an extra pair when its opener is unmatched.

- Fixed Quick Open reverting to the previous note instead of opening the selected result.
- Improved code block spacing with more room below the content and a plain lowercase language label inset from the top-right corner.
- Fixed invisible empty bold formatting in Write mode. Bold, italic, strikethrough, and inline code now show editable Markdown delimiters while the cursor is inside, allowing normal typing and navigation past formatting boundaries, including in lists.
- Fixed bold, italic, and strikethrough losing their active preview when typing spaces before the closing markers. Leaving the formatted text now keeps those spaces outside the markers so the Markdown stays valid.
- Fixed Enter moving closing formatting markers into the next line or list item. Enter at the end of formatted text now finishes the formatting first, and empty formatting can be exited normally.

## [0.4.0]

**Version:** 0.4.0
**Release date:** 2026-10-17

### Major changes

- Refreshed Settings navigation and controls for a simpler, more consistent configuration experience.

### Feature changes

- Disabled browser DevTools and View Source shortcuts and native browser context menus in packaged builds, while retaining application menus and editing shortcuts.
- Reorganized Settings: Behavior is now a top-level tab, note layout is under Behavior, and custom font management is part of Appearance → Typography.
- Removed Files & Storage and its unsupported-file visibility preference.
- Unified all Settings dropdowns with the theme picker, including keyboard navigation and selected-option indicators.
- Replaced line height and font scale sliders with numeric inputs, and standardized Settings labels and typography.
- Added transitions when switching Settings tabs, with support for reduced motion.

### Bug fixes

- Fixed excessive space below Markdown dividers by removing extra padding and centering the rule within its line.
- Fixed intermittent Markdown heading rendering failures while typing, opening or switching files, and changing editor modes. Formatting now refreshes when background parsing completes.

## [0.3.0]

**Version:** 0.3.0
**Release date:** 2026-10-16

Changes since version 0.2.1.

### Major changes

- Rebuilt Appearance around Theme, Typography, Behavior, and Fonts, with interface, note, and code colors managed together in each theme.
- Introduced a custom theme library with Save new, Replace, duplicate palette detection, and protection against overwriting built-in themes.
- Refreshed the workspace with a theme-aware window frame, floating editor mode controls, softer panel borders, and improved sidebar behavior.

### Feature changes

- Added 18 theme presets: Pastel Dark, Pastel Light, Cerulean, Blues, Sicily, Ice & Butter, Desert Nights, Viola, Luigi, Cove, Pinheiro, Holst, Embers, Luna, Sunset, Violet Dusk, Ocean, and Marple.
- Added independent interface, note, and syntax color controls with resets for each group, including annotation, attribute, decorator, macro, and preprocessor colors.
- Added Java, C#, C++, Rust, and Python syntax previews.
- Added matching-word highlights with separate Code and Markdown settings.
- Added centered content columns with adjustable width and a full-width layout, including code/source views.
- Added sidebar hover reveal along the full left edge, an option to disable it, and opening/closing animations for the sidebar and reference panel.
- Added theme-aware window controls, window dragging, and double-click maximize/restore.
- Improved the theme picker with built-in/custom groups, palette previews, and selection indicators.
- Refined dark theme contrast and the Holst, Ice & Butter, Sicily, Viola, and Cove palettes; Blues now uses a dark background.
- Extended the editor to align with the bottom of the sidebar and moved Read, Write, and Source into floating icon controls.
- Replaced the saved-status label with an unsaved-change dot beside the file name.
- Moved Heading 1–3, Table, and Chart insertion into the context menu. Chart supports Bar, Line, Area, Pie, and Doughnut; clicking Chart directly inserts a Bar chart.
- Moved Copy path into the sidebar file menu and added its icon.
- Made context-menu Search open Search in notes with the selected text prefilled.
- Kept Copy, Cut, and Paste visible but disabled when unavailable.
- Added a slimmer 5px editor scrollbar with 24px padding at both ends.
- Made selected Settings tabs bold.
- Disabled line wrapping in Code/Source mode and enabled horizontal scrolling.
- Confirmed table controls operate on the indicated row or column: row + inserts immediately below, row − deletes that row, column + inserts immediately to the right, and column − deletes that column.
- Added a version-specific changelog.md to each release/<version>/ build folder.

### Bug fixes

- Fixed tables intermittently remaining as raw Markdown in Write mode after file switches while background parsing was still running.
- Fixed long code lines overflowing their block backgrounds in Read/Write; wrapped lines now stay inside the block and preserve cursor positioning.
- Fixed dialog loading failures in New Note, Find a note, and Search in notes.
- Fixed inconsistent sidebar hover reveal and incomplete pointer detection along the left edge.
- Fixed the sidebar expand button's focus ring being covered by the adjacent toolbar after sidebar toggles and horizontal scrolling in Code/Source mode.
- Fixed theme picker arrow alignment and dropdown clipping while scrolling.
- Separated syntax colors from Markdown colors to prevent note color changes from unexpectedly affecting code.
