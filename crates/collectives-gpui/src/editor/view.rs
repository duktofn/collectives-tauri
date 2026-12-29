//! Unified GPUI `EditorView` supporting Markdown (`EditRender` real-time Write,
//! `View` Read, `EditSource` Source), standalone `.html`/`.htm` (`View` Read preview
//! + `EditSource` Source), and 94+ code/text languages (`EditSource` & read-only `View`).
//!
//! Built directly on `gpui-component` primitives:
//! - `TextView::markdown` (`FrontmatterPlugin`, `ChartMarkdownPlugin`, `raw_html(false)`,
//!   `code_block_actions`, `on_task_toggle`, `on_link_click`)
//! - `TextView::html` (standalone HTML sandboxed Read preview)
//! - `BarChart` / `LineChart` / `AreaChart` / `PieChart` (via `ChartBlockView`)
//! - `Table` / `TableHeader` / `TableBody` / `TableRow` / `TableHead` / `TableCell` (via `InteractiveTableWidget`)
//! - `Editor` / `EditorState` + `InputHighlighter` (`syntect` + 17 custom grammars + live Markdown decorations)
//! - `NativeMenu` (9-item right-click context menu)
//! - `Button` (bottom-right floating `EditorModeSwitcher`)
//! - `Scrollbar` (custom vertical scrollbar)

use crate::actions::{
    ContentSearch, CycleEditorMode, FormatDocument, InsertChart, InsertCodeBlock, InsertLink,
    InsertTable, RefreshRender, SaveDocument, SetHeading0, SetHeading1, SetHeading2, SetHeading3,
    SetHeading4, SetHeading5, SetHeading6, ToggleBold, ToggleBulletList, ToggleInlineCode,
    ToggleItalic, ToggleOrderedList, ToggleStrikethrough, ToggleTaskList,
};
use crate::editor::chart::{ChartBlockView, ChartWidgetEvent};
use crate::editor::commands::{
    LinePrefixKind, TextEditResult, can_format_document, clamp_char_boundary, code_bracket_edit,
    code_symmetric_backspace, duplicate_lines, format_document_source, handle_smart_enter,
    in_fenced_code_body, indent_code_selection, indent_list_item, insert_markdown_link,
    insert_soft_continuation_newline, is_inside_fenced_code, markdown_asymmetric_backspace,
    markdown_asymmetric_delete, markdown_delimiter_edit, move_lines, smart_url_paste,
    toggle_code_block, toggle_heading_level, toggle_line_prefix, toggle_task_list, toggle_wrap,
};
use crate::editor::highlight::{
    collectives_highlighter_factory, resolve_language_for_path, syntect_language_token,
    uses_custom_highlighter,
};
use crate::editor::html_preview::{HtmlPreviewDocument, HtmlSelectionState};
use crate::editor::markdown::{
    MarkdownBlock, MarkdownBlockKind, MarkdownTextViewHooks,
    build_live_markdown_decorations_with_theme, build_markdown_text_view_cached,
    dedent_list_item_for_render, extract_outline_headings, normalize_draft_on_exit,
    parse_markdown_blocks,
};
use crate::editor::media::{InlineMediaEmbedEvent, InlineMediaEmbedView, MediaViewerView};
use crate::editor::media_paste::{
    MediaEmbedKind, MediaEmbedSpec, extract_clipboard_media, extract_inline_media_embeds,
    resolve_media_embed_path, save_pasted_media,
};
use crate::editor::pdf_view::{PdfView, PdfViewEvent};
use crate::editor::slash_menu::{
    BuiltinSlashCommand, CustomTemplateEntry, SlashMenuItem, SlashMenuItemKind, SlashQuery,
    apply_builtin_slash_command, apply_custom_template_insertion, detect_slash_query,
    filter_slash_items, validate_custom_template_revision,
};
use crate::editor::table::{InteractiveTableWidget, TableWidgetEvent};
use crate::editor::wikilink::{
    WIKILINK_URI_PREFIX, WikiLinkPreviewData, WikiLinkStatus, WikiLinkToken, decode_wikilink_href,
    find_fragment_line, preprocess_markdown_for_text_view,
};
use crate::shell::icons::UiIcon;
use crate::types::{
    DocumentFileKind, EditorMode, OutlineHeading, ThemeTokens, WikiLinkFragment, is_html_file_path,
    is_html_preview_mode,
};
use gpui_kit::base::TextSelection;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Backspace as InputBackspace, Copy as InputCopy, Cut as InputCut, Delete as InputDelete, Editor,
    EditorState, Enter as InputEnter, InputEvent, MoveDown, MoveLeft, MoveRight, MoveUp,
    Paste as InputPaste, SelectAll as InputSelectAll, Textarea, TextareaState,
};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, ClipboardItem, Context, Div, Entity,
    EventEmitter, FocusHandle, Focusable, Font, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Render, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TextRun, Window, div, list, point, prelude::FluentBuilder as _, px, relative,
    transparent_black,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

gpui_kit::actions!(
    collectives_editor_menu,
    [
        SaveSelectionAsTemplate,
        InsertChartBar,
        InsertChartLine,
        InsertChartArea,
        InsertChartPie,
        InsertChartDoughnut,
    ]
);

/// Events emitted by `EditorView` for consumption by the shell/session layer.
#[derive(Debug, Clone)]
pub enum EditorViewEvent {
    ContentChanged {
        session_key: String,
        content: String,
    },
    ModeChanged {
        mode: EditorMode,
    },
    SaveRequested,
    WikiLinkClicked {
        token: WikiLinkToken,
    },
    SearchInNotesRequested {
        query: String,
    },
    SaveSelectionAsTemplateRequested {
        content: String,
    },
    EditChartRequested {
        session_key: String,
        block_range: Range<usize>,
        yaml_range: Range<usize>,
        yaml: String,
    },
    MediaFilesPasted {
        paths: Vec<String>,
    },
    OpenMediaPathRequested {
        path: String,
    },
    Notice {
        message: String,
    },
}

/// Allowed mode buttons for the floating bottom-right `EditorModeSwitcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeButtonSpec {
    pub mode: EditorMode,
    pub label: &'static str,
}

/// Exact mode-button visibility rules from `EditorModeSwitcher.tsx`.
pub fn available_modes_for(
    file_kind: DocumentFileKind,
    path: Option<&str>,
    read_only: bool,
) -> Vec<ModeButtonSpec> {
    if file_kind.is_media() {
        return vec![ModeButtonSpec {
            mode: EditorMode::View,
            label: "View",
        }];
    }
    if file_kind == DocumentFileKind::Pdf {
        return vec![ModeButtonSpec {
            mode: EditorMode::View,
            label: "Read",
        }];
    }
    if file_kind == DocumentFileKind::TextSource {
        if is_html_file_path(path) {
            if read_only {
                vec![ModeButtonSpec {
                    mode: EditorMode::View,
                    label: "Read",
                }]
            } else {
                vec![
                    ModeButtonSpec {
                        mode: EditorMode::View,
                        label: "Read",
                    },
                    ModeButtonSpec {
                        mode: EditorMode::EditSource,
                        label: "Source",
                    },
                ]
            }
        } else {
            vec![ModeButtonSpec {
                mode: EditorMode::EditSource,
                label: "Source",
            }]
        }
    } else if read_only {
        vec![ModeButtonSpec {
            mode: EditorMode::View,
            label: "Read",
        }]
    } else {
        vec![
            ModeButtonSpec {
                mode: EditorMode::View,
                label: "Read",
            },
            ModeButtonSpec {
                mode: EditorMode::EditRender,
                label: "Write",
            },
            ModeButtonSpec {
                mode: EditorMode::EditSource,
                label: "Source",
            },
        ]
    }
}

/// Exact initial mode rule on file open (`documentSession.ts`).
pub fn initial_mode_for_document(
    file_kind: DocumentFileKind,
    path: Option<&str>,
    read_only: bool,
    last_markdown_mode: EditorMode,
) -> EditorMode {
    if read_only {
        return EditorMode::View;
    }
    match file_kind {
        DocumentFileKind::Image
        | DocumentFileKind::Audio
        | DocumentFileKind::Video
        | DocumentFileKind::Pdf => EditorMode::View,
        DocumentFileKind::TextSource => {
            if is_html_file_path(path) {
                EditorMode::View
            } else {
                EditorMode::EditSource
            }
        }
        DocumentFileKind::Markdown => last_markdown_mode,
    }
}

/// Whether the Render Refresh button should be visible (`App.tsx` `isRenderMode`).
pub fn is_render_refresh_visible(
    file_kind: Option<DocumentFileKind>,
    path: Option<&str>,
    mode: EditorMode,
) -> bool {
    if path.is_none() {
        return false;
    }
    (file_kind == Some(DocumentFileKind::Markdown) && mode != EditorMode::EditSource)
        || is_html_preview_mode(file_kind, path, mode)
        || file_kind == Some(DocumentFileKind::Pdf)
}

#[derive(Debug, Clone)]
struct UndoEntry {
    source: String,
    selection: Range<usize>,
}

/// Maximum block count measured eagerly via `ListState::measure_all()` so the vertical
/// scrollbar thumb faithfully reflects exact full-file length from frame 1.
/// Documents exceeding this limit fall back to a content-derived uniform height estimate.
pub const MEASURE_ALL_BLOCK_LIMIT: usize = 400;

/// Heuristic height (px) for a single Markdown block used when estimating scrollbar length
/// for huge documents exceeding `MEASURE_ALL_BLOCK_LIMIT`.
pub fn estimate_block_height(kind: &MarkdownBlockKind) -> f32 {
    match kind {
        MarkdownBlockKind::Heading { level: 1, .. } => 64.0,
        MarkdownBlockKind::Heading { level: 2, .. } => 48.0,
        MarkdownBlockKind::Heading { .. } => 36.0,
        MarkdownBlockKind::Table(t) => (40.0 + t.rows.len() as f32 * 36.0).clamp(80.0, 600.0),
        MarkdownBlockKind::Chart { .. } => 320.0,
        MarkdownBlockKind::MediaEmbed(spec) => match spec.kind {
            MediaEmbedKind::Audio => 108.0,
            MediaEmbedKind::Video => 360.0,
            MediaEmbedKind::Image | MediaEmbedKind::Gif => 320.0,
        },
        MarkdownBlockKind::FencedCode { .. } | MarkdownBlockKind::Frontmatter => 140.0,
        MarkdownBlockKind::Blockquote { .. } => 56.0,
        MarkdownBlockKind::ListItem { .. } => 32.0,
        _ => 44.0,
    }
}

/// Content-derived average block height (px) for proportional initial scrollbars on huge files.
pub fn estimate_average_block_height(blocks: &[MarkdownBlock]) -> f32 {
    if blocks.is_empty() {
        return 44.0;
    }
    let sum: f32 = blocks.iter().map(|b| estimate_block_height(&b.kind)).sum();
    (sum / blocks.len() as f32).clamp(24.0, 240.0)
}

fn build_block_list_state(blocks: &[MarkdownBlock]) -> (ListState, bool) {
    let item_count = blocks.len() + 1;
    if item_count <= MEASURE_ALL_BLOCK_LIMIT {
        (
            ListState::new(item_count, ListAlignment::Top, px(300.0)).measure_all(),
            true,
        )
    } else {
        let est = estimate_average_block_height(blocks);
        (
            ListState::new(item_count, ListAlignment::Top, px(300.0))
                .with_uniform_item_height(px(est)),
            false,
        )
    }
}

/// Smooth Outline/jump scroll animation duration (`200ms`).
pub const SMOOTH_SCROLL_DURATION: Duration = Duration::from_millis(200);

/// Cubic ease-out interpolation (`1 - (1 - t)^3`) for responsive Outline scrolling.
pub fn smooth_scroll_ease_out(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Clamp a saved `ListOffset` safely to the new virtualized block count so in-place edits
/// (such as saving a chart) never snap back to the top of the document.
pub fn clamp_preserved_list_offset(offset: ListOffset, item_count: usize) -> ListOffset {
    if item_count == 0 {
        return ListOffset {
            item_ix: 0,
            offset_in_item: px(0.0),
        };
    }
    let clamped_ix = offset.item_ix.min(item_count.saturating_sub(1));
    ListOffset {
        item_ix: clamped_ix,
        offset_in_item: if clamped_ix == offset.item_ix {
            offset.offset_in_item
        } else {
            px(0.0)
        },
    }
}

/// Interpolate a virtualized `ListState` scroll position between `start` and `target_item_ix`.
pub fn interpolate_list_scroll(
    start_item_ix: usize,
    start_offset_px: f32,
    target_item_ix: usize,
    t: f32,
    avg_item_height: f32,
) -> (usize, f32) {
    let eased = smooth_scroll_ease_out(t);
    if eased >= 1.0 {
        return (target_item_ix, 0.0);
    }
    let avg = avg_item_height.max(16.0);
    let start_pos = start_item_ix as f32 + (start_offset_px / avg);
    let target_pos = target_item_ix as f32;
    let current = (start_pos + (target_pos - start_pos) * eased).max(0.0);
    let ix = current.floor() as usize;
    let frac_px = (current - ix as f32) * avg;
    (ix, frac_px)
}

/// Compute the exact clamped pixel Y scroll destination for an Outline jump so the
/// animation never overshoots past the document bottom (`max_scroll_y`) and snaps back.
pub fn compute_clamped_scroll_target_y(
    raw_item_top_y: f32,
    max_scroll_y: f32,
    top_margin_px: f32,
) -> f32 {
    let desired = (raw_item_top_y - top_margin_px).max(0.0);
    desired.clamp(0.0, max_scroll_y.max(0.0))
}

/// Monotonically interpolate a pixel-space scroll Y coordinate from `start_y` to `target_y`
/// with cubic ease-out and strict clamping to `[min(start_y, target_y), max(start_y, target_y)]`
/// so smooth scrolling NEVER overshoots or snaps back.
pub fn interpolate_scroll_y(start_y: f32, target_y: f32, t: f32) -> f32 {
    let eased = smooth_scroll_ease_out(t);
    if eased >= 1.0 {
        return target_y;
    }
    let y = start_y + (target_y - start_y) * eased;
    let lo = start_y.min(target_y);
    let hi = start_y.max(target_y);
    y.clamp(lo, hi)
}

/// Compute the UTF-8 byte range of the visible heading title inside a raw heading block
/// (excluding leading `# ` ATX hashes and optional closing ` ##` hashes).
pub fn heading_title_range_in_block(raw_block: &str) -> Range<usize> {
    if raw_block.is_empty() {
        return 0..0;
    }
    let first_line_end = raw_block
        .find('\n')
        .map(|nl| {
            if nl > 0 && raw_block.as_bytes()[nl - 1] == b'\r' {
                nl - 1
            } else {
                nl
            }
        })
        .unwrap_or(raw_block.len());
    let line = &raw_block[..first_line_end];
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    let hash_start = i;
    while i < bytes.len() && bytes[i] == b'#' && (i - hash_start) < 6 {
        i += 1;
    }
    if i > hash_start && (i == bytes.len() || bytes[i] == b' ' || bytes[i] == b'\t') {
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        // Strip optional ATX closing hash sequence (` ##`) preceded by whitespace
        let mut end = line.len();
        let trimmed_end = line[..end].trim_end_matches([' ', '\t']).len();
        let without_hashes = line[..trimmed_end].trim_end_matches('#').len();
        if without_hashes < trimmed_end
            && (without_hashes == i
                || matches!(
                    line.as_bytes().get(without_hashes.saturating_sub(1)),
                    Some(b' ' | b'\t')
                ))
        {
            end = line[..without_hashes].trim_end_matches([' ', '\t']).len();
        } else {
            end = trimmed_end;
        }
        let start = i.min(end);
        return clamp_char_boundary(raw_block, start)..clamp_char_boundary(raw_block, end);
    }

    // Setext heading or plain line fallback: select the trimmed first line
    let lead = line.len() - line.trim_start().len();
    let tail = line.trim_end().len();
    let start = lead.min(tail);
    clamp_char_boundary(raw_block, start)..clamp_char_boundary(raw_block, tail)
}

/// Mapping between the visible rendered text of an inactive Markdown block and exact
/// UTF-8 char-boundary byte offsets in the block's raw Markdown source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualMarkdownMap {
    pub visible_text: String,
    /// Sorted `(visible_byte_offset, raw_source_byte_offset)` pairs for every char boundary,
    /// ending with `(visible_text.len(), end_raw_offset)`.
    pub char_map: Vec<(usize, usize)>,
}

impl VisualMarkdownMap {
    /// Map a UTF-8 byte offset inside `self.visible_text` to the corresponding char-boundary
    /// byte offset inside the raw Markdown block source.
    pub fn raw_offset_for_visible(&self, visible_offset: usize) -> usize {
        if self.char_map.is_empty() {
            return 0;
        }
        match self
            .char_map
            .binary_search_by_key(&visible_offset, |&(vis, _)| vis)
        {
            Ok(idx) => self.char_map[idx].1,
            Err(0) => self.char_map[0].1,
            Err(idx) if idx >= self.char_map.len() => self.char_map.last().unwrap().1,
            Err(idx) => self.char_map[idx - 1].1,
        }
    }

    /// Map a non-empty UTF-8 byte span `vis_start..vis_end` inside `self.visible_text` to the
    /// exact inclusive raw byte span in `raw_block`, stopping right after the last selected
    /// visible character (so closing Markdown delimiters like `**` are never half-captured).
    pub fn raw_range_for_visible_span(
        &self,
        raw_block: &str,
        vis_start: usize,
        vis_end: usize,
    ) -> Range<usize> {
        let start = clamp_char_boundary(raw_block, self.raw_offset_for_visible(vis_start));
        if vis_end <= vis_start {
            return start..start;
        }
        let clamped_vis_end = clamp_char_boundary(&self.visible_text, vis_end);
        if let Some((last_vis, last_ch)) =
            self.visible_text[..clamped_vis_end].char_indices().last()
        {
            let last_raw = self.raw_offset_for_visible(last_vis);
            let end = clamp_char_boundary(
                raw_block,
                (last_raw + last_ch.len_utf8()).min(raw_block.len()),
            );
            return start..end.max(start);
        }
        let end = clamp_char_boundary(raw_block, self.raw_offset_for_visible(clamped_vis_end));
        start..end.max(start)
    }
}

fn find_inline_closing(s: &str, delim: &str, require_word_boundary: bool) -> Option<usize> {
    let bytes = s.as_bytes();
    let dlen = delim.len();
    let mut pos = 0usize;
    while pos + dlen <= bytes.len() {
        if bytes[pos] == b'\\' {
            pos += 2;
            continue;
        }
        if s[pos..].starts_with(delim) && pos > 0 {
            if require_word_boundary {
                let after_ok = s[pos + dlen..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric());
                if !after_ok {
                    pos += dlen;
                    continue;
                }
            }
            return Some(pos);
        }
        let ch = s[pos..].chars().next()?;
        pos += ch.len_utf8();
    }
    None
}

fn append_literal_mapped(
    slice: &str,
    base_offset: usize,
    visible: &mut String,
    map: &mut Vec<(usize, usize)>,
) {
    for (rel, ch) in slice.char_indices() {
        map.push((visible.len(), base_offset + rel));
        visible.push(ch);
    }
}

fn append_inline_visible(
    raw: &str,
    base_offset: usize,
    visible: &mut String,
    map: &mut Vec<(usize, usize)>,
) {
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &raw[i..];
        let b = bytes[i];

        // Backslash escape for ASCII punctuation (`\*`, `\[`, etc.)
        if b == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
            let ch = bytes[i + 1] as char;
            map.push((visible.len(), base_offset + i + 1));
            visible.push(ch);
            i += 2;
            continue;
        }

        // Inline code span (`` `code` `` or ```` ``code`` ````)
        if b == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            let after_open = i + ticks;
            let delim = &raw[i..after_open];
            if let Some(close_rel) = raw[after_open..].find(delim)
                && close_rel > 0
            {
                let inner = &raw[after_open..after_open + close_rel];
                append_literal_mapped(inner, base_offset + after_open, visible, map);
                i = after_open + close_rel + ticks;
                continue;
            }
        }

        // WikiLink `[[Target|Alias]]` or `[[Target]]`
        if rest.starts_with("[[")
            && let Some(close_rel) = raw[i + 2..].find("]]")
        {
            let inner = &raw[i + 2..i + 2 + close_rel];
            if !inner.is_empty() && !inner.contains('\n') {
                if let Some(pipe_rel) = inner.find('|') {
                    let alias = &inner[pipe_rel + 1..];
                    append_literal_mapped(alias, base_offset + i + 2 + pipe_rel + 1, visible, map);
                } else {
                    append_literal_mapped(inner, base_offset + i + 2, visible, map);
                }
                i += 2 + close_rel + 2;
                continue;
            }
        }

        // Markdown image `![alt](url)` or link `[label](url)`
        if (b == b'!' && rest.starts_with("![")) || b == b'[' {
            let open_bracket = if b == b'!' { i + 1 } else { i };
            if let Some(close_bracket_rel) = raw[open_bracket + 1..].find("](") {
                let close_bracket = open_bracket + 1 + close_bracket_rel;
                if let Some(close_paren_rel) = raw[close_bracket + 2..].find(')') {
                    let label = &raw[open_bracket + 1..close_bracket];
                    append_inline_visible(label, base_offset + open_bracket + 1, visible, map);
                    i = close_bracket + 2 + close_paren_rel + 1;
                    continue;
                }
            }
        }

        // Emphasis / strong / strikethrough (`***`, `___`, `**`, `__`, `~~`, `*`, `_`)
        let mut matched_delim = false;
        for &(delim, word_bound) in &[
            ("***", false),
            ("___", true),
            ("**", false),
            ("__", true),
            ("~~", false),
            ("*", false),
            ("_", true),
        ] {
            if rest.starts_with(delim) {
                let prev_ok = !word_bound
                    || raw[..i]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !c.is_alphanumeric());
                if prev_ok
                    && let Some(close_rel) =
                        find_inline_closing(&raw[i + delim.len()..], delim, word_bound)
                {
                    let inner_start = i + delim.len();
                    let inner = &raw[inner_start..inner_start + close_rel];
                    append_inline_visible(inner, base_offset + inner_start, visible, map);
                    i = inner_start + close_rel + delim.len();
                    matched_delim = true;
                    break;
                }
            }
        }
        if matched_delim {
            continue;
        }

        // Ordinary UTF-8 character
        let ch = rest.chars().next().unwrap();
        map.push((visible.len(), base_offset + i));
        visible.push(ch);
        i += ch.len_utf8();
    }
}

/// Strip leading list marker (`- `, `* `, `+ `, `1. `, `1) `) and optional task checkbox
/// (`[ ] ` / `[x] `) from a list item line, returning the byte offset where item text begins.
fn list_item_text_start_in_line(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i < bytes.len() && matches!(bytes[i], b'-' | b'*' | b'+') {
        i += 1;
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    } else {
        let digit_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i > digit_start && i < bytes.len() && matches!(bytes[i], b'.' | b')') {
            i += 1;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
        } else {
            return digit_start;
        }
    }

    // Optional GFM task list checkbox `[ ] ` / `[x] ` / `[X] `
    if i + 3 <= bytes.len()
        && bytes[i] == b'['
        && matches!(bytes[i + 1], b' ' | b'x' | b'X')
        && bytes[i + 2] == b']'
        && (i + 3 == bytes.len() || matches!(bytes[i + 3], b' ' | b'\t'))
    {
        i += 3;
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    i
}

/// Strip leading blockquote markers (`> `, `> > `) from a line, returning the byte offset
/// where the quoted content begins.
fn blockquote_text_start_in_line(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    loop {
        let mut j = i;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'>' {
            j += 1;
            if j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            i = j;
        } else {
            break;
        }
    }
    i
}

/// Build a bidirectional visual-to-raw-source character map for an inactive rendered Markdown block.
pub fn build_visual_markdown_map(raw_block: &str, kind: &MarkdownBlockKind) -> VisualMarkdownMap {
    let mut visible = String::with_capacity(raw_block.len());
    let mut map: Vec<(usize, usize)> = Vec::with_capacity(raw_block.len() + 1);

    match kind {
        MarkdownBlockKind::Heading { .. } => {
            let title_range = heading_title_range_in_block(raw_block);
            append_inline_visible(
                &raw_block[title_range.clone()],
                title_range.start,
                &mut visible,
                &mut map,
            );
            map.push((visible.len(), title_range.end));
            VisualMarkdownMap {
                visible_text: visible,
                char_map: map,
            }
        }
        MarkdownBlockKind::ListItem { indent_spaces } => {
            let lines = crate::editor::commands::all_line_bounds(raw_block);
            let mut end_raw = raw_block.len();
            for (line_ix, &(ls, le)) in lines.iter().enumerate() {
                if line_ix > 0 {
                    map.push((visible.len(), ls.saturating_sub(1)));
                    visible.push('\n');
                }
                let line = &raw_block[ls..le];
                let rel_start = if line_ix == 0 {
                    list_item_text_start_in_line(line)
                } else {
                    line.bytes()
                        .take(indent_spaces + 2)
                        .take_while(|&b| b == b' ' || b == b'\t')
                        .count()
                };
                append_inline_visible(&line[rel_start..], ls + rel_start, &mut visible, &mut map);
                end_raw = le;
            }
            map.push((visible.len(), end_raw));
            VisualMarkdownMap {
                visible_text: visible,
                char_map: map,
            }
        }
        MarkdownBlockKind::Blockquote { .. } => {
            let lines = crate::editor::commands::all_line_bounds(raw_block);
            let mut end_raw = raw_block.len();
            for (line_ix, &(ls, le)) in lines.iter().enumerate() {
                if line_ix > 0 {
                    map.push((visible.len(), ls.saturating_sub(1)));
                    visible.push('\n');
                }
                let line = &raw_block[ls..le];
                let rel_start = blockquote_text_start_in_line(line);
                append_inline_visible(&line[rel_start..], ls + rel_start, &mut visible, &mut map);
                end_raw = le;
            }
            map.push((visible.len(), end_raw));
            VisualMarkdownMap {
                visible_text: visible,
                char_map: map,
            }
        }
        MarkdownBlockKind::FencedCode { .. } | MarkdownBlockKind::Frontmatter => {
            let lines = crate::editor::commands::all_line_bounds(raw_block);
            let is_closed = match kind {
                MarkdownBlockKind::FencedCode { closed, .. } => *closed,
                MarkdownBlockKind::Frontmatter => lines.len() >= 2,
                _ => false,
            };
            let body_lines = if lines.len() >= 2 && is_closed {
                &lines[1..lines.len() - 1]
            } else if lines.len() >= 2 {
                &lines[1..]
            } else {
                &lines[..]
            };
            let mut end_raw = body_lines
                .first()
                .map(|&(ls, _)| ls)
                .unwrap_or(raw_block.len());
            for (line_ix, &(ls, le)) in body_lines.iter().enumerate() {
                if line_ix > 0 {
                    map.push((visible.len(), ls.saturating_sub(1)));
                    visible.push('\n');
                }
                append_literal_mapped(&raw_block[ls..le], ls, &mut visible, &mut map);
                end_raw = le;
            }
            map.push((visible.len(), end_raw));
            VisualMarkdownMap {
                visible_text: visible,
                char_map: map,
            }
        }
        _ => {
            let lines = crate::editor::commands::all_line_bounds(raw_block);
            let mut end_raw = raw_block.len();
            for (line_ix, &(ls, le)) in lines.iter().enumerate() {
                if line_ix > 0 {
                    map.push((visible.len(), ls.saturating_sub(1)));
                    visible.push('\n');
                }
                append_inline_visible(&raw_block[ls..le], ls, &mut visible, &mut map);
                end_raw = le;
            }
            map.push((visible.len(), end_raw));
            VisualMarkdownMap {
                visible_text: visible,
                char_map: map,
            }
        }
    }
}

/// Kind of entry in the editor right-click context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorContextMenuItemKind {
    Search,
    Cut,
    Copy,
    Paste,
    SaveTemplate,
    SelectAll,
    Separator,
    HeadingSubmenu,
    Table,
    ChartSubmenu,
}

/// Pure, testable specification of an editor right-click context menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorContextMenuItemSpec {
    pub label: &'static str,
    pub disabled: bool,
    pub kind: EditorContextMenuItemKind,
}

/// Build the structured right-click context menu items for the editor.
///
/// When `has_selection` is true, surfaces **Search**, **Cut**, **Copy**, **Paste**
/// directly at the top of the menu in that exact order, disabling mutating actions
/// (`Cut`, `Paste`) in read-only / Read mode while keeping `Search` and `Copy` enabled.
pub fn build_context_menu_spec(
    has_selection: bool,
    editable: bool,
    is_md_editable: bool,
) -> Vec<EditorContextMenuItemSpec> {
    let mut items = Vec::new();
    if has_selection {
        items.push(EditorContextMenuItemSpec {
            label: "Search",
            disabled: false,
            kind: EditorContextMenuItemKind::Search,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Cut",
            disabled: !editable,
            kind: EditorContextMenuItemKind::Cut,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Copy",
            disabled: false,
            kind: EditorContextMenuItemKind::Copy,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Paste",
            disabled: !editable,
            kind: EditorContextMenuItemKind::Paste,
        });
        items.push(EditorContextMenuItemSpec {
            label: "",
            disabled: false,
            kind: EditorContextMenuItemKind::Separator,
        });
        if editable {
            items.push(EditorContextMenuItemSpec {
                label: "Save selection as new template",
                disabled: false,
                kind: EditorContextMenuItemKind::SaveTemplate,
            });
        }
        items.push(EditorContextMenuItemSpec {
            label: "Select All",
            disabled: false,
            kind: EditorContextMenuItemKind::SelectAll,
        });
    } else {
        items.push(EditorContextMenuItemSpec {
            label: "Search in notes",
            disabled: false,
            kind: EditorContextMenuItemKind::Search,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Save selection as new template",
            disabled: true,
            kind: EditorContextMenuItemKind::SaveTemplate,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Copy",
            disabled: true,
            kind: EditorContextMenuItemKind::Copy,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Cut",
            disabled: true,
            kind: EditorContextMenuItemKind::Cut,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Paste",
            disabled: !editable,
            kind: EditorContextMenuItemKind::Paste,
        });
        items.push(EditorContextMenuItemSpec {
            label: "",
            disabled: false,
            kind: EditorContextMenuItemKind::Separator,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Select All",
            disabled: false,
            kind: EditorContextMenuItemKind::SelectAll,
        });
    }

    if editable {
        items.push(EditorContextMenuItemSpec {
            label: "",
            disabled: false,
            kind: EditorContextMenuItemKind::Separator,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Heading",
            disabled: !is_md_editable,
            kind: EditorContextMenuItemKind::HeadingSubmenu,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Table",
            disabled: !is_md_editable,
            kind: EditorContextMenuItemKind::Table,
        });
        items.push(EditorContextMenuItemSpec {
            label: "Chart",
            disabled: !is_md_editable,
            kind: EditorContextMenuItemKind::ChartSubmenu,
        });
    }

    items
}

/// Delete a byte range from `source`, collapsing any leftover triple-newline seams so
/// removing whole blocks (tables, headings, embeds, paragraphs) leaves clean Markdown.
pub fn delete_document_range(source: &str, range: Range<usize>) -> TextEditResult {
    let from = clamp_char_boundary(source, range.start.min(range.end));
    let to = clamp_char_boundary(source, range.start.max(range.end));
    if from >= to {
        return TextEditResult {
            new_text: source.to_string(),
            new_selection: from..from,
            isolate_history: true,
        };
    }

    let mut before = &source[..from];
    let mut after = &source[to..];

    // Collapse redundant blank lines at the deletion seam
    if before.is_empty() {
        after = after.trim_start_matches(['\r', '\n']);
    } else if after.is_empty() {
        before = before.trim_end_matches(['\r', '\n']);
    } else {
        let before_nls = before
            .bytes()
            .rev()
            .take_while(|&b| b == b'\n' || b == b'\r')
            .filter(|&b| b == b'\n')
            .count();
        let after_nls = after
            .bytes()
            .take_while(|&b| b == b'\n' || b == b'\r')
            .filter(|&b| b == b'\n')
            .count();
        if before_nls + after_nls >= 3 {
            let excess = (before_nls + after_nls) - 2;
            let mut stripped = 0usize;
            while stripped < excess {
                if let Some(rest) = after.strip_prefix("\r\n") {
                    after = rest;
                    stripped += 1;
                } else if let Some(rest) = after.strip_prefix('\n') {
                    after = rest;
                    stripped += 1;
                } else {
                    break;
                }
            }
        }
    }

    let mut new_text = String::with_capacity(before.len() + after.len());
    new_text.push_str(before);
    let caret = new_text.len();
    new_text.push_str(after);
    TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    }
}

/// Decide whether live typing inside an active Write-mode block introduced a structural
/// boundary (such as pressing Enter after a Heading or `![[...]]` media embed, or adding
/// a blank line / sibling block) that should immediately split into separate rendered blocks.
pub fn should_resplit_active_block(prev_kind: &MarkdownBlockKind, new_block_text: &str) -> bool {
    if !new_block_text.contains('\n') {
        return false;
    }
    if matches!(
        prev_kind,
        MarkdownBlockKind::Heading { .. }
            | MarkdownBlockKind::HorizontalRule
            | MarkdownBlockKind::MediaEmbed(_)
    ) {
        return true;
    }
    if matches!(
        prev_kind,
        MarkdownBlockKind::FencedCode { .. } | MarkdownBlockKind::Frontmatter
    ) {
        return parse_markdown_blocks(new_block_text).len() > 1;
    }
    let sub_blocks = parse_markdown_blocks(new_block_text);
    if sub_blocks.len() > 1 {
        return true;
    }
    if new_block_text.ends_with('\n') || new_block_text.ends_with("\r\n") {
        if new_block_text.ends_with("\n\n") || new_block_text.ends_with("\r\n\r\n") {
            return true;
        }
        if let Some(first) = sub_blocks.first()
            && matches!(
                first.kind,
                MarkdownBlockKind::Heading { .. }
                    | MarkdownBlockKind::MediaEmbed(_)
                    | MarkdownBlockKind::HorizontalRule
                    | MarkdownBlockKind::ListItem { .. }
            )
        {
            return true;
        }
    }
    false
}

/// Parse Markdown blocks and guarantee an editable block slot covering `caret` — inserting an
/// ephemeral empty `Paragraph` block when `caret` sits on a blank or newly-created line so
/// preceding Headings and `![[...]]` media embeds render immediately above the active cursor.
pub fn build_blocks_with_caret_slot(source: &str, caret: usize) -> (Vec<MarkdownBlock>, usize) {
    let caret = clamp_char_boundary(source, caret);
    let mut blocks = parse_markdown_blocks(source);
    if let Some(idx) = blocks
        .iter()
        .position(|b| b.range.start <= caret && caret <= b.range.end)
    {
        return (blocks, idx);
    }

    let insert_at = blocks
        .iter()
        .position(|b| b.range.start > caret)
        .unwrap_or(blocks.len());
    blocks.insert(
        insert_at,
        MarkdownBlock {
            index: insert_at,
            range: caret..caret,
            kind: MarkdownBlockKind::Paragraph,
        },
    );
    for (idx, blk) in blocks.iter_mut().enumerate() {
        blk.index = idx;
    }
    (blocks, insert_at)
}

/// Compute the text edit when pressing `Backspace` at byte 0 of `blocks[block_idx]` in Write mode.
/// Removes an empty line cleanly or merges adjacent text blocks without leaving phantom lines.
pub fn merge_adjacent_blocks_on_backspace(
    source: &str,
    blocks: &[MarkdownBlock],
    block_idx: usize,
) -> Option<TextEditResult> {
    let curr = blocks.get(block_idx)?;
    if block_idx == 0 {
        if curr.range.is_empty() && blocks.len() > 1 {
            let next_start = blocks[1].range.start.min(source.len());
            if next_start > 0 {
                return Some(TextEditResult {
                    new_text: source[next_start..].to_string(),
                    new_selection: 0..0,
                    isolate_history: true,
                });
            }
        }
        return None;
    }

    let prev = &blocks[block_idx - 1];
    let sep_start = prev.range.end.min(source.len());
    let sep_end = curr.range.start.min(source.len());
    if sep_end <= sep_start {
        return None;
    }

    let sep = &source[sep_start..sep_end];
    let nl_count = sep.bytes().filter(|&b| b == b'\n').count();

    // Removing a single preceding newline on an empty line or collapsing `\n\n` -> `\n`
    if nl_count >= 2 || curr.range.is_empty() {
        let cut_from = if sep.ends_with("\r\n") {
            sep_end.saturating_sub(2)
        } else if sep.ends_with('\n') {
            sep_end.saturating_sub(1)
        } else {
            sep_start
        };
        let mut new_text = String::with_capacity(source.len());
        new_text.push_str(&source[..cut_from]);
        new_text.push_str(&source[sep_end..]);
        return Some(TextEditResult {
            new_text,
            new_selection: cut_from..cut_from,
            isolate_history: true,
        });
    }

    // Do not text-merge directly into non-text widget blocks (tables, charts, HRs)
    if matches!(
        prev.kind,
        MarkdownBlockKind::Table(_)
            | MarkdownBlockKind::Chart { .. }
            | MarkdownBlockKind::HorizontalRule
    ) {
        return None;
    }

    // Single newline between text blocks: join `curr` onto the end of `prev`
    let mut new_text = String::with_capacity(source.len());
    new_text.push_str(&source[..sep_start]);
    new_text.push_str(&source[sep_end..]);
    Some(TextEditResult {
        new_text,
        new_selection: sep_start..sep_start,
        isolate_history: true,
    })
}

/// Compute the text edit when pressing `Delete` at the end of `blocks[block_idx]` in Write mode.
pub fn merge_adjacent_blocks_on_delete(
    source: &str,
    blocks: &[MarkdownBlock],
    block_idx: usize,
) -> Option<TextEditResult> {
    let curr = blocks.get(block_idx)?;
    let next = blocks.get(block_idx + 1)?;
    let sep_start = curr.range.end.min(source.len());
    let sep_end = next.range.start.min(source.len());
    if sep_end <= sep_start {
        return None;
    }

    let sep = &source[sep_start..sep_end];
    let nl_count = sep.bytes().filter(|&b| b == b'\n').count();

    if curr.range.is_empty() || nl_count >= 2 {
        let cut_to = if sep.starts_with("\r\n") {
            (sep_start + 2).min(sep_end)
        } else if sep.starts_with('\n') {
            (sep_start + 1).min(sep_end)
        } else {
            sep_end
        };
        let mut new_text = String::with_capacity(source.len());
        new_text.push_str(&source[..sep_start]);
        new_text.push_str(&source[cut_to..]);
        return Some(TextEditResult {
            new_text,
            new_selection: sep_start..sep_start,
            isolate_history: true,
        });
    }

    if matches!(
        next.kind,
        MarkdownBlockKind::Table(_)
            | MarkdownBlockKind::Chart { .. }
            | MarkdownBlockKind::HorizontalRule
    ) {
        return None;
    }

    let mut new_text = String::with_capacity(source.len());
    new_text.push_str(&source[..sep_start]);
    new_text.push_str(&source[sep_end..]);
    Some(TextEditResult {
        new_text,
        new_selection: sep_start..sep_start,
        isolate_history: true,
    })
}

/// Target byte offset within `block_text` when entering from above (`from_top = true`, first line)
/// or below (`from_top = false`, last line), preserving horizontal character column.
pub fn target_offset_in_block_for_column(
    block_text: &str,
    from_top: bool,
    desired_char_col: usize,
) -> usize {
    if block_text.is_empty() {
        return 0;
    }
    let lines = crate::editor::commands::all_line_bounds(block_text);
    let (ls, le) = if from_top {
        lines.first().copied().unwrap_or((0, block_text.len()))
    } else {
        lines.last().copied().unwrap_or((0, block_text.len()))
    };
    let line = &block_text[ls..le];
    let rel_byte = line
        .char_indices()
        .nth(desired_char_col)
        .map(|(b, _)| b)
        .unwrap_or(line.len());
    clamp_char_boundary(block_text, ls + rel_byte)
}

/// Expand and refine a Write-mode rendered/drag selection into exact UTF-8 byte bounds in `source`.
/// Handles single-block visible text selections (including headings/lists/inline formatting),
/// multi-block selections, and atomic widget blocks (`Table`, `Chart`, `MediaEmbed`, `HorizontalRule`).
pub fn resolve_rendered_selection_range(
    source: &str,
    blocks: &[MarkdownBlock],
    drag_range: Option<Range<usize>>,
    selected_visible_text: &str,
) -> Option<Range<usize>> {
    let trimmed_visible = selected_visible_text.trim();

    // 1. If we have both a drag range and single-block `TextSelection` text, refine to exact
    //    characters in that block (and expand to full block range if the entire visible text is selected).
    if let Some(ref drag) = drag_range {
        let mut lo = clamp_char_boundary(source, drag.start.min(drag.end));
        let mut hi = clamp_char_boundary(source, drag.start.max(drag.end));

        // Expand across any intersected widget blocks (Table, Chart, MediaEmbed, HR)
        for blk in blocks {
            let is_atomic = matches!(
                blk.kind,
                MarkdownBlockKind::Table(_)
                    | MarkdownBlockKind::Chart { .. }
                    | MarkdownBlockKind::MediaEmbed(_)
                    | MarkdownBlockKind::HorizontalRule
            );
            if is_atomic && lo <= blk.range.end && hi >= blk.range.start {
                lo = lo.min(blk.range.start);
                hi = hi.max(blk.range.end);
            }
        }

        // If selection falls inside a single text block and `TextSelection` gave us exact visible text,
        // map that exact visible text via `VisualMarkdownMap` (fixes double-click / partial drag precision).
        if !trimmed_visible.is_empty()
            && !trimmed_visible.contains('\n')
            && let Some(blk) = blocks
                .iter()
                .find(|b| lo >= b.range.start && hi <= b.range.end)
            && !matches!(
                blk.kind,
                MarkdownBlockKind::Table(_)
                    | MarkdownBlockKind::Chart { .. }
                    | MarkdownBlockKind::MediaEmbed(_)
                    | MarkdownBlockKind::HorizontalRule
            )
        {
            let raw_block = &source[blk.range.clone()];
            let vmap = build_visual_markdown_map(raw_block, &blk.kind);
            if vmap.visible_text.trim() == trimmed_visible {
                return Some(blk.range.clone());
            }
            if let Some(pos) = find_closest_substring(&vmap.visible_text, selected_visible_text, 0)
                .or_else(|| find_closest_substring(&vmap.visible_text, trimmed_visible, 0))
            {
                let match_len = if vmap.visible_text[pos..].starts_with(selected_visible_text) {
                    selected_visible_text.len()
                } else {
                    trimmed_visible.len()
                };
                let span = vmap.raw_range_for_visible_span(raw_block, pos, pos + match_len);
                let mut raw_s = blk.range.start + span.start;
                let mut raw_e = blk.range.start + span.end;
                expand_matching_inline_delimiters(source, &mut raw_s, &mut raw_e);
                if raw_s < raw_e {
                    return Some(raw_s..raw_e);
                }
            }
        }

        // If selection starts right at the visible content start of a Heading/ListItem/Blockquote
        // and covers to (or past) its end, include its leading `# ` / `- ` / `> ` syntax markers too.
        if let Some(first_blk) = blocks
            .iter()
            .find(|b| lo >= b.range.start && lo < b.range.end)
            && matches!(
                first_blk.kind,
                MarkdownBlockKind::Heading { .. }
                    | MarkdownBlockKind::ListItem { .. }
                    | MarkdownBlockKind::Blockquote { .. }
            )
        {
            let raw_block = &source[first_blk.range.clone()];
            let vmap = build_visual_markdown_map(raw_block, &first_blk.kind);
            let visible_raw_start = first_blk.range.start + vmap.raw_offset_for_visible(0);
            if lo <= visible_raw_start && hi >= first_blk.range.end {
                lo = first_blk.range.start;
            }
        }

        if lo < hi {
            return Some(lo..hi);
        }
    }

    // 2. Fallback when only `TextSelection::selected_text` is available (e.g. double-click/triple-click)
    if !trimmed_visible.is_empty() {
        // Try matching within a single block first
        for blk in blocks {
            if matches!(
                blk.kind,
                MarkdownBlockKind::Table(_)
                    | MarkdownBlockKind::Chart { .. }
                    | MarkdownBlockKind::MediaEmbed(_)
                    | MarkdownBlockKind::HorizontalRule
            ) {
                continue;
            }
            let raw_block = &source[blk.range.clone()];
            let vmap = build_visual_markdown_map(raw_block, &blk.kind);
            if vmap.visible_text.trim() == trimmed_visible {
                return Some(blk.range.clone());
            }
            if let Some(pos) = vmap
                .visible_text
                .find(selected_visible_text)
                .or_else(|| vmap.visible_text.find(trimmed_visible))
            {
                let match_len = if vmap.visible_text[pos..].starts_with(selected_visible_text) {
                    selected_visible_text.len()
                } else {
                    trimmed_visible.len()
                };
                let span = vmap.raw_range_for_visible_span(raw_block, pos, pos + match_len);
                let mut raw_s = blk.range.start + span.start;
                let mut raw_e = blk.range.start + span.end;
                expand_matching_inline_delimiters(source, &mut raw_s, &mut raw_e);
                if raw_s < raw_e {
                    return Some(raw_s..raw_e);
                }
            }
        }
        // Fallback direct raw substring match
        if let Some(pos) = source.find(selected_visible_text) {
            return Some(pos..(pos + selected_visible_text.len()));
        }
    }

    None
}

fn expand_matching_inline_delimiters(source: &str, start: &mut usize, end: &mut usize) {
    loop {
        let mut expanded = false;
        for delim in ["***", "___", "**", "__", "~~", "`", "*", "_"] {
            let dlen = delim.len();
            if *start >= dlen
                && *end + dlen <= source.len()
                && source.is_char_boundary(*start - dlen)
                && source.is_char_boundary(*end + dlen)
                && &source[*start - dlen..*start] == delim
                && &source[*end..*end + dlen] == delim
            {
                *start -= dlen;
                *end += dlen;
                expanded = true;
                break;
            }
        }
        if !expanded {
            break;
        }
    }
}

fn find_closest_substring(haystack: &str, needle: &str, preferred: usize) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    let mut search = 0usize;
    while let Some(rel) = haystack[search..].find(needle) {
        let idx = search + rel;
        let dist = idx.abs_diff(preferred);
        if best.is_none_or(|(_, best_d)| dist < best_d) {
            best = Some((idx, dist));
        }
        search = idx + needle.chars().next().map(char::len_utf8).unwrap_or(1);
    }
    best.map(|(idx, _)| idx)
}

/// Primary GPUI Editor view hosting real-time Markdown Write (`EditRender`),
/// Markdown Read (`View`), Source/Code (`EditSource`), and standalone HTML Preview (`View`).
pub struct EditorView {
    focus_handle: FocusHandle,
    block_list_state: ListState,
    block_list_measures_all: bool,
    html_scroll_handle: ScrollHandle,
    scroll_anim_task: Option<Task<()>>,

    session_key: String,
    file_path: Option<String>,
    file_kind: DocumentFileKind,
    mode: EditorMode,
    last_markdown_mode: EditorMode,
    read_only: bool,

    source: String,
    selection: Range<usize>,
    blocks: Vec<MarkdownBlock>,
    outline_headings: Vec<OutlineHeading>,
    render_version: u64,
    theme_tokens: ThemeTokens,

    // Built-in `gpui-component` editor entities
    source_editor: Entity<EditorState>,
    source_editor_uses_custom_factory: bool,
    active_block_editor: Entity<TextareaState>,
    active_block_placeholder_visible: bool,
    active_block_deco_fingerprint: Option<(u64, Range<usize>, bool)>,
    active_block_index: Option<usize>,
    active_block_last_cursor: usize,
    suppress_editor_sync: bool,
    /// Last prepainted screen bounds of each inactive rendered Markdown `TextView` block
    /// (used to hit-test the very first click into an exact character byte offset in Write mode).
    rendered_block_bounds: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    /// Target block highlighted by an Outline jump (kept highlighted in Read mode and while gliding).
    highlighted_outline_block: Option<usize>,
    /// Cached `TextSelection` text captured right when the right-click context menu opens on
    /// rendered `TextView` blocks (Read mode or inactive Write blocks).
    last_rendered_selection: Option<String>,
    /// Document-level selection range for Write-mode drag selections (including across blocks
    /// and atomic widgets like Tables/Charts/MediaEmbeds) and `Ctrl+A` whole-document selection.
    doc_selection_range: Option<Range<usize>>,
    drag_selecting: bool,
    drag_anchor_pos: Option<Point<Pixels>>,
    drag_head_pos: Option<Point<Pixels>>,

    // Cached interactive block widgets (keyed by block start byte)
    table_widgets: HashMap<usize, Entity<InteractiveTableWidget>>,
    chart_widgets: HashMap<usize, Entity<ChartBlockView>>,
    media_widgets: HashMap<(usize, usize), Entity<InlineMediaEmbedView>>,
    media_viewer: Entity<MediaViewerView>,
    collection_file_paths: Vec<String>,
    fallback_attachment_dir: Option<PathBuf>,
    /// Preprocessed Markdown cache keyed by `(block_slice_hash, render_version)` so scroll/hover
    /// frames never re-run WikiLink/block-ID preprocessing regexes on unchanged blocks.
    block_markdown_cache: HashMap<u64, SharedString>,
    widget_subscriptions: Vec<Subscription>,
    source_editor_subscription: Subscription,
    _active_block_subscription: Subscription,

    // Undo / Redo history for full-document operations (table, chart, task toggle, formatting)
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,

    // Slash menu & Custom templates (`DEC-022`)
    custom_templates: Vec<CustomTemplateEntry>,
    slash_query: Option<SlashQuery>,
    slash_items: Vec<SlashMenuItem>,
    slash_selected_index: usize,

    // WikiLink status resolver & preview popover
    wikilink_status_resolver: Arc<dyn Fn(&str) -> WikiLinkStatus + Send + Sync>,
    wikilink_preview: Option<WikiLinkPreviewData>,

    // Code block copy button temporary feedback (`1500ms`)
    copied_code_key: Option<String>,
    // Cached parsed HTML5 + embedded CSS document & interactive `<details>` open state
    html_preview_cache: Option<(u64, u64, HtmlPreviewDocument)>,
    html_details_open: HashMap<usize, bool>,
    html_selection: HtmlSelectionState,
    // Dedicated native PDF viewer (`TASK-179`)
    pdf_view: Entity<PdfView>,
    _pdf_view_subscription: Subscription,
    copy_reset_task: Option<Task<()>>,
}

impl EventEmitter<EditorViewEvent> for EditorView {}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EditorView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let initial_blocks = parse_markdown_blocks("");
        let (block_list_state, block_list_measures_all) = build_block_list_state(&initial_blocks);
        let html_scroll_handle = ScrollHandle::new();

        let source_editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .searchable(false)
                .soft_wrap(true)
                .line_number(true)
                .placeholder("Start writing…");
            state.set_highlighter_factory(collectives_highlighter_factory(), cx);
            state.set_highlighter("markdown", cx);
            state
        });

        // Native auto-grow `TextareaState` has ZERO code-editor gutter shift and ZERO internal
        // scrolling — matching Obsidian Live Preview geometry pixel-for-pixel.
        // Placeholder is managed dynamically so emptied blocks in non-empty notes never show `"Type..."`.
        let active_block_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 500)
                .soft_wrap(true)
                .placeholder("")
        });
        let media_viewer = cx.new(|_| MediaViewerView::new());

        let src_sub = cx.subscribe_in(
            &source_editor,
            window,
            |this, editor, event: &InputEvent, window, cx| {
                if this.suppress_editor_sync {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let new_text = editor.read(cx).value().to_string();
                        let sel = editor.read(cx).selected_range();
                        if new_text != this.source {
                            this.source = new_text;
                            this.selection = sel;
                            this.rebuild_derived_state();
                            this.refresh_slash_menu(cx);
                            this.emit_content_changed(cx);
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { secondary, shift } => {
                        if this.file_kind == DocumentFileKind::Markdown
                            && !this.read_only
                            && *secondary
                        {
                            this.apply_text_transform(toggle_task_list, window, cx);
                        } else if *shift {
                            let _ = shift;
                        }
                    }
                    _ => {}
                }
            },
        );

        let blk_sub = cx.subscribe_in(
            &active_block_editor,
            window,
            |this, editor, event: &InputEvent, window, cx| {
                if this.suppress_editor_sync {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        this.sync_active_block_into_document(editor.clone(), window, cx);
                    }
                    InputEvent::Blur => {
                        this.commit_and_deactivate_active_block(window, cx);
                    }
                    InputEvent::PressEnter { secondary, .. } => {
                        if *secondary && !this.read_only {
                            this.apply_text_transform(toggle_task_list, window, cx);
                        }
                    }
                    InputEvent::Focus => {
                        this.update_active_block_decorations(cx);
                    }
                }
            },
        );

        let pdf_view = cx.new(|cx| PdfView::new(window, cx));
        let pdf_sub = cx.subscribe(
            &pdf_view,
            |_this, _pv, event: &PdfViewEvent, cx| match event {
                PdfViewEvent::SearchInNotesRequested { query } => {
                    cx.emit(EditorViewEvent::SearchInNotesRequested {
                        query: query.clone(),
                    });
                }
                PdfViewEvent::Notice { message } => {
                    cx.emit(EditorViewEvent::Notice {
                        message: message.clone(),
                    });
                }
            },
        );

        Self {
            focus_handle,
            block_list_state,
            block_list_measures_all,
            html_scroll_handle,
            scroll_anim_task: None,
            session_key: String::new(),
            file_path: None,
            file_kind: DocumentFileKind::Markdown,
            mode: EditorMode::EditRender,
            last_markdown_mode: EditorMode::EditRender,
            read_only: false,
            source: String::new(),
            selection: 0..0,
            blocks: initial_blocks,
            outline_headings: Vec::new(),
            render_version: 0,
            theme_tokens: ThemeTokens::default(),
            source_editor,
            source_editor_uses_custom_factory: true,
            active_block_editor,
            active_block_placeholder_visible: false,
            active_block_deco_fingerprint: None,
            active_block_index: None,
            active_block_last_cursor: 0,
            suppress_editor_sync: false,
            rendered_block_bounds: Rc::new(RefCell::new(HashMap::new())),
            highlighted_outline_block: None,
            last_rendered_selection: None,
            doc_selection_range: None,
            drag_selecting: false,
            drag_anchor_pos: None,
            drag_head_pos: None,
            table_widgets: HashMap::new(),
            chart_widgets: HashMap::new(),
            media_widgets: HashMap::new(),
            media_viewer,
            collection_file_paths: Vec::new(),
            fallback_attachment_dir: None,
            block_markdown_cache: HashMap::new(),
            widget_subscriptions: Vec::new(),
            source_editor_subscription: src_sub,
            _active_block_subscription: blk_sub,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            custom_templates: Vec::new(),
            slash_query: None,
            slash_items: Vec::new(),
            slash_selected_index: 0,
            wikilink_status_resolver: Arc::new(|_| WikiLinkStatus::Resolved),
            wikilink_preview: None,
            copied_code_key: None,
            html_preview_cache: None,
            html_details_open: HashMap::new(),
            html_selection: HtmlSelectionState::new(),
            pdf_view,
            _pdf_view_subscription: pdf_sub,
            copy_reset_task: None,
        }
    }

    /// Open a document in this editor view, configuring mode, grammar, and history cleanly.
    #[allow(clippy::too_many_arguments)]
    pub fn open_document(
        &mut self,
        session_key: impl Into<String>,
        path: Option<String>,
        file_kind: DocumentFileKind,
        content: impl Into<String>,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.session_key = session_key.into();
        self.file_path = path;
        self.file_kind = file_kind;
        self.read_only = read_only;
        self.mode = initial_mode_for_document(
            file_kind,
            self.file_path.as_deref(),
            read_only,
            self.last_markdown_mode,
        );
        self.source = content.into();
        self.selection = 0..0;
        self.active_block_index = None;
        self.active_block_deco_fingerprint = None;
        self.rendered_block_bounds.borrow_mut().clear();
        self.highlighted_outline_block = None;
        self.last_rendered_selection = None;
        self.doc_selection_range = None;
        self.drag_selecting = false;
        self.drag_anchor_pos = None;
        self.drag_head_pos = None;
        self.scroll_anim_task = None;
        self.slash_query = None;
        self.slash_items.clear();
        self.wikilink_preview = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.table_widgets.clear();
        self.chart_widgets.clear();
        self.media_widgets.clear();
        self.block_markdown_cache.clear();
        self.widget_subscriptions.clear();
        self.html_preview_cache = None;
        self.html_details_open.clear();
        self.html_selection.reset();
        self.html_scroll_handle = ScrollHandle::new();

        if file_kind.is_media() {
            if let Some(media_path) = self.file_path.as_deref() {
                let path_buf = PathBuf::from(media_path);
                self.media_viewer.update(cx, |mv, cx| {
                    mv.open_media(path_buf, file_kind, cx);
                });
            } else {
                self.media_viewer.update(cx, |mv, cx| mv.clear(cx));
            }
            self.rebuild_derived_state();
            cx.notify();
            return;
        }
        self.media_viewer.update(cx, |mv, cx| mv.clear(cx));
        self.rebuild_derived_state();
        let (list_state, measures_all) = build_block_list_state(&self.blocks);
        self.block_list_state = list_state;
        self.block_list_measures_all = measures_all;

        if file_kind == DocumentFileKind::Pdf {
            if let Some(pdf_path) = self.file_path.clone() {
                self.pdf_view
                    .update(cx, |pv, cx| pv.open_path(pdf_path, cx));
            }
            cx.notify();
            return;
        }

        let lang = match file_kind {
            DocumentFileKind::Markdown => "markdown",
            DocumentFileKind::TextSource | DocumentFileKind::Pdf => self
                .file_path
                .as_deref()
                .map(resolve_language_for_path)
                .map(syntect_language_token)
                .unwrap_or("plaintext"),
            DocumentFileKind::Image | DocumentFileKind::Audio | DocumentFileKind::Video => {
                "plaintext"
            }
        };

        let needs_custom = uses_custom_highlighter(lang);
        if needs_custom != self.source_editor_uses_custom_factory {
            let new_source_editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .searchable(false)
                    .soft_wrap(true)
                    .line_number(true)
                    .placeholder("Start writing…");
                if needs_custom {
                    state.set_highlighter_factory(collectives_highlighter_factory(), cx);
                }
                state.set_highlighter(lang, cx);
                state
            });
            let new_sub = cx.subscribe_in(
                &new_source_editor,
                window,
                |this, editor, event: &InputEvent, window, cx| {
                    if this.suppress_editor_sync {
                        return;
                    }
                    match event {
                        InputEvent::Change => {
                            let new_text = editor.read(cx).value().to_string();
                            let sel = editor.read(cx).selected_range();
                            if new_text != this.source {
                                this.source = new_text;
                                this.selection = sel;
                                this.rebuild_derived_state();
                                this.refresh_slash_menu(cx);
                                this.emit_content_changed(cx);
                                cx.notify();
                            }
                        }
                        InputEvent::PressEnter { secondary, .. }
                            if this.file_kind == DocumentFileKind::Markdown
                                && !this.read_only
                                && *secondary =>
                        {
                            this.apply_text_transform(toggle_task_list, window, cx);
                        }
                        _ => {}
                    }
                },
            );
            self.source_editor = new_source_editor;
            self.source_editor_subscription = new_sub;
            self.source_editor_uses_custom_factory = needs_custom;
        }

        self.suppress_editor_sync = true;
        self.source_editor.update(cx, |state, cx| {
            state.set_value(self.source.clone(), window, cx);
            state.set_highlighter(lang, cx);
        });
        self.suppress_editor_sync = false;
        cx.notify();
    }

    /// Update the active document's content in place (e.g., after editing a chart) while
    /// preserving the current scroll offset, editor mode, and undo history.
    pub fn update_document_content_preserving_scroll(
        &mut self,
        content: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next_source = content.into();
        if self.source == next_source {
            return;
        }
        let prev_scroll = self.block_list_state.logical_scroll_top();

        self.source = next_source;
        self.render_version = self.render_version.wrapping_add(1);
        self.active_block_index = None;
        self.active_block_deco_fingerprint = None;
        self.rendered_block_bounds.borrow_mut().clear();
        self.highlighted_outline_block = None;
        self.last_rendered_selection = None;
        self.doc_selection_range = None;
        self.drag_selecting = false;
        self.drag_anchor_pos = None;
        self.drag_head_pos = None;
        self.scroll_anim_task = None;
        self.slash_query = None;
        self.slash_items.clear();
        self.table_widgets.clear();
        self.chart_widgets.clear();
        self.media_widgets.clear();
        self.block_markdown_cache.clear();
        self.widget_subscriptions.clear();
        self.html_preview_cache = None;
        self.html_details_open.clear();
        self.html_selection.reset();
        self.rebuild_derived_state();

        self.sync_block_list_state(true, Some(prev_scroll));

        self.suppress_editor_sync = true;
        self.source_editor.update(cx, |state, cx| {
            state.set_value(self.source.clone(), window, cx);
        });
        self.suppress_editor_sync = false;
        cx.notify();
    }

    pub fn set_theme_tokens(&mut self, tokens: ThemeTokens, cx: &mut Context<Self>) {
        if self.theme_tokens == tokens {
            return;
        }
        let layout_changed = (self.theme_tokens.font_scale - tokens.font_scale).abs() > 0.001
            || (self.theme_tokens.line_height - tokens.line_height).abs() > 0.001
            || (self.theme_tokens.note_width - tokens.note_width).abs() > 0.5
            || self.theme_tokens.note_layout_wide != tokens.note_layout_wide
            || self.theme_tokens.font_body != tokens.font_body
            || self.theme_tokens.font_mono != tokens.font_mono;
        self.theme_tokens = tokens;
        self.active_block_deco_fingerprint = None;
        self.update_active_block_decorations(cx);
        if layout_changed {
            self.block_list_state.remeasure();
        }
        cx.notify();
    }

    pub fn set_custom_templates(
        &mut self,
        templates: Vec<CustomTemplateEntry>,
        cx: &mut Context<Self>,
    ) {
        if self.custom_templates == templates {
            return;
        }
        self.custom_templates = templates;
        self.refresh_slash_menu(cx);
        cx.notify();
    }

    pub fn set_wikilink_status_resolver(
        &mut self,
        resolver: Arc<dyn Fn(&str) -> WikiLinkStatus + Send + Sync>,
        cx: &mut Context<Self>,
    ) {
        self.wikilink_status_resolver = resolver;
        self.render_version = self.render_version.wrapping_add(1);
        self.block_markdown_cache.clear();
        cx.notify();
    }

    pub fn set_collection_media_context(
        &mut self,
        file_paths: Vec<String>,
        fallback_attachment_dir: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let changed = self.collection_file_paths != file_paths
            || self.fallback_attachment_dir != fallback_attachment_dir;
        if !changed {
            return;
        }
        self.collection_file_paths = file_paths;
        self.fallback_attachment_dir = fallback_attachment_dir;
        self.media_widgets.clear();
        cx.notify();
    }

    pub fn show_wikilink_preview(
        &mut self,
        preview: Option<WikiLinkPreviewData>,
        cx: &mut Context<Self>,
    ) {
        self.wikilink_preview = preview;
        cx.notify();
    }

    pub fn content(&self) -> &str {
        &self.source
    }

    pub fn mode(&self) -> EditorMode {
        self.mode
    }

    pub fn file_kind(&self) -> DocumentFileKind {
        self.file_kind
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn outline_headings(&self) -> &[OutlineHeading] {
        &self.outline_headings
    }

    /// Switch editor mode honoring Markdown, standalone HTML, code, and read-only rules.
    pub fn set_mode(&mut self, next: EditorMode, window: &mut Window, cx: &mut Context<Self>) {
        let allowed =
            available_modes_for(self.file_kind, self.file_path.as_deref(), self.read_only);
        if !allowed.iter().any(|spec| spec.mode == next) {
            return;
        }
        if self.mode == next {
            return;
        }
        self.commit_and_deactivate_active_block(window, cx);
        self.scroll_anim_task = None;
        self.rendered_block_bounds.borrow_mut().clear();
        self.highlighted_outline_block = None;
        self.last_rendered_selection = None;
        self.doc_selection_range = None;
        self.drag_selecting = false;
        self.drag_anchor_pos = None;
        self.drag_head_pos = None;
        self.mode = next;
        if self.file_kind == DocumentFileKind::Markdown && !self.read_only {
            self.last_markdown_mode = next;
        }
        if next == EditorMode::EditSource {
            self.sync_source_editor_from_doc(window, cx);
        } else {
            let prev_scroll = self.block_list_state.logical_scroll_top();
            self.sync_block_list_state(true, Some(prev_scroll));
        }
        cx.emit(EditorViewEvent::ModeChanged { mode: next });
        cx.notify();
    }

    /// Apply a full-document text replacement (e.g. from Search & Replace in File),
    /// respecting read-only mode, recording an undo snapshot, updating rendered blocks
    /// and source editor, and emitting `EditorViewEvent::ContentChanged`.
    pub fn apply_search_replace(
        &mut self,
        new_source: String,
        new_selection: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.source == new_source {
            return false;
        }
        self.commit_and_deactivate_active_block(window, cx);
        self.push_undo_snapshot();
        self.render_version = self.render_version.wrapping_add(1);
        self.block_markdown_cache.clear();
        self.table_widgets.clear();
        self.chart_widgets.clear();
        self.widget_subscriptions.clear();
        self.html_preview_cache = None;
        let prev_scroll = self.block_list_state.logical_scroll_top();
        self.replace_document(new_source, new_selection, window, cx);
        self.sync_block_list_state(true, Some(prev_scroll));
        true
    }

    /// Cleanly refresh rendered Markdown or HTML preview without losing document text, scroll position, or undo history.
    pub fn refresh_render(&mut self, cx: &mut Context<Self>) {
        let prev_scroll = self.block_list_state.logical_scroll_top();
        self.render_version = self.render_version.wrapping_add(1);
        self.scroll_anim_task = None;
        self.rebuild_derived_state();
        self.table_widgets.clear();
        self.chart_widgets.clear();
        self.media_widgets.clear();
        self.block_markdown_cache.clear();
        self.widget_subscriptions.clear();
        self.html_preview_cache = None;
        self.html_details_open.clear();
        self.html_selection.reset();
        if self.file_kind == DocumentFileKind::Pdf {
            self.pdf_view.update(cx, |pv, cx| pv.reload_from_disk(cx));
        }
        self.sync_block_list_state(true, Some(prev_scroll));
        cx.notify();
    }

    fn sync_block_list_state(&mut self, remeasure_all: bool, preserve_scroll: Option<ListOffset>) {
        let prev_count = self.block_list_state.item_count();
        let desired_count = self.list_item_count();
        let should_measure_all = desired_count <= MEASURE_ALL_BLOCK_LIMIT;

        if should_measure_all != self.block_list_measures_all {
            let (list_state, measures_all) = build_block_list_state(&self.blocks);
            self.block_list_state = list_state;
            self.block_list_measures_all = measures_all;
        } else if should_measure_all {
            if desired_count != prev_count {
                self.block_list_state.reset(desired_count);
            } else if remeasure_all && desired_count > 0 {
                self.block_list_state.remeasure_items(0..desired_count);
            }
        } else if desired_count != prev_count || remeasure_all {
            let est = estimate_average_block_height(&self.blocks);
            self.block_list_state
                .reset_with_uniform_height(desired_count, px(est));
        }

        if let Some(prev_scroll) = preserve_scroll {
            self.block_list_state
                .scroll_to(clamp_preserved_list_offset(prev_scroll, desired_count));
        }
    }

    fn list_item_count(&self) -> usize {
        self.blocks.len() + 1
    }

    fn animate_scroll_to_block(
        &mut self,
        block_idx: usize,
        select_after_scroll: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clamped_idx = block_idx.min(self.blocks.len().saturating_sub(1));

        // On huge unmeasured documents (`> MEASURE_ALL_BLOCK_LIMIT`), jump directly once so
        // dynamic item-height measurements during an animation never overshoot and snap back.
        if !self.block_list_measures_all {
            self.scroll_anim_task = None;
            self.block_list_state.scroll_to(ListOffset {
                item_ix: clamped_idx,
                offset_in_item: px(0.0),
            });
            if let Some(sel_range) = select_after_scroll
                && self.mode == EditorMode::EditRender
                && !self.read_only
            {
                self.activate_block_with_selection(clamped_idx, sel_range, window, cx);
            }
            return;
        }

        // Probe exact cumulative pixel Y for `clamped_idx` from the measured `SumTree`
        // and clamp to `[0.0, max_scroll_y]` so we NEVER overshoot past the document bottom!
        let saved = self.block_list_state.logical_scroll_top();
        let start_y: f32 = (-self.block_list_state.scroll_px_offset_for_scrollbar().y).into();
        let max_y: f32 = self.block_list_state.max_offset_for_scrollbar().y.into();
        self.block_list_state.scroll_to(ListOffset {
            item_ix: clamped_idx,
            offset_in_item: px(0.0),
        });
        let raw_target_y: f32 = (-self.block_list_state.scroll_px_offset_for_scrollbar().y).into();
        self.block_list_state.scroll_to(saved);

        // If layout hasn't populated `max_y` yet on a fresh window, fall back cleanly to `scroll_to`.
        let viewport_h: f32 = self.block_list_state.viewport_bounds().size.height.into();
        if viewport_h <= 0.0 && max_y <= 0.0 {
            self.scroll_anim_task = None;
            self.block_list_state.scroll_to(ListOffset {
                item_ix: clamped_idx,
                offset_in_item: px(0.0),
            });
            if let Some(sel_range) = select_after_scroll
                && self.mode == EditorMode::EditRender
                && !self.read_only
            {
                self.activate_block_with_selection(clamped_idx, sel_range, window, cx);
            }
            return;
        }

        let target_y = compute_clamped_scroll_target_y(raw_target_y, max_y, 12.0);
        if (target_y - start_y).abs() < 1.0 {
            self.scroll_anim_task = None;
            if let Some(sel_range) = select_after_scroll
                && self.mode == EditorMode::EditRender
                && !self.read_only
            {
                self.activate_block_with_selection(clamped_idx, sel_range, window, cx);
            }
            return;
        }

        let started_at = Instant::now();
        let duration = SMOOTH_SCROLL_DURATION;
        let list_state = self.block_list_state.clone();

        self.scroll_anim_task = Some(cx.spawn_in(window, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let raw_t = (Instant::now()
                    .saturating_duration_since(started_at)
                    .as_secs_f32()
                    / duration.as_secs_f32().max(0.001))
                .clamp(0.0, 1.0);
                let y = interpolate_scroll_y(start_y, target_y, raw_t);
                list_state.set_offset_from_scrollbar(point(px(0.0), px(-y)));
                let done = raw_t >= 1.0;
                let keep_going = weak
                    .update_in(cx, |this, window, cx| {
                        if done {
                            this.scroll_anim_task = None;
                            if let Some(sel_range) = select_after_scroll.clone()
                                && this.mode == EditorMode::EditRender
                                && !this.read_only
                            {
                                this.activate_block_with_selection(
                                    clamped_idx,
                                    sel_range,
                                    window,
                                    cx,
                                );
                            }
                        }
                        cx.notify();
                        !done
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    /// Smoothly scroll to a 1-based line (used by Outline clicks) with zero overshoot/snap-back
    /// and highlight/select the target heading title once scrolled there.
    pub fn smooth_scroll_to_line(
        &mut self,
        line_number: usize,
        _activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mode == EditorMode::EditSource || self.file_kind != DocumentFileKind::Markdown {
            let lines = crate::editor::commands::all_line_bounds(&self.source);
            let idx = line_number
                .saturating_sub(1)
                .min(lines.len().saturating_sub(1));
            let (ls, le) = lines[idx];
            let title_rel = heading_title_range_in_block(&self.source[ls..le]);
            let sel = (ls + title_rel.start)..(ls + title_rel.end);
            self.selection = sel.clone();
            if is_html_preview_mode(Some(self.file_kind), self.file_path.as_deref(), self.mode)
                && !self.read_only
            {
                self.set_mode(EditorMode::EditSource, window, cx);
            }
            if self.mode == EditorMode::EditSource {
                self.source_editor.update(cx, |state, cx| {
                    state.set_selected_range(sel, cx);
                    state.focus(window, cx);
                });
            }
            cx.notify();
            return;
        }

        let lines = crate::editor::commands::all_line_bounds(&self.source);
        let idx = line_number
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        let target = lines[idx].0;
        if let Some(block_idx) = self
            .blocks
            .iter()
            .position(|b| target >= b.range.start && target <= b.range.end)
        {
            // Deactivate any other active block BEFORE measuring scroll offsets so
            // block heights stay stable throughout the smooth scroll glide.
            if self.active_block_index != Some(block_idx) {
                self.commit_and_deactivate_active_block(window, cx);
            }
            let block_range = self.blocks[block_idx].range.clone();
            let title_range = heading_title_range_in_block(&self.source[block_range.clone()]);
            self.selection =
                (block_range.start + title_range.start)..(block_range.start + title_range.end);
            self.highlighted_outline_block = Some(block_idx);

            let select_after =
                (self.mode == EditorMode::EditRender && !self.read_only).then_some(title_range);
            self.animate_scroll_to_block(block_idx, select_after, window, cx);
        }
        cx.notify();
    }

    /// Apply a verified YAML body update from the external `ChartEditorDialog`.
    pub fn apply_chart_yaml_update(
        &mut self,
        expected_session_key: &str,
        yaml_range: Range<usize>,
        new_yaml: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only
            || self.session_key != expected_session_key
            || yaml_range.start > yaml_range.end
            || yaml_range.end > self.source.len()
        {
            return false;
        }
        self.push_undo_snapshot();
        let replacement = new_yaml.trim_end_matches(['\r', '\n']);
        let mut updated = String::with_capacity(self.source.len() + replacement.len());
        updated.push_str(&self.source[..yaml_range.start]);
        updated.push_str(replacement);
        updated.push_str(&self.source[yaml_range.end..]);
        self.replace_document(updated, yaml_range.start..yaml_range.start, window, cx);
        true
    }

    /// Navigate to a `#heading` or `#^blockId` fragment inside the active document.
    pub fn navigate_to_fragment(
        &mut self,
        fragment: &WikiLinkFragment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(line_idx) = find_fragment_line(&self.source, fragment) {
            self.navigate_to_position(line_idx + 1, 0, window, cx);
        }
    }

    /// Navigate to a 1-based `line_number` and UTF-16 column (switches HTML Read preview -> Source).
    pub fn navigate_to_position(
        &mut self,
        line_number: usize,
        column_utf16: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_html_preview_mode(Some(self.file_kind), self.file_path.as_deref(), self.mode)
            && !self.read_only
        {
            self.set_mode(EditorMode::EditSource, window, cx);
        }
        let lines = crate::editor::commands::all_line_bounds(&self.source);
        let idx = line_number
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        let (ls, le) = lines[idx];
        let mut byte_col = 0usize;
        let mut utf16_seen = 0usize;
        for ch in self.source[ls..le].chars() {
            if utf16_seen >= column_utf16 {
                break;
            }
            utf16_seen += ch.len_utf16();
            byte_col += ch.len_utf8();
        }
        let target = (ls + byte_col).min(le);
        self.selection = target..target;

        if self.mode == EditorMode::EditSource {
            self.source_editor.update(cx, |state, cx| {
                state.set_selected_range(target..target, cx);
                state.focus(window, cx);
            });
        } else if let Some(block_idx) = self
            .blocks
            .iter()
            .position(|b| target >= b.range.start && target <= b.range.end)
        {
            let select_after =
                (self.mode == EditorMode::EditRender && !self.read_only).then(|| {
                    let rel = target.saturating_sub(self.blocks[block_idx].range.start);
                    rel..rel
                });
            self.animate_scroll_to_block(block_idx, select_after, window, cx);
        }
        cx.notify();
    }

    /// Format JSON/HTML source document (`documentFormatting.ts` parity).
    pub fn format_document(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<bool, String> {
        let Some(path) = self.file_path.as_deref() else {
            return Ok(false);
        };
        if self.read_only || !can_format_document(path) {
            return Ok(false);
        }
        let formatted = format_document_source(&self.source, path)?;
        if formatted != self.source {
            self.push_undo_snapshot();
            let caret = self.selection.end.min(formatted.len());
            self.replace_document(formatted, caret..caret, window, cx);
        }
        Ok(true)
    }

    /// Undo the last full-document snapshot (tables, charts, formatting, tasks, templates).
    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.read_only {
            return false;
        }
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(UndoEntry {
            source: self.source.clone(),
            selection: self.selection.clone(),
        });
        self.replace_document(prev.source, prev.selection, window, cx);
        true
    }

    /// Redo the last undone snapshot.
    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.read_only {
            return false;
        }
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(UndoEntry {
            source: self.source.clone(),
            selection: self.selection.clone(),
        });
        self.replace_document(next.source, next.selection, window, cx);
        true
    }

    // -----------------------------------------------------------------------
    // Real-time Live Block Activation (`EditRender` Write mode)
    // -----------------------------------------------------------------------

    fn activate_block(
        &mut self,
        block_index: usize,
        cursor_in_block: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block) = self.blocks.get(block_index) else {
            return;
        };
        let block_len = block.range.len();
        let caret = cursor_in_block.unwrap_or(block_len).min(block_len);
        self.activate_block_with_selection(block_index, caret..caret, window, cx);
    }

    fn activate_block_with_selection(
        &mut self,
        block_index: usize,
        selection_in_block: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only || self.mode != EditorMode::EditRender {
            return;
        }
        if self.active_block_index != Some(block_index) {
            self.commit_and_deactivate_active_block(window, cx);
        }

        let Some(block) = self.blocks.get(block_index) else {
            return;
        };
        let block_text = self.source[block.range.clone()].to_string();
        let sel_start = clamp_char_boundary(&block_text, selection_in_block.start);
        let sel_end = clamp_char_boundary(&block_text, selection_in_block.end).max(sel_start);
        let block_start = block.range.start;

        if self.highlighted_outline_block != Some(block_index) {
            self.highlighted_outline_block = None;
        }
        self.set_doc_selection(None, cx);
        self.active_block_index = Some(block_index);
        self.active_block_last_cursor = sel_end;
        self.active_block_deco_fingerprint = None;
        self.selection = (block_start + sel_start)..(block_start + sel_end);

        self.suppress_editor_sync = true;
        self.active_block_editor.update(cx, |state, cx| {
            state.set_value(block_text, window, cx);
            state.set_selected_range(sel_start..sel_end, cx);
            state.focus(window, cx);
        });
        self.suppress_editor_sync = false;
        self.sync_active_block_placeholder(window, cx);
        self.update_active_block_decorations(cx);
        self.block_list_state
            .remeasure_items(block_index..block_index + 1);
        cx.notify();
    }

    fn sync_active_block_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let show = self.source.is_empty() && self.blocks.len() <= 1;
        if self.active_block_placeholder_visible == show {
            return;
        }
        self.active_block_placeholder_visible = show;
        let desired = if show {
            "Type Markdown or '/' for commands…"
        } else {
            ""
        };
        self.active_block_editor.update(cx, |state, cx| {
            state.set_placeholder(desired, window, cx);
        });
    }

    fn set_doc_selection(&mut self, range: Option<Range<usize>>, cx: &mut Context<Self>) {
        self.doc_selection_range = range.clone();
        for (&table_from, widget) in &self.table_widgets {
            let is_sel = range.as_ref().is_some_and(|r| {
                self.blocks.iter().any(|b| {
                    matches!(b.kind, MarkdownBlockKind::Table(ref t) if t.from == table_from)
                        && r.start < b.range.end
                        && r.end > b.range.start
                })
            });
            widget.update(cx, |w, cx| w.set_selected(is_sel, cx));
        }
    }

    fn clear_doc_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag_selecting = false;
        self.drag_anchor_pos = None;
        self.drag_head_pos = None;
        self.last_rendered_selection = None;
        if TextSelection::has_selection(window, cx) {
            TextSelection::clear(window, cx);
        }
        self.set_doc_selection(None, cx);
    }

    /// Re-segment the Markdown document around `abs_sel` and keep the caret actively focused
    /// inside the block covering `abs_sel` (creating an ephemeral empty Paragraph slot when
    /// `abs_sel` lands on a freshly inserted blank line after a Heading or `![[...]]` embed).
    fn resegment_and_focus_caret(
        &mut self,
        abs_sel: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_scroll = self.block_list_state.logical_scroll_top();
        let start = clamp_char_boundary(&self.source, abs_sel.start.min(abs_sel.end));
        let end = clamp_char_boundary(&self.source, abs_sel.start.max(abs_sel.end));
        let (new_blocks, target_idx) = build_blocks_with_caret_slot(&self.source, start);
        self.blocks = new_blocks;
        self.outline_headings = extract_outline_headings(&self.source);
        self.sync_block_list_state(false, Some(prev_scroll));

        let block_range = self.blocks[target_idx].range.clone();
        let rel_start = start
            .saturating_sub(block_range.start)
            .min(block_range.len());
        let rel_end = end.saturating_sub(block_range.start).min(block_range.len());
        let block_text = self.source[block_range.clone()].to_string();

        self.set_doc_selection(None, cx);
        self.active_block_index = Some(target_idx);
        self.active_block_last_cursor = rel_end;
        self.active_block_deco_fingerprint = None;
        self.selection = start..end;

        self.suppress_editor_sync = true;
        self.active_block_editor.update(cx, |state, cx| {
            state.set_value(block_text, window, cx);
            state.set_selected_range(rel_start..rel_end, cx);
            state.focus(window, cx);
        });
        self.suppress_editor_sync = false;
        self.sync_active_block_placeholder(window, cx);
        self.update_active_block_decorations(cx);
        self.block_list_state
            .remeasure_items(target_idx..target_idx + 1);
        self.block_list_state.scroll_to_reveal_item(target_idx);
        cx.notify();
    }

    fn active_block_cursor_visual_edge(&self, cx: &App) -> (bool, bool) {
        let state = self.active_block_editor.read(cx);
        let text = state.value();
        let sel = state.selected_range();
        if text.is_empty() {
            return (true, true);
        }
        if let (Some((cursor_bounds, line_height)), Some(text_bounds)) =
            (state.cursor_layout(), state.text_bounds())
        {
            let lh: f32 = line_height.into();
            if lh > 1.0 {
                let rel_y: f32 = (cursor_bounds.origin.y - text_bounds.origin.y).into();
                let visual_row = (rel_y / lh).round().max(0.0) as usize;
                let total_rows = state.display_map().wrap_row_count().max(1);
                return (visual_row == 0, visual_row + 1 >= total_rows);
            }
        }
        let cursor = sel.start.min(text.len());
        let on_first = !text[..cursor].contains('\n');
        let on_last = !text[cursor..].contains('\n');
        (on_first, on_last)
    }

    fn navigate_to_adjacent_block(
        &mut self,
        from_block_idx: usize,
        direction: isize,
        desired_char_col: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.mode != EditorMode::EditRender {
            return false;
        }
        let Some(target_idx) = from_block_idx.checked_add_signed(direction) else {
            return false;
        };
        if target_idx >= self.blocks.len() {
            return false;
        }

        // Remember target byte offset BEFORE committing, because committing an ephemeral empty
        // block can shift block indices.
        let target_start = self.blocks[target_idx].range.start;
        let moving_down = direction > 0;
        self.commit_and_deactivate_active_block(window, cx);

        let resolved_idx = if moving_down {
            self.blocks
                .iter()
                .position(|b| b.range.start >= target_start)
                .or_else(|| self.blocks.len().checked_sub(1))
        } else {
            self.blocks
                .iter()
                .rposition(|b| b.range.start <= target_start)
        };
        let Some(idx) = resolved_idx else {
            return false;
        };

        self.block_list_state.scroll_to_reveal_item(idx);

        match &self.blocks[idx].kind {
            MarkdownBlockKind::Table(table) => {
                let table_clone = table.clone();
                let widget = self.ensure_table_widget(&table_clone, self.read_only, window, cx);
                widget.update(cx, |w, cx| w.start_editing_edge(moving_down, window, cx));
                cx.notify();
                true
            }
            _ => {
                let block_text = &self.source[self.blocks[idx].range.clone()];
                let offset = match desired_char_col {
                    Some(col) => target_offset_in_block_for_column(block_text, moving_down, col),
                    None if moving_down => 0,
                    None => block_text.len(),
                };
                self.activate_block(idx, Some(offset), window, cx);
                true
            }
        }
    }

    fn resolve_screen_point_to_doc_offset(
        &self,
        pos: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<(usize, usize)> {
        let bounds_map = self.rendered_block_bounds.borrow();
        if bounds_map.is_empty() || self.blocks.is_empty() {
            return None;
        }
        let mut entries: Vec<(usize, Bounds<Pixels>)> = bounds_map
            .iter()
            .filter(|&(&idx, _)| idx < self.blocks.len())
            .map(|(&idx, &b)| (idx, b))
            .collect();
        entries.sort_by(|a, b| {
            let ay: f32 = a.1.origin.y.into();
            let by: f32 = b.1.origin.y.into();
            ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal)
        });
        drop(bounds_map);

        let py: f32 = pos.y.into();
        let first = entries.first()?;
        let last = entries.last()?;
        let first_top: f32 = first.1.origin.y.into();
        let last_bottom: f32 = last.1.bottom().into();

        if py < first_top {
            let blk = &self.blocks[first.0];
            return Some((first.0, blk.range.start));
        }
        if py > last_bottom {
            let blk = &self.blocks[last.0];
            return Some((last.0, blk.range.end));
        }

        // Exact vertical hit first, otherwise closest block center
        let hit = entries
            .iter()
            .find(|(_, b)| {
                let top: f32 = b.origin.y.into();
                let bot: f32 = b.bottom().into();
                py >= top && py <= bot
            })
            .copied()
            .or_else(|| {
                entries.iter().copied().min_by(|(_, a), (_, b)| {
                    let ac: f32 = (a.origin.y + a.size.height * 0.5).into();
                    let bc: f32 = (b.origin.y + b.size.height * 0.5).into();
                    (ac - py)
                        .abs()
                        .partial_cmp(&(bc - py).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
            })?;

        let (blk_idx, bounds) = hit;
        let blk = &self.blocks[blk_idx];
        match &blk.kind {
            MarkdownBlockKind::Table(_)
            | MarkdownBlockKind::Chart { .. }
            | MarkdownBlockKind::MediaEmbed(_)
            | MarkdownBlockKind::HorizontalRule => {
                let center_y: f32 = (bounds.origin.y + bounds.size.height * 0.5).into();
                let off = if py < center_y {
                    blk.range.start
                } else {
                    blk.range.end
                };
                Some((blk_idx, off))
            }
            _ => {
                let rel = self
                    .resolve_click_offset_in_block(blk_idx, pos, window, cx)
                    .unwrap_or(0);
                Some((blk_idx, (blk.range.start + rel).min(blk.range.end)))
            }
        }
    }

    fn delete_active_doc_selection(
        &mut self,
        replacement: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.mode != EditorMode::EditRender {
            return false;
        }
        let range = self.doc_selection_range.clone().or_else(|| {
            let vis = TextSelection::selected_text(window, cx);
            if vis.is_empty() {
                None
            } else {
                resolve_rendered_selection_range(&self.source, &self.blocks, None, &vis)
            }
        });
        let Some(range) = range else {
            return false;
        };
        if range.start >= range.end || range.end > self.source.len() {
            return false;
        }

        self.push_undo_snapshot();
        self.clear_doc_selection(window, cx);

        let (next_text, caret) = if let Some(rep) = replacement {
            let from = clamp_char_boundary(&self.source, range.start);
            let to = clamp_char_boundary(&self.source, range.end);
            let mut updated = String::with_capacity(self.source.len() - (to - from) + rep.len());
            updated.push_str(&self.source[..from]);
            updated.push_str(rep);
            updated.push_str(&self.source[to..]);
            (updated, from + rep.len())
        } else {
            let res = delete_document_range(&self.source, range);
            (res.new_text, res.new_selection.start)
        };

        self.source = next_text;
        self.sync_source_editor_from_doc(window, cx);
        self.emit_content_changed(cx);
        if replacement.is_some() || !self.source.is_empty() {
            self.resegment_and_focus_caret(caret..caret, window, cx);
        } else {
            self.active_block_index = None;
            self.rebuild_derived_state();
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
        true
    }

    /// Map a pointer click position inside an inactive rendered Markdown `TextView` block
    /// to the exact UTF-8 char-boundary byte offset inside that block's raw Markdown source.
    fn resolve_click_offset_in_block(
        &self,
        block_idx: usize,
        click_pos: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<usize> {
        let block = self.blocks.get(block_idx)?;
        let raw_block = &self.source[block.range.clone()];
        if raw_block.is_empty() {
            return Some(0);
        }

        let bounds = self
            .rendered_block_bounds
            .borrow()
            .get(&block_idx)
            .copied()
            .or_else(|| self.block_list_state.bounds_for_item(block_idx))?;

        let visual_map = build_visual_markdown_map(raw_block, &block.kind);
        if visual_map.visible_text.is_empty() {
            return Some(visual_map.raw_offset_for_visible(0));
        }

        let theme = cx.theme();
        let body_px: f32 = theme.font_size.into();
        let mono_px: f32 = theme.mono_font_size.into();
        let default_line_h: f32 = window.line_height().into();

        // Match `gpui-base`'s `TextView::markdown` rendering metrics for each block kind
        let (font_family, font_size_px, line_height_px, font_weight, left_inset_px, top_inset_px) =
            match &block.kind {
                MarkdownBlockKind::Heading { level, .. } => {
                    let (scale, lh_ratio) = match level {
                        1 => (1.8_f32, 1.25_f32),
                        2 => (4.0 / 3.0, 1.35),
                        3 => (17.0 / 15.0, 1.35),
                        4 => (1.0, 1.35),
                        5 => (14.0 / 15.0, 1.35),
                        _ => (13.0 / 15.0, 1.35),
                    };
                    let fs = body_px * scale;
                    (
                        theme.font_family.clone(),
                        fs,
                        fs * lh_ratio,
                        FontWeight::SEMIBOLD,
                        0.0_f32,
                        0.0_f32,
                    )
                }
                MarkdownBlockKind::ListItem { .. } => (
                    theme.font_family.clone(),
                    body_px,
                    default_line_h.max(body_px * 1.4),
                    FontWeight::NORMAL,
                    body_px * 1.4,
                    0.0,
                ),
                MarkdownBlockKind::Blockquote { depth } => (
                    theme.font_family.clone(),
                    body_px,
                    default_line_h.max(body_px * 1.4),
                    FontWeight::NORMAL,
                    (2.0 + body_px * 0.9) * (*depth).max(1) as f32,
                    0.0,
                ),
                MarkdownBlockKind::FencedCode { .. } | MarkdownBlockKind::Frontmatter => (
                    theme.mono_font_family.clone(),
                    mono_px,
                    mono_px * 1.6,
                    FontWeight::NORMAL,
                    16.0,
                    12.0,
                ),
                _ => (
                    theme.font_family.clone(),
                    body_px,
                    default_line_h.max(body_px * 1.4),
                    FontWeight::NORMAL,
                    0.0,
                    0.0,
                ),
            };

        let raw_local_x: f32 = (click_pos.x - bounds.origin.x).into();
        let raw_local_y: f32 = (click_pos.y - bounds.origin.y).into();
        let bounds_w: f32 = bounds.size.width.into();
        let local_x = (raw_local_x - left_inset_px).max(0.0);
        let local_y = (raw_local_y - top_inset_px).max(0.0);
        let wrap_width = (bounds_w - left_inset_px).max(40.0);

        let font = Font {
            family: font_family,
            weight: font_weight,
            ..Default::default()
        };
        let text_color = theme.foreground;
        let line_height = px(line_height_px.max(12.0));
        let font_size = px(font_size_px.max(9.0));

        let mut acc_y = 0.0_f32;
        let mut vis_byte_offset = 0usize;
        let logical_lines: Vec<&str> = visual_map.visible_text.split('\n').collect();
        let mut chosen_visible_offset = visual_map.visible_text.len();

        for (line_ix, &line_str) in logical_lines.iter().enumerate() {
            let is_last_line = line_ix + 1 == logical_lines.len();
            if line_str.is_empty() {
                let row_h: f32 = line_height.into();
                if local_y < acc_y + row_h || is_last_line {
                    chosen_visible_offset = vis_byte_offset;
                    break;
                }
                acc_y += row_h;
                vis_byte_offset += 1;
                continue;
            }

            let run = TextRun {
                len: line_str.len(),
                font: font.clone(),
                color: text_color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_text(
                SharedString::from(line_str.to_string()),
                font_size,
                &[run],
                Some(px(wrap_width)),
                None,
            );

            if let Ok(wrapped_lines) = shaped {
                let mut line_total_h = 0.0_f32;
                let mut found_in_line = false;
                let mut sub_offset = 0usize;
                for wl in &wrapped_lines {
                    let h: f32 = wl.size(line_height).height.into();
                    let rel_y = (local_y - (acc_y + line_total_h)).max(0.0);
                    if local_y < acc_y + line_total_h + h || is_last_line {
                        let clamped_y = rel_y.min((h - 0.5).max(0.0));
                        let idx_in_wl = match wl.closest_index_for_position(
                            point(px(local_x), px(clamped_y)),
                            line_height,
                        ) {
                            Ok(i) | Err(i) => i,
                        };
                        chosen_visible_offset = (vis_byte_offset + sub_offset + idx_in_wl)
                            .min(visual_map.visible_text.len());
                        found_in_line = true;
                        break;
                    }
                    line_total_h += h;
                    sub_offset += wl.unwrapped_layout.len;
                }
                if found_in_line {
                    break;
                }
                acc_y += line_total_h.max(line_height_px);
            } else {
                // Fallback proportional estimate if text shaping fails
                let row_h = line_height_px.max(12.0);
                if local_y < acc_y + row_h || is_last_line {
                    let est_char_w = (font_size_px * 0.52).max(4.0);
                    let char_ix = (local_x / est_char_w).round() as usize;
                    let byte_in_line = line_str
                        .char_indices()
                        .nth(char_ix)
                        .map(|(b, _)| b)
                        .unwrap_or(line_str.len());
                    chosen_visible_offset = vis_byte_offset + byte_in_line;
                    break;
                }
                acc_y += row_h;
            }
            vis_byte_offset += line_str.len() + 1;
        }

        let raw_offset = visual_map.raw_offset_for_visible(chosen_visible_offset);
        Some(clamp_char_boundary(raw_block, raw_offset))
    }

    fn sync_active_block_into_document(
        &mut self,
        editor: Entity<TextareaState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(block_idx) = self.active_block_index else {
            return;
        };
        let Some(block) = self.blocks.get(block_idx).cloned() else {
            return;
        };

        let mut new_block_text = editor.read(cx).value().to_string();
        let mut sel = editor.read(cx).selected_range();

        // Trailing-whitespace draft exit normalization (`DEC-002`) when cursor leaves draft within block
        if sel.start == sel.end
            && sel.start != self.active_block_last_cursor
            && let Some(normalized) =
                normalize_draft_on_exit(&new_block_text, self.active_block_last_cursor, sel.start)
        {
            new_block_text = normalized.new_text;
            sel = normalized.new_selection;
            self.suppress_editor_sync = true;
            editor.update(cx, |state, cx| {
                state.set_value(new_block_text.clone(), window, cx);
                state.set_selected_range(sel.clone(), cx);
            });
            self.suppress_editor_sync = false;
        }
        self.active_block_last_cursor = sel.start;

        let old_slice = &self.source[block.range.clone()];
        if old_slice != new_block_text {
            let may_affect_outline = matches!(block.kind, MarkdownBlockKind::Heading { .. })
                || old_slice.contains('#')
                || new_block_text.contains('#')
                || new_block_text.contains("===")
                || new_block_text.contains("---");
            let mut next_source = String::with_capacity(
                self.source.len() - (block.range.end - block.range.start) + new_block_text.len(),
            );
            next_source.push_str(&self.source[..block.range.start]);
            next_source.push_str(&new_block_text);
            next_source.push_str(&self.source[block.range.end..]);
            let delta_end = block.range.start + new_block_text.len();
            self.source = next_source;
            let abs_sel = (block.range.start + sel.start)..(block.range.start + sel.end);
            self.selection = abs_sel.clone();

            // Live structural re-segmentation (`Issue 5`): pressing Enter after a Heading or
            // `![[...]]` media embed, or adding a blank line / sibling block, splits immediately
            // so the Heading/image renders above and new lines use clean body typography!
            if should_resplit_active_block(&block.kind, &new_block_text) {
                self.emit_content_changed(cx);
                self.resegment_and_focus_caret(abs_sel, window, cx);
                self.refresh_slash_menu(cx);
                return;
            }

            // Update active block end in place without tearing down the active editor mid-keystroke
            self.blocks[block_idx].range.end = delta_end;
            let shift: isize =
                new_block_text.len() as isize - (block.range.end - block.range.start) as isize;
            for later in &mut self.blocks[block_idx + 1..] {
                later.range.start = (later.range.start as isize + shift).max(0) as usize;
                later.range.end = (later.range.end as isize + shift).max(0) as usize;
            }

            // Live single-block kind update (e.g. typing `# ` turns Paragraph -> H1 live; deleting
            // `# ` turns H1 -> Paragraph live) without collapsing MediaEmbed/Table/Chart mid-typing.
            let single_parsed = parse_markdown_blocks(&new_block_text);
            if single_parsed.len() == 1 {
                let next_kind = &single_parsed[0].kind;
                let keep_editable_inline = !matches!(
                    next_kind,
                    MarkdownBlockKind::Table(_)
                        | MarkdownBlockKind::Chart { .. }
                        | MarkdownBlockKind::MediaEmbed(_)
                );
                if keep_editable_inline && self.blocks[block_idx].kind != *next_kind {
                    self.blocks[block_idx].kind = next_kind.clone();
                }
            }

            if may_affect_outline {
                self.outline_headings = extract_outline_headings(&self.source);
            }
            self.sync_active_block_placeholder(window, cx);
            self.block_list_state
                .remeasure_items(block_idx..block_idx + 1);
            self.emit_content_changed(cx);
        } else {
            self.selection = (block.range.start + sel.start)..(block.range.start + sel.end);
        }

        self.update_active_block_decorations(cx);
        self.refresh_slash_menu(cx);
        cx.notify();
    }

    fn commit_and_deactivate_active_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block_idx) = self.active_block_index.take() else {
            return;
        };
        if self.highlighted_outline_block == Some(block_idx) {
            self.highlighted_outline_block = None;
        }
        self.active_block_deco_fingerprint = None;
        if let Some(block) = self.blocks.get(block_idx) {
            let current_block_text = &self.source[block.range.clone()];
            // Commit any trailing-whitespace draft when leaving the active block (`DEC-002`)
            if let Some(normalized) = normalize_draft_on_exit(
                current_block_text,
                self.active_block_last_cursor,
                current_block_text.len(),
            ) {
                let mut next = String::with_capacity(self.source.len());
                next.push_str(&self.source[..block.range.start]);
                next.push_str(&normalized.new_text);
                next.push_str(&self.source[block.range.end..]);
                self.source = next;
                self.emit_content_changed(cx);
            }
        }
        self.slash_query = None;
        self.slash_items.clear();
        let prev_scroll = self.block_list_state.logical_scroll_top();
        let prev_len = self.blocks.len();
        self.rebuild_derived_state();
        if self.blocks.len() != prev_len {
            let new_count = self.list_item_count();
            self.block_list_state.reset(new_count);
            self.block_list_state
                .scroll_to(clamp_preserved_list_offset(prev_scroll, new_count));
        } else if block_idx < self.blocks.len() {
            self.block_list_state
                .remeasure_items(block_idx..block_idx + 1);
        }
        let _ = window;
        cx.notify();
    }

    fn update_active_block_decorations(&mut self, cx: &mut Context<Self>) {
        let (text, sel) = {
            let editor = self.active_block_editor.read(cx);
            (editor.value().to_string(), editor.selected_range())
        };
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let fp = (hasher.finish(), sel.clone(), self.theme_tokens.is_dark);
        if self.active_block_deco_fingerprint.as_ref() == Some(&fp) {
            return;
        }
        self.active_block_deco_fingerprint = Some(fp);
        let decs = build_live_markdown_decorations_with_theme(&text, &sel, &self.theme_tokens);
        self.active_block_editor.update(cx, |state, cx| {
            state.set_decorations(decs, cx);
        });
    }

    // -----------------------------------------------------------------------
    // Document Mutation Helpers
    // -----------------------------------------------------------------------

    fn push_undo_snapshot(&mut self) {
        self.undo_stack.push(UndoEntry {
            source: self.source.clone(),
            selection: self.selection.clone(),
        });
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn replace_document(
        &mut self,
        new_source: String,
        new_selection: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.source = new_source;
        self.selection = clamp_char_boundary(&self.source, new_selection.start)
            ..clamp_char_boundary(&self.source, new_selection.end);
        self.rebuild_derived_state();
        self.sync_source_editor_from_doc(window, cx);
        if let Some(active_idx) = self.active_block_index {
            if let Some(block) = self.blocks.get(active_idx) {
                let rel_start = self
                    .selection
                    .start
                    .saturating_sub(block.range.start)
                    .min(block.range.len());
                let rel_end = self
                    .selection
                    .end
                    .saturating_sub(block.range.start)
                    .min(block.range.len());
                self.suppress_editor_sync = true;
                self.active_block_editor.update(cx, |state, cx| {
                    state.set_value(self.source[block.range.clone()].to_string(), window, cx);
                    state.set_selected_range(rel_start..rel_end, cx);
                });
                self.suppress_editor_sync = false;
                self.update_active_block_decorations(cx);
            } else {
                self.active_block_index = None;
            }
        }
        self.emit_content_changed(cx);
        cx.notify();
    }

    fn sync_source_editor_from_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_editor_sync = true;
        self.source_editor.update(cx, |state, cx| {
            state.set_value(self.source.clone(), window, cx);
            state.set_selected_range(self.selection.clone(), cx);
        });
        self.suppress_editor_sync = false;
    }

    fn rebuild_derived_state(&mut self) {
        let prev_len = self.blocks.len();
        if self.file_kind == DocumentFileKind::Markdown {
            self.blocks = parse_markdown_blocks(&self.source);
            self.outline_headings = extract_outline_headings(&self.source);
            let live_table_keys: std::collections::HashSet<usize> = self
                .blocks
                .iter()
                .filter_map(|b| match &b.kind {
                    MarkdownBlockKind::Table(t) => Some(t.from),
                    _ => None,
                })
                .collect();
            let live_chart_keys: std::collections::HashSet<usize> = self
                .blocks
                .iter()
                .filter_map(|b| match &b.kind {
                    MarkdownBlockKind::Chart { .. } => Some(b.range.start),
                    _ => None,
                })
                .collect();
            let live_media_starts: std::collections::HashSet<usize> = self
                .blocks
                .iter()
                .filter_map(|b| match &b.kind {
                    MarkdownBlockKind::MediaEmbed(_) | MarkdownBlockKind::Paragraph => {
                        Some(b.range.start)
                    }
                    _ => None,
                })
                .collect();
            self.table_widgets
                .retain(|k, _| live_table_keys.contains(k));
            self.chart_widgets
                .retain(|k, _| live_chart_keys.contains(k));
            self.media_widgets
                .retain(|(start, _), _| live_media_starts.contains(start));
        } else {
            self.blocks.clear();
            self.outline_headings.clear();
            self.table_widgets.clear();
            self.chart_widgets.clear();
            self.media_widgets.clear();
        }
        if self.blocks.len() != prev_len {
            let prev_scroll = self.block_list_state.logical_scroll_top();
            self.sync_block_list_state(false, Some(prev_scroll));
        }
    }

    fn emit_content_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(EditorViewEvent::ContentChanged {
            session_key: self.session_key.clone(),
            content: self.source.clone(),
        });
    }

    fn current_selection(&self, cx: &App) -> Range<usize> {
        if self.mode == EditorMode::EditSource {
            return self.source_editor.read(cx).selected_range();
        }
        if let Some(idx) = self.active_block_index
            && let Some(block) = self.blocks.get(idx)
        {
            let rel = self.active_block_editor.read(cx).selected_range();
            return (block.range.start + rel.start)..(block.range.start + rel.end);
        }
        self.selection.clone()
    }

    fn apply_text_transform(
        &mut self,
        transform: impl FnOnce(&str, Range<usize>) -> Option<TextEditResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let sel = self.current_selection(cx);
        if let Some(res) = transform(&self.source, sel) {
            self.push_undo_snapshot();
            self.replace_document(res.new_text, res.new_selection, window, cx);
        }
    }

    fn apply_markdown_formatting(
        &mut self,
        transform: impl FnOnce(&str, Range<usize>) -> Option<TextEditResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only || self.file_kind != DocumentFileKind::Markdown {
            return;
        }
        let sel = self.current_selection(cx);
        if is_inside_fenced_code(&self.source, sel.start) {
            return;
        }
        self.apply_text_transform(transform, window, cx);
    }

    fn insert_builtin_template(
        &mut self,
        cmd: BuiltinSlashCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sel = self.current_selection(cx);
        if let Some(res) =
            apply_builtin_slash_command(&self.source, sel, cmd, self.file_kind, self.read_only)
        {
            self.push_undo_snapshot();
            self.replace_document(res.new_text, res.new_selection, window, cx);
        } else {
            cx.emit(EditorViewEvent::Notice {
                message: "Place the cursor in editable Markdown outside a code block.".into(),
            });
        }
    }

    // -----------------------------------------------------------------------
    // Slash Menu & Custom Template Execution (`DEC-022`)
    // -----------------------------------------------------------------------

    fn refresh_slash_menu(&mut self, cx: &App) {
        if self.read_only || self.mode == EditorMode::View {
            self.slash_query = None;
            self.slash_items.clear();
            return;
        }
        let sel = self.current_selection(cx);
        if sel.start != sel.end {
            self.slash_query = None;
            self.slash_items.clear();
            return;
        }
        if let Some(q) = detect_slash_query(&self.source, sel.start, self.file_kind, self.read_only)
        {
            let items = filter_slash_items(&q.query, &self.custom_templates);
            if items.is_empty() {
                self.slash_query = None;
                self.slash_items.clear();
            } else {
                self.slash_selected_index = self.slash_selected_index.min(items.len() - 1);
                self.slash_query = Some(q);
                self.slash_items = items;
            }
        } else {
            self.slash_query = None;
            self.slash_items.clear();
        }
    }

    fn accept_slash_item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self.slash_query.clone() else {
            return;
        };
        let Some(item) = self.slash_items.get(index).cloned() else {
            return;
        };
        self.slash_query = None;
        self.slash_items.clear();

        let result = match item.kind {
            SlashMenuItemKind::Builtin(cmd) => apply_builtin_slash_command(
                &self.source,
                query.range,
                cmd,
                self.file_kind,
                self.read_only,
            ),
            SlashMenuItemKind::CustomTemplate(entry) => {
                match validate_custom_template_revision(&entry, &self.custom_templates) {
                    Ok(live) => apply_custom_template_insertion(
                        &self.source,
                        query.range,
                        &live.content,
                        self.file_kind,
                        self.read_only,
                    ),
                    Err(msg) => {
                        cx.emit(EditorViewEvent::Notice {
                            message: msg.to_string(),
                        });
                        None
                    }
                }
            }
        };

        if let Some(res) = result {
            self.push_undo_snapshot();
            self.replace_document(res.new_text, res.new_selection, window, cx);
        }
    }

    // -----------------------------------------------------------------------
    // Right-Click Context Menu (`Search`, `Cut`, `Copy`, `Paste` + Formatting)
    // -----------------------------------------------------------------------

    fn build_context_menu(&self, cx: &App) -> NativeMenu {
        let sel = self.current_selection(cx);
        let has_selection = sel.start != sel.end;
        let editable = !self.read_only && self.mode != EditorMode::View;
        let is_md_editable = editable
            && self.file_kind == DocumentFileKind::Markdown
            && !is_inside_fenced_code(&self.source, sel.start);
        self.build_context_menu_with_state(has_selection, editable, is_md_editable)
    }

    fn build_context_menu_with_state(
        &self,
        has_selection: bool,
        editable: bool,
        is_md_editable: bool,
    ) -> NativeMenu {
        let specs = build_context_menu_spec(has_selection, editable, is_md_editable);
        let mut menu = NativeMenu::new();
        for item in specs {
            menu = match item.kind {
                EditorContextMenuItemKind::Search => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(ContentSearch))
                }
                EditorContextMenuItemKind::Cut => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(InputCut))
                }
                EditorContextMenuItemKind::Copy => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(InputCopy))
                }
                EditorContextMenuItemKind::Paste => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(InputPaste))
                }
                EditorContextMenuItemKind::SaveTemplate => menu.menu_with_disabled(
                    item.label,
                    item.disabled,
                    Box::new(SaveSelectionAsTemplate),
                ),
                EditorContextMenuItemKind::SelectAll => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(InputSelectAll))
                }
                EditorContextMenuItemKind::Separator => menu.separator(),
                EditorContextMenuItemKind::HeadingSubmenu => {
                    let heading_submenu = NativeMenu::new()
                        .menu("Header 1", Box::new(SetHeading1))
                        .menu("Header 2", Box::new(SetHeading2))
                        .menu("Header 3", Box::new(SetHeading3));
                    menu.submenu(item.label, heading_submenu)
                }
                EditorContextMenuItemKind::Table => {
                    menu.menu_with_disabled(item.label, item.disabled, Box::new(InsertTable))
                }
                EditorContextMenuItemKind::ChartSubmenu => {
                    let chart_submenu = NativeMenu::new()
                        .menu("Bar", Box::new(InsertChartBar))
                        .menu("Line", Box::new(InsertChartLine))
                        .menu("Area", Box::new(InsertChartArea))
                        .menu("Pie", Box::new(InsertChartPie))
                        .menu("Doughnut", Box::new(InsertChartDoughnut));
                    menu.submenu(item.label, chart_submenu)
                }
            };
        }
        menu
    }

    /// Resolve currently selected text across active `Editor`/`Textarea`, `doc_selection_range`,
    /// AND rendered `TextView`s.
    fn selected_text_for_action(&self, window: &mut Window, cx: &mut App) -> Option<String> {
        if let Some(ref range) = self.doc_selection_range
            && range.start < range.end
            && range.end <= self.source.len()
        {
            return Some(self.source[range.clone()].to_string());
        }
        let sel = self.current_selection(cx);
        if sel.start < sel.end && sel.end <= self.source.len() {
            return Some(self.source[sel].to_string());
        }
        let rendered = TextSelection::selected_text(window, cx);
        if !rendered.is_empty() {
            return Some(rendered);
        }
        self.last_rendered_selection.clone()
    }

    // -----------------------------------------------------------------------
    // Sync & Build Interactive Block Widgets (`Table` & `Chart`)
    // -----------------------------------------------------------------------

    fn ensure_table_widget(
        &mut self,
        table: &crate::editor::table::TableModel,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InteractiveTableWidget> {
        let key = table.from;
        let is_selected = self
            .doc_selection_range
            .as_ref()
            .is_some_and(|r| r.start < table.to && r.end > table.from);
        if let Some(existing) = self.table_widgets.get(&key) {
            if !existing.read(cx).matches_table(table, read_only) {
                existing.update(cx, |w, cx| w.sync_table(table.clone(), read_only, cx));
            }
            existing.update(cx, |w, cx| w.set_selected(is_selected, cx));
            return existing.clone();
        }
        let widget = cx.new(|_| InteractiveTableWidget::new(table.clone(), read_only));
        widget.update(cx, |w, cx| w.set_selected(is_selected, cx));
        let sub = cx.subscribe_in(
            &widget,
            window,
            |this, _, event: &TableWidgetEvent, window, cx| match event {
                TableWidgetEvent::TableChanged {
                    from,
                    to,
                    replacement,
                } => {
                    if this.read_only || *from > *to || *to > this.source.len() {
                        return;
                    }
                    this.push_undo_snapshot();
                    let mut next = String::with_capacity(this.source.len() + replacement.len());
                    next.push_str(&this.source[..*from]);
                    next.push_str(replacement);
                    next.push_str(&this.source[*to..]);
                    this.source = next;
                    this.rebuild_derived_state();
                    this.emit_content_changed(cx);
                    cx.notify();
                }
                TableWidgetEvent::DeleteRequested { from, to } => {
                    if this.read_only || *from > *to || *to > this.source.len() {
                        return;
                    }
                    this.push_undo_snapshot();
                    let res = delete_document_range(&this.source, *from..*to);
                    this.clear_doc_selection(window, cx);
                    this.replace_document(res.new_text, res.new_selection, window, cx);
                }
                TableWidgetEvent::ExitUp { from } => {
                    if let Some(prev_idx) = this
                        .blocks
                        .iter()
                        .rposition(|b| b.range.end <= *from && b.range.start < *from)
                    {
                        let len = this.blocks[prev_idx].range.len();
                        this.activate_block(prev_idx, Some(len), window, cx);
                    }
                }
                TableWidgetEvent::ExitDown { to } => {
                    if let Some(next_idx) = this.blocks.iter().position(|b| b.range.start >= *to) {
                        this.activate_block(next_idx, Some(0), window, cx);
                    } else if !this.read_only {
                        // Table is the last block: insert a clean line below so the user can keep typing
                        let mut next = this.source.clone();
                        if !next.ends_with('\n') {
                            next.push('\n');
                        }
                        let caret = next.len();
                        this.source = next;
                        this.emit_content_changed(cx);
                        this.resegment_and_focus_caret(caret..caret, window, cx);
                    }
                }
            },
        );
        self.widget_subscriptions.push(sub);
        self.table_widgets.insert(key, widget.clone());
        widget
    }

    fn ensure_chart_widget(
        &mut self,
        block_range: Range<usize>,
        yaml_range: Range<usize>,
        yaml: &str,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Entity<ChartBlockView> {
        let key = block_range.start;
        let session_key = self.session_key.clone();
        if let Some(existing) = self.chart_widgets.get(&key) {
            if !existing.read(cx).matches_state(
                &session_key,
                &block_range,
                &yaml_range,
                yaml,
                read_only,
            ) {
                existing.update(cx, |w, cx| {
                    w.sync(
                        session_key,
                        block_range.clone(),
                        yaml_range.clone(),
                        yaml.to_string(),
                        read_only,
                        cx,
                    )
                });
            }
            return existing.clone();
        }
        let widget = cx.new(|_| {
            ChartBlockView::new(
                session_key,
                block_range.clone(),
                yaml_range.clone(),
                yaml.to_string(),
                read_only,
            )
        });
        let sub = cx.subscribe(
            &widget,
            |this, _, event: &ChartWidgetEvent, cx| match event {
                ChartWidgetEvent::EditRequested {
                    session_key,
                    block_range,
                    yaml_range,
                    yaml,
                } => {
                    if !this.read_only && *session_key == this.session_key {
                        cx.emit(EditorViewEvent::EditChartRequested {
                            session_key: session_key.clone(),
                            block_range: block_range.clone(),
                            yaml_range: yaml_range.clone(),
                            yaml: yaml.clone(),
                        });
                    }
                }
                ChartWidgetEvent::DeleteRequested {
                    session_key,
                    block_range,
                } => {
                    if !this.read_only
                        && *session_key == this.session_key
                        && block_range.start <= block_range.end
                        && block_range.end <= this.source.len()
                    {
                        this.push_undo_snapshot();
                        let mut next = String::with_capacity(this.source.len());
                        next.push_str(&this.source[..block_range.start]);
                        next.push_str(&this.source[block_range.end..]);
                        this.source = next;
                        this.selection = block_range.start..block_range.start;
                        this.rebuild_derived_state();
                        this.emit_content_changed(cx);
                        cx.notify();
                    }
                }
            },
        );
        self.widget_subscriptions.push(sub);
        self.chart_widgets.insert(key, widget.clone());
        widget
    }

    #[allow(clippy::too_many_arguments)]
    fn ensure_media_widget(
        &mut self,
        block_start: usize,
        sub_idx: usize,
        block_index: usize,
        spec: &MediaEmbedSpec,
        read_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InlineMediaEmbedView> {
        let key = (block_start, sub_idx);
        let resolved = resolve_media_embed_path(
            &spec.target,
            self.file_path.as_deref(),
            &self.collection_file_paths,
        );
        if let Some(existing) = self.media_widgets.get(&key) {
            if !existing
                .read(cx)
                .matches(spec, resolved.as_ref(), read_only)
            {
                existing.update(cx, |w, cx| {
                    w.sync(block_index, spec.clone(), resolved.clone(), read_only, cx);
                });
            }
            return existing.clone();
        }
        let spec_owned = spec.clone();
        let widget = cx
            .new(|cx| InlineMediaEmbedView::new(block_index, spec_owned, resolved, read_only, cx));
        let sub = cx.subscribe_in(
            &widget,
            window,
            |this, _, event: &InlineMediaEmbedEvent, window, cx| match event {
                InlineMediaEmbedEvent::EditSourceRequested { block_index } => {
                    if !this.read_only && this.mode == EditorMode::EditRender {
                        this.activate_block(*block_index, None, window, cx);
                    }
                }
                InlineMediaEmbedEvent::OpenInTabRequested { path } => {
                    cx.emit(EditorViewEvent::OpenMediaPathRequested { path: path.clone() });
                }
            },
        );
        self.widget_subscriptions.push(sub);
        self.media_widgets.insert(key, widget.clone());
        widget
    }

    /// Attempt Obsidian-style paste of clipboard images or copied media files.
    /// Returns `true` when media was handled (persisted + embed inserted + event emitted).
    fn try_paste_media(
        &mut self,
        item: Option<&ClipboardItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only
            || self.file_kind != DocumentFileKind::Markdown
            || self.mode == EditorMode::View
        {
            return false;
        }
        let Some(payload) = extract_clipboard_media(item) else {
            return false;
        };

        let target_dir = self
            .file_path
            .as_deref()
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf))
            .or_else(|| self.fallback_attachment_dir.clone());
        let Some(target_dir) = target_dir else {
            cx.emit(EditorViewEvent::Notice {
                message: "Save this note to a folder before pasting media attachments.".into(),
            });
            return true;
        };

        let pasted = match save_pasted_media(payload, &target_dir) {
            Ok(files) => files,
            Err(err) => {
                cx.emit(EditorViewEvent::Notice { message: err });
                return true;
            }
        };

        let embed_block = pasted
            .iter()
            .map(|f| f.markdown_embed.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let saved_paths: Vec<String> = pasted
            .iter()
            .map(|f| f.path.to_string_lossy().replace('\\', "/"))
            .collect();

        // Register paths locally right away so inline rendering resolves immediately on next frame.
        for path in &saved_paths {
            if !self.collection_file_paths.iter().any(|p| p == path) {
                self.collection_file_paths.push(path.clone());
            }
        }

        let sel = if self.mode == EditorMode::EditRender && self.active_block_index.is_none() {
            if let Some(ref doc_sel) = self.doc_selection_range {
                doc_sel.clone()
            } else {
                let end = self.source.len();
                end..end
            }
        } else {
            self.current_selection(cx)
        };
        let start = clamp_char_boundary(&self.source, sel.start);
        let end = clamp_char_boundary(&self.source, sel.end);

        let needs_leading_nl = start > 0 && !self.source[..start].ends_with('\n');
        let needs_trailing_nl =
            self.mode == EditorMode::EditRender && !self.source[end..].starts_with('\n');
        let mut insert_str = String::new();
        if needs_leading_nl {
            insert_str.push('\n');
        }
        insert_str.push_str(&embed_block);
        if needs_trailing_nl {
            insert_str.push('\n');
        }

        self.push_undo_snapshot();
        let mut next = String::with_capacity(self.source.len() + insert_str.len());
        next.push_str(&self.source[..start]);
        next.push_str(&insert_str);
        next.push_str(&self.source[end..]);
        let new_caret = start + insert_str.len();

        // In Write mode, re-segment immediately so the pasted image/media renders above while
        // the caret stays ready on the line right below it!
        if self.mode == EditorMode::EditRender {
            self.source = next;
            self.sync_source_editor_from_doc(window, cx);
            self.emit_content_changed(cx);
            self.resegment_and_focus_caret(new_caret..new_caret, window, cx);
        } else {
            self.replace_document(next, new_caret..new_caret, window, cx);
        }
        cx.emit(EditorViewEvent::MediaFilesPasted { paths: saved_paths });
        true
    }

    fn make_text_view_hooks(
        &self,
        block_offset: usize,
        read_only: bool,
        cx: &Context<Self>,
    ) -> MarkdownTextViewHooks {
        let weak = cx.entity().downgrade();
        let status_lookup = self.wikilink_status_resolver.clone();
        let copied_code_key = self.copied_code_key.clone();

        let weak_link = weak.clone();
        let on_link_click = Arc::new(
            move |url: &SharedString,
                  _event: &gpui_kit::ClickEvent,
                  _window: &mut Window,
                  cx: &mut App| {
                if url.starts_with(WIKILINK_URI_PREFIX) {
                    if let Some((token, _)) = decode_wikilink_href(url.as_ref()) {
                        let _ = weak_link.update(cx, |_, cx| {
                            cx.emit(EditorViewEvent::WikiLinkClicked { token });
                        });
                    }
                } else {
                    cx.open_url(url.as_ref());
                }
            },
        );

        let weak_copy = weak.clone();
        let on_code_copy = Arc::new(
            move |key: String, body: String, _window: &mut Window, cx: &mut App| {
                cx.write_to_clipboard(ClipboardItem::new_string(body));
                let _ = weak_copy.update(cx, |this, cx| {
                    this.copied_code_key = Some(key);
                    this.copy_reset_task = Some(cx.spawn(async move |w, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1500))
                            .await;
                        let _ = w.update(cx, |this, cx| {
                            this.copied_code_key = None;
                            cx.notify();
                        });
                    }));
                    cx.emit(EditorViewEvent::Notice {
                        message: "Code copied to clipboard.".into(),
                    });
                    cx.notify();
                });
            },
        );

        let on_task_toggle = if !read_only {
            let weak_task = weak.clone();
            Some(Arc::new(
                move |raw_marker_range: Range<usize>,
                      checked: bool,
                      window: &mut Window,
                      cx: &mut App| {
                    let _ = weak_task.update(cx, |this, cx| {
                        if this.read_only {
                            return;
                        }
                        let abs_start = block_offset + raw_marker_range.start;
                        let abs_end = block_offset + raw_marker_range.end;
                        if abs_end <= this.source.len() && abs_end - abs_start == 3 {
                            this.push_undo_snapshot();
                            let replacement = if checked { "[x]" } else { "[ ]" };
                            let mut next = String::with_capacity(this.source.len());
                            next.push_str(&this.source[..abs_start]);
                            next.push_str(replacement);
                            next.push_str(&this.source[abs_end..]);
                            this.replace_document(next, abs_start..abs_end, window, cx);
                        }
                    });
                },
            )
                as Arc<
                    dyn Fn(Range<usize>, bool, &mut Window, &mut App) + Send + Sync,
                >)
        } else {
            None
        };

        MarkdownTextViewHooks {
            read_only,
            status_lookup,
            on_link_click,
            on_task_toggle,
            on_code_copy,
            copied_code_key,
        }
    }

    fn cached_preprocessed_markdown(&mut self, render_slice: &str) -> SharedString {
        let mut hasher = DefaultHasher::new();
        self.render_version.hash(&mut hasher);
        render_slice.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(cached) = self.block_markdown_cache.get(&key) {
            return cached.clone();
        }
        if self.block_markdown_cache.len() > 2048 {
            self.block_markdown_cache.clear();
        }
        let resolver = self.wikilink_status_resolver.clone();
        let processed = SharedString::from(preprocess_markdown_for_text_view(
            render_slice,
            move |name| (resolver)(name),
        ));
        self.block_markdown_cache.insert(key, processed.clone());
        processed
    }

    fn block_top_margin(
        prev_kind: Option<&MarkdownBlockKind>,
        kind: &MarkdownBlockKind,
    ) -> gpui_kit::Pixels {
        if prev_kind.is_none() {
            return px(0.0);
        }
        match (prev_kind, kind) {
            (Some(MarkdownBlockKind::ListItem { .. }), MarkdownBlockKind::ListItem { .. }) => {
                px(1.0)
            }
            (_, MarkdownBlockKind::Heading { level: 1, .. }) => px(20.0),
            (_, MarkdownBlockKind::Heading { level: 2, .. }) => px(16.0),
            (_, MarkdownBlockKind::Heading { .. }) => px(12.0),
            _ => px(8.0),
        }
    }

    // -----------------------------------------------------------------------
    // Render Surfaces (Virtualized with `gpui::list` for 60-144 FPS scrolling!)
    // -----------------------------------------------------------------------

    fn render_markdown_block_item(
        &mut self,
        i: usize,
        is_write_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let note_width_px = self.theme_tokens.note_width.max(480.0);
        let max_width = if self.theme_tokens.note_layout_wide {
            None
        } else {
            Some(px(note_width_px))
        };
        let block_count = self.blocks.len();

        let wrap_item =
            |el: AnyElement, top_margin: gpui_kit::Pixels, is_first: bool| -> AnyElement {
                let mut inner = div().w_full().mt(top_margin);
                if let Some(w) = max_width {
                    inner = inner.max_w(w).mx_auto();
                }
                div()
                    .w_full()
                    .px(px(40.0))
                    .when(is_first, |d| d.pt(px(24.0)))
                    .child(inner.child(el))
                    .into_any_element()
            };

        // Final virtual row: trailing click zone (Write) or bottom breathing room (Read)
        if i >= block_count {
            if is_write_mode {
                let last_idx = block_count.saturating_sub(1);
                return wrap_item(
                    div()
                        .id("live-block-tail-click")
                        .w_full()
                        .min_h(px(140.0))
                        .pb(px(88.0))
                        .cursor_text()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.activate_block(last_idx, None, window, cx);
                        }))
                        .into_any_element(),
                    px(8.0),
                    block_count == 0,
                );
            } else {
                return div().w_full().h(px(88.0)).into_any_element();
            }
        }

        let block_idx = self.blocks[i].index;
        let block_range = self.blocks[i].range.clone();
        let top_margin = {
            let prev = i
                .checked_sub(1)
                .and_then(|p| self.blocks.get(p))
                .map(|b| &b.kind);
            Self::block_top_margin(prev, &self.blocks[i].kind)
        };
        let is_first = i == 0;
        let is_active = is_write_mode && self.active_block_index == Some(block_idx);

        if is_active {
            // Refresh live Markdown decorations when selection moved without text change
            self.update_active_block_decorations(cx);

            let is_markdown = self.file_kind == DocumentFileKind::Markdown;
            let read_only = self.read_only;
            let weak_paste = cx.entity().downgrade();
            let weak_menu = cx.entity().downgrade();
            let theme = cx.theme();
            let body_font = theme.font_family.clone();
            let mono_font = theme.mono_font_family.clone();
            let base_font_px: f32 = theme.font_size.into();
            let mono_font_px: f32 = theme.mono_font_size.into();
            let border_color = theme.border;
            let code_edit_bg = theme.secondary.opacity(0.45);
            let prose_line_height = self.theme_tokens.line_height.clamp(1.3, 2.2);

            let (
                font_family,
                font_size_px,
                line_height_ratio,
                font_weight,
                is_code_like,
                is_quote,
                list_indent_px,
            ) = match &self.blocks[i].kind {
                MarkdownBlockKind::Heading { level, .. } => {
                    let scale = match level {
                        1 => 1.85_f32,
                        2 => 1.45,
                        3 => 1.22,
                        _ => 1.08,
                    };
                    let weight = match level {
                        1 => FontWeight::EXTRA_BOLD,
                        2 => FontWeight::BOLD,
                        _ => FontWeight::SEMIBOLD,
                    };
                    let lh = match level {
                        1 => 1.3,
                        2 => 1.35,
                        _ => 1.4,
                    };
                    (
                        body_font,
                        (base_font_px * scale).clamp(13.0, 44.0),
                        lh,
                        weight,
                        false,
                        false,
                        0.0,
                    )
                }
                MarkdownBlockKind::FencedCode { .. } | MarkdownBlockKind::Frontmatter => (
                    mono_font,
                    mono_font_px,
                    1.5,
                    FontWeight::NORMAL,
                    true,
                    false,
                    0.0,
                ),
                MarkdownBlockKind::Blockquote { .. } => (
                    body_font,
                    base_font_px,
                    prose_line_height,
                    FontWeight::NORMAL,
                    false,
                    true,
                    0.0,
                ),
                MarkdownBlockKind::ListItem { indent_spaces } => (
                    body_font,
                    base_font_px,
                    prose_line_height,
                    FontWeight::NORMAL,
                    false,
                    false,
                    ((indent_spaces / 2).min(6) as f32) * 20.0,
                ),
                _ => (
                    body_font,
                    base_font_px,
                    prose_line_height,
                    FontWeight::NORMAL,
                    false,
                    false,
                    0.0,
                ),
            };

            let active_editor = Textarea::new(&self.active_block_editor)
                .xsmall()
                .appearance(false)
                .bordered(false)
                .bg(transparent_black())
                .font_family(font_family)
                .text_size(px(font_size_px))
                .font_weight(font_weight)
                .line_height(relative(line_height_ratio))
                .readonly(read_only)
                .context_menu(move |_menu, _window, cx| {
                    weak_menu
                        .read_with(cx, |this, cx| this.build_context_menu(cx))
                        .unwrap_or_default()
                })
                .on_paste(move |item, window, cx| {
                    let handled_media = weak_paste
                        .update(cx, |this, cx| this.try_paste_media(Some(item), window, cx))
                        .unwrap_or(false);
                    if handled_media {
                        return true;
                    }
                    let Some(clip_text) = item.text() else {
                        return false;
                    };
                    weak_paste
                        .update(cx, |this, cx| {
                            let sel = this.current_selection(cx);
                            if let Some(res) = smart_url_paste(
                                &this.source,
                                sel,
                                &clip_text,
                                is_markdown,
                                this.read_only,
                            ) {
                                this.push_undo_snapshot();
                                this.replace_document(res.new_text, res.new_selection, window, cx);
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false)
                });

            // Cancel `Size::XSmall`'s 4px horizontal input padding so text aligns at exact 0.0px
            // with the rendered `TextView::markdown` (zero indentation jump, zero inner scrollbar).
            let active_bounds_map = self.rendered_block_bounds.clone();
            let active_wrapper = div()
                .on_children_prepainted(move |children_bounds, _, _| {
                    if let Some(b) = children_bounds.first() {
                        active_bounds_map.borrow_mut().insert(block_idx, *b);
                    }
                })
                .id(("live-block-active", block_idx))
                .w_full()
                .when(list_indent_px > 0.0, |el| el.pl(px(list_indent_px)))
                .when(!is_code_like && !is_quote, |el| {
                    el.ml(px(-4.0)).mr(px(-4.0))
                })
                .when(is_code_like, |el| {
                    el.rounded_md().bg(code_edit_bg).px_2().py_1()
                })
                .when(is_quote, |el| {
                    el.border_l_2().border_color(border_color).pl_3()
                })
                .capture_action(cx.listener(move |this, _: &MoveUp, window, cx| {
                    if !this.slash_items.is_empty() {
                        this.slash_selected_index = this
                            .slash_selected_index
                            .checked_sub(1)
                            .unwrap_or(this.slash_items.len() - 1);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let (on_first, _) = this.active_block_cursor_visual_edge(cx);
                    if !on_first || active_idx == 0 {
                        return;
                    }
                    let char_col = {
                        let st = this.active_block_editor.read(cx);
                        let val = st.value();
                        let cur = st.selected_range().start.min(val.len());
                        let ls = val[..cur].rfind('\n').map(|n| n + 1).unwrap_or(0);
                        val[ls..cur].chars().count()
                    };
                    if this.navigate_to_adjacent_block(active_idx, -1, Some(char_col), window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, _: &MoveDown, window, cx| {
                    if !this.slash_items.is_empty() {
                        this.slash_selected_index =
                            (this.slash_selected_index + 1) % this.slash_items.len();
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let (_, on_last) = this.active_block_cursor_visual_edge(cx);
                    if !on_last || active_idx + 1 >= this.blocks.len() {
                        return;
                    }
                    let char_col = {
                        let st = this.active_block_editor.read(cx);
                        let val = st.value();
                        let cur = st.selected_range().start.min(val.len());
                        let ls = val[..cur].rfind('\n').map(|n| n + 1).unwrap_or(0);
                        val[ls..cur].chars().count()
                    };
                    if this.navigate_to_adjacent_block(active_idx, 1, Some(char_col), window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, _: &MoveLeft, window, cx| {
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let sel = this.active_block_editor.read(cx).selected_range();
                    if sel.start == 0
                        && sel.end == 0
                        && active_idx > 0
                        && this.navigate_to_adjacent_block(active_idx, -1, None, window, cx)
                    {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, _: &MoveRight, window, cx| {
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let (sel, len) = {
                        let st = this.active_block_editor.read(cx);
                        (st.selected_range(), st.value().len())
                    };
                    if sel.start == len
                        && sel.end == len
                        && active_idx + 1 < this.blocks.len()
                        && this.navigate_to_adjacent_block(active_idx, 1, None, window, cx)
                    {
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, _: &InputBackspace, window, cx| {
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let sel = this.active_block_editor.read(cx).selected_range();
                    if sel.start == 0 && sel.end == 0 {
                        if let Some(res) = merge_adjacent_blocks_on_backspace(
                            &this.source,
                            &this.blocks,
                            active_idx,
                        ) {
                            this.push_undo_snapshot();
                            this.source = res.new_text;
                            this.sync_source_editor_from_doc(window, cx);
                            this.emit_content_changed(cx);
                            this.resegment_and_focus_caret(res.new_selection, window, cx);
                            cx.stop_propagation();
                        }
                    } else if sel.start == sel.end {
                        let abs_sel = this.current_selection(cx);
                        if !in_fenced_code_body(&this.source, &abs_sel)
                            && let Some(res) = markdown_asymmetric_backspace(&this.source, abs_sel)
                        {
                            this.push_undo_snapshot();
                            this.source = res.new_text;
                            this.sync_source_editor_from_doc(window, cx);
                            this.emit_content_changed(cx);
                            this.resegment_and_focus_caret(res.new_selection, window, cx);
                            cx.stop_propagation();
                        }
                    }
                }))
                .capture_action(cx.listener(move |this, _: &InputDelete, window, cx| {
                    let Some(active_idx) = this.active_block_index else {
                        return;
                    };
                    let (sel, len) = {
                        let st = this.active_block_editor.read(cx);
                        (st.selected_range(), st.value().len())
                    };
                    if sel.start == len
                        && sel.end == len
                        && let Some(res) =
                            merge_adjacent_blocks_on_delete(&this.source, &this.blocks, active_idx)
                    {
                        this.push_undo_snapshot();
                        this.source = res.new_text;
                        this.sync_source_editor_from_doc(window, cx);
                        this.emit_content_changed(cx);
                        this.resegment_and_focus_caret(res.new_selection, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, action: &InputEnter, window, cx| {
                    if !this.slash_items.is_empty() {
                        let idx = this.slash_selected_index;
                        this.accept_slash_item(idx, window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if action.secondary || action.shift || this.read_only {
                        return;
                    }
                    let abs_sel = this.current_selection(cx);
                    if let Some(res) =
                        handle_smart_enter(&this.source, abs_sel, true, this.read_only)
                    {
                        this.push_undo_snapshot();
                        this.source = res.new_text;
                        this.sync_source_editor_from_doc(window, cx);
                        this.emit_content_changed(cx);
                        this.resegment_and_focus_caret(res.new_selection, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .capture_action(cx.listener(move |this, _: &InputSelectAll, window, cx| {
                    if this.source.is_empty() {
                        return;
                    }
                    this.commit_and_deactivate_active_block(window, cx);
                    let full = 0..this.source.len();
                    this.set_doc_selection(Some(full), cx);
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                    cx.stop_propagation();
                }))
                .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .child(active_editor)
                .into_any_element();

            return wrap_item(active_wrapper, top_margin, is_first);
        }

        let read_only = !is_write_mode;
        let is_outline_highlighted = self.highlighted_outline_block == Some(block_idx);
        let is_doc_selected = is_write_mode
            && self
                .doc_selection_range
                .as_ref()
                .is_some_and(|r| r.start < block_range.end && r.end > block_range.start);
        let has_native_text_sel = TextSelection::has_selection(window, cx);
        let show_block_sel_bg = is_doc_selected && !has_native_text_sel;
        let outline_highlight_bg = cx.theme().selection;
        let doc_sel_bg = cx.theme().selection.opacity(0.32);
        let doc_sel_border = cx.theme().accent;
        let id_prefix = if is_write_mode {
            "live-md-block"
        } else {
            "read-md-block"
        };

        let is_drag_click = |event: &ClickEvent| -> bool {
            if let ClickEvent::Mouse(mouse) = event {
                let dx: f32 = (mouse.up.position.x - mouse.down.position.x).abs().into();
                let dy: f32 = (mouse.up.position.y - mouse.down.position.y).abs().into();
                dx > 4.0 || dy > 4.0
            } else {
                false
            }
        };

        match self.blocks[i].kind.clone() {
            MarkdownBlockKind::Table(table) => {
                let widget = self.ensure_table_widget(&table, read_only, window, cx);
                let bounds_map = self.rendered_block_bounds.clone();
                let wrapped = div()
                    .on_children_prepainted(move |children_bounds, _, _| {
                        if let Some(b) = children_bounds.first() {
                            bounds_map.borrow_mut().insert(block_idx, *b);
                        }
                    })
                    .w_full()
                    .child(widget)
                    .into_any_element();
                wrap_item(wrapped, top_margin, is_first)
            }
            MarkdownBlockKind::Chart {
                yaml_range, yaml, ..
            } => {
                let widget =
                    self.ensure_chart_widget(block_range, yaml_range, &yaml, read_only, cx);
                let bounds_map = self.rendered_block_bounds.clone();
                let wrapped = div()
                    .on_children_prepainted(move |children_bounds, _, _| {
                        if let Some(b) = children_bounds.first() {
                            bounds_map.borrow_mut().insert(block_idx, *b);
                        }
                    })
                    .w_full()
                    .when(is_doc_selected, |d| {
                        d.rounded_md()
                            .border_2()
                            .border_color(doc_sel_border)
                            .bg(doc_sel_bg)
                    })
                    .child(widget)
                    .into_any_element();
                wrap_item(wrapped, top_margin, is_first)
            }
            MarkdownBlockKind::MediaEmbed(spec) => {
                let widget = self.ensure_media_widget(
                    block_range.start,
                    0,
                    block_idx,
                    &spec,
                    read_only,
                    window,
                    cx,
                );
                let bounds_map = self.rendered_block_bounds.clone();
                let wrapped = div()
                    .on_children_prepainted(move |children_bounds, _, _| {
                        if let Some(b) = children_bounds.first() {
                            bounds_map.borrow_mut().insert(block_idx, *b);
                        }
                    })
                    .w_full()
                    .when(is_doc_selected, |d| {
                        d.rounded_md()
                            .border_2()
                            .border_color(doc_sel_border)
                            .bg(doc_sel_bg)
                    })
                    .child(widget)
                    .into_any_element();
                wrap_item(wrapped, top_margin, is_first)
            }
            MarkdownBlockKind::ListItem { indent_spaces } => {
                let raw_slice = self.source[block_range.clone()].to_string();
                let render_slice = dedent_list_item_for_render(&raw_slice, indent_spaces);
                let processed = self.cached_preprocessed_markdown(&render_slice);
                let hooks = self.make_text_view_hooks(block_range.start, read_only, cx);
                let tv = build_markdown_text_view_cached(
                    (id_prefix, block_idx + self.render_version as usize * 10_000),
                    &raw_slice,
                    processed,
                    hooks,
                );
                let indent_px = ((indent_spaces / 2).min(6) as f32) * 20.0;
                let item_el = if is_write_mode {
                    let bounds_map = self.rendered_block_bounds.clone();
                    div()
                        .on_children_prepainted(move |children_bounds, _, _| {
                            if let Some(b) = children_bounds.first() {
                                bounds_map.borrow_mut().insert(block_idx, *b);
                            }
                        })
                        .id(("live-block-rendered", block_idx))
                        .w_full()
                        .pl(px(indent_px))
                        .when(is_outline_highlighted, |d| {
                            d.rounded(px(4.0))
                                .px(px(6.0))
                                .mx(px(-6.0))
                                .bg(outline_highlight_bg)
                        })
                        .when(!is_outline_highlighted && show_block_sel_bg, |d| {
                            d.rounded(px(4.0)).px(px(4.0)).mx(px(-4.0)).bg(doc_sel_bg)
                        })
                        .cursor_text()
                        .child(tv)
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            if is_drag_click(event) || TextSelection::has_selection(window, cx) {
                                return;
                            }
                            let caret = this.resolve_click_offset_in_block(
                                block_idx,
                                event.position(),
                                window,
                                cx,
                            );
                            this.activate_block(block_idx, caret, window, cx);
                        }))
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .pl(px(indent_px))
                        .when(is_outline_highlighted, |d| {
                            d.rounded(px(4.0))
                                .px(px(6.0))
                                .mx(px(-6.0))
                                .bg(outline_highlight_bg)
                        })
                        .child(tv)
                        .into_any_element()
                };
                wrap_item(item_el, top_margin, is_first)
            }
            _ => {
                let raw_slice = self.source[block_range.clone()].to_string();
                let inline_embeds = extract_inline_media_embeds(&raw_slice);
                let processed = self.cached_preprocessed_markdown(&raw_slice);
                let hooks = self.make_text_view_hooks(block_range.start, read_only, cx);
                let tv = build_markdown_text_view_cached(
                    (id_prefix, block_idx + self.render_version as usize * 10_000),
                    &raw_slice,
                    processed,
                    hooks,
                );
                let embed_widgets: Vec<Entity<InlineMediaEmbedView>> = inline_embeds
                    .iter()
                    .enumerate()
                    .map(|(sub_idx, spec)| {
                        self.ensure_media_widget(
                            block_range.start,
                            sub_idx + 1,
                            block_idx,
                            spec,
                            read_only,
                            window,
                            cx,
                        )
                    })
                    .collect();
                let base_el = if is_write_mode {
                    // Use `on_click` (not `on_mouse_down`) so interactive children inside `TextView`
                    // (task checkboxes, WikiLinks, external links, code copy buttons) receive clicks
                    // and stop propagation before block activation replaces the view with raw text.
                    let bounds_map = self.rendered_block_bounds.clone();
                    div()
                        .on_children_prepainted(move |children_bounds, _, _| {
                            if let Some(b) = children_bounds.first() {
                                bounds_map.borrow_mut().insert(block_idx, *b);
                            }
                        })
                        .id(("live-block-rendered", block_idx))
                        .w_full()
                        .when(is_outline_highlighted, |d| {
                            d.rounded(px(4.0))
                                .px(px(6.0))
                                .mx(px(-6.0))
                                .bg(outline_highlight_bg)
                        })
                        .when(!is_outline_highlighted && show_block_sel_bg, |d| {
                            d.rounded(px(4.0)).px(px(4.0)).mx(px(-4.0)).bg(doc_sel_bg)
                        })
                        .cursor_text()
                        .child(tv)
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            if is_drag_click(event) || TextSelection::has_selection(window, cx) {
                                return;
                            }
                            let caret = this.resolve_click_offset_in_block(
                                block_idx,
                                event.position(),
                                window,
                                cx,
                            );
                            this.activate_block(block_idx, caret, window, cx);
                        }))
                        .into_any_element()
                } else if is_outline_highlighted {
                    div()
                        .w_full()
                        .rounded(px(4.0))
                        .px(px(6.0))
                        .mx(px(-6.0))
                        .bg(outline_highlight_bg)
                        .child(tv)
                        .into_any_element()
                } else {
                    tv.into_any_element()
                };
                let item_el = if embed_widgets.is_empty() {
                    base_el
                } else {
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(base_el)
                        .children(embed_widgets)
                        .into_any_element()
                };
                wrap_item(item_el, top_margin, is_first)
            }
        }
    }

    fn render_virtualized_markdown_surface(
        &mut self,
        is_write_mode: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let desired_count = self.list_item_count();
        if self.block_list_state.item_count() != desired_count {
            self.sync_block_list_state(false, None);
        }
        let editor_entity = cx.entity().clone();
        let list_id = if is_write_mode {
            "editor-live-scroll"
        } else {
            "editor-read-scroll"
        };
        div()
            .id(list_id)
            .size_full()
            .on_scroll(cx.listener(|this, _, _, _| {
                this.scroll_anim_task = None;
            }))
            .when(is_write_mode && !self.read_only, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                        let any_table_editing =
                            this.table_widgets.values().any(|w| w.read(cx).is_editing());
                        if !any_table_editing {
                            this.set_doc_selection(None, cx);
                            this.drag_selecting = true;
                            this.drag_anchor_pos = Some(event.position);
                            this.drag_head_pos = Some(event.position);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                    if !this.drag_selecting {
                        return;
                    }
                    if event.pressed_button != Some(MouseButton::Left) {
                        this.drag_selecting = false;
                        return;
                    }
                    this.drag_head_pos = Some(event.position);
                    let Some(anchor) = this.drag_anchor_pos else {
                        return;
                    };
                    let dx: f32 = (event.position.x - anchor.x).abs().into();
                    let dy: f32 = (event.position.y - anchor.y).abs().into();
                    if dx <= 5.0 && dy <= 5.0 {
                        return;
                    }
                    let a_hit = this.resolve_screen_point_to_doc_offset(anchor, window, cx);
                    let b_hit = this.resolve_screen_point_to_doc_offset(event.position, window, cx);
                    if let (Some((a_blk, a_off)), Some((b_blk, b_off))) = (a_hit, b_hit) {
                        // If dragging started inside an active block and stays inside it,
                        // let the `Textarea` handle intra-block text selection natively!
                        if let Some(active_idx) = this.active_block_index {
                            if a_blk == active_idx && b_blk == active_idx {
                                return;
                            }
                            // Drag crossed out of active block into another block: promote to
                            // full multi-block document selection!
                            this.commit_and_deactivate_active_block(window, cx);
                        }
                        let lo = a_off.min(b_off);
                        let hi = a_off.max(b_off);
                        let vis = TextSelection::selected_text(window, cx);
                        let resolved = resolve_rendered_selection_range(
                            &this.source,
                            &this.blocks,
                            Some(lo..hi),
                            &vis,
                        );
                        if resolved != this.doc_selection_range {
                            this.set_doc_selection(resolved, cx);
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseUpEvent, window, cx| {
                        let was_dragging = this.drag_selecting;
                        this.drag_selecting = false;
                        let anchor = this.drag_anchor_pos.take();
                        this.drag_head_pos = None;
                        if !was_dragging {
                            return;
                        }

                        let has_native_sel = TextSelection::has_selection(window, cx);
                        let dragged = anchor.is_some_and(|a| {
                            let dx: f32 = (event.position.x - a.x).abs().into();
                            let dy: f32 = (event.position.y - a.y).abs().into();
                            dx > 5.0 || dy > 5.0
                        });
                        if !dragged && !has_native_sel {
                            return;
                        }

                        let drag_span = if let Some(a) = anchor {
                            let a_hit = this.resolve_screen_point_to_doc_offset(a, window, cx);
                            let b_hit =
                                this.resolve_screen_point_to_doc_offset(event.position, window, cx);
                            match (a_hit, b_hit) {
                                (Some((a_blk, a_off)), Some((b_blk, b_off))) => {
                                    if let Some(active_idx) = this.active_block_index
                                        && a_blk == active_idx
                                        && b_blk == active_idx
                                    {
                                        return;
                                    }
                                    Some(a_off.min(b_off)..a_off.max(b_off))
                                }
                                _ => None,
                            }
                        } else {
                            None
                        };

                        let vis = TextSelection::selected_text(window, cx);
                        if let Some(range) = resolve_rendered_selection_range(
                            &this.source,
                            &this.blocks,
                            drag_span,
                            &vis,
                        ) {
                            this.set_doc_selection(Some(range), cx);
                            if this.active_block_index.is_none() {
                                this.focus_handle.focus(window, cx);
                            }
                            cx.notify();
                        }
                    }),
                )
            })
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseUpEvent, window, cx| {
                    let rendered_sel = TextSelection::selected_text(window, cx);
                    if is_write_mode
                        && !this.read_only
                        && this.doc_selection_range.is_none()
                        && !rendered_sel.is_empty()
                    {
                        let resolved = resolve_rendered_selection_range(
                            &this.source,
                            &this.blocks,
                            None,
                            &rendered_sel,
                        );
                        this.set_doc_selection(resolved, cx);
                    }
                    let has_sel = !rendered_sel.is_empty() || this.doc_selection_range.is_some();
                    this.last_rendered_selection =
                        (!rendered_sel.is_empty()).then_some(rendered_sel);
                    // Focus EditorView so dispatched menu actions (`ContentSearch`, `InputCopy`, `InputCut`)
                    // reach EditorView's action handlers without clearing `TextSelection`.
                    this.focus_handle.focus(window, cx);
                    let editable = is_write_mode && !this.read_only;
                    let menu = this.build_context_menu_with_state(has_sel, editable, editable);
                    menu.show(event.position, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                list(self.block_list_state.clone(), move |ix, window, cx| {
                    editor_entity.update(cx, |this, cx| {
                        this.render_markdown_block_item(ix, is_write_mode, window, cx)
                    })
                })
                .size_full(),
            )
            .into_any_element()
    }

    fn render_write_live_surface(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.render_virtualized_markdown_surface(true, cx)
    }

    fn render_read_markdown_surface(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.render_virtualized_markdown_surface(false, cx)
    }

    fn render_source_surface(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let read_only = self.read_only || self.mode == EditorMode::View;
        let is_markdown = self.file_kind == DocumentFileKind::Markdown;
        let weak_paste = cx.entity().downgrade();
        let weak_menu = cx.entity().downgrade();
        let editor_bg = cx.theme().background;
        let note_width_px = self.theme_tokens.note_width.max(480.0);
        let centered_max_width = if self.theme_tokens.note_layout_wide {
            None
        } else {
            Some(px(note_width_px))
        };

        let editor_el = Editor::new(&self.source_editor)
            .size_full()
            .bg(editor_bg)
            .appearance(false)
            .bordered(false)
            .readonly(read_only)
            .context_menu(move |_menu, _window, cx| {
                weak_menu
                    .read_with(cx, |this, cx| this.build_context_menu(cx))
                    .unwrap_or_default()
            })
            .on_paste(move |item, window, cx| {
                let handled_media = weak_paste
                    .update(cx, |this, cx| this.try_paste_media(Some(item), window, cx))
                    .unwrap_or(false);
                if handled_media {
                    return true;
                }
                let Some(clip_text) = item.text() else {
                    return false;
                };
                weak_paste
                    .update(cx, |this, cx| {
                        let sel = this.current_selection(cx);
                        if let Some(res) = smart_url_paste(
                            &this.source,
                            sel,
                            &clip_text,
                            is_markdown,
                            this.read_only,
                        ) {
                            this.push_undo_snapshot();
                            this.replace_document(res.new_text, res.new_selection, window, cx);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false)
            });

        if let Some(max_w) = centered_max_width {
            div()
                .size_full()
                .bg(editor_bg)
                .px(px(40.0))
                .flex()
                .justify_center()
                .child(div().w_full().max_w(max_w).h_full().child(editor_el))
                .into_any_element()
        } else {
            div()
                .size_full()
                .bg(editor_bg)
                .child(editor_el)
                .into_any_element()
        }
    }

    fn render_mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let modes = available_modes_for(self.file_kind, self.file_path.as_deref(), self.read_only);
        let is_non_html_code = self.file_kind == DocumentFileKind::TextSource
            && !is_html_file_path(self.file_path.as_deref());

        h_flex()
            .id("editor-mode-switcher")
            .absolute()
            .right(px(16.0))
            .bottom(px(16.0))
            .gap_1()
            .p(px(5.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(modes.into_iter().enumerate().map(|(idx, spec)| {
                let active = is_non_html_code || self.mode == spec.mode;
                let target_mode = spec.mode;
                let icon_path = match spec.mode {
                    EditorMode::View => UiIcon::Eye.asset_path(),
                    EditorMode::EditRender => UiIcon::PenLine.asset_path(),
                    EditorMode::EditSource => UiIcon::CodeXml.asset_path(),
                };
                let mut btn = Button::new(("editor-mode", idx))
                    .small()
                    .icon(Icon::default().path(icon_path))
                    .tooltip(spec.label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.set_mode(target_mode, window, cx);
                    }));
                if active {
                    btn = btn.primary();
                } else {
                    btn = btn.ghost();
                }
                btn
            }))
    }

    fn render_slash_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.slash_items.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let selected = self.slash_selected_index;
        Some(
            v_flex()
                .id("slash-menu-popover")
                .absolute()
                .left(px(48.0))
                .bottom(px(72.0))
                .w(px(340.0))
                .max_h(px(280.0))
                .overflow_y_scroll()
                .p(px(5.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(self.slash_items.iter().enumerate().map(|(idx, item)| {
                    let is_sel = idx == selected;
                    let mut row = v_flex()
                        .id(("slash-item", idx))
                        .w_full()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(item.display_label.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(item.detail.clone()),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.accept_slash_item(idx, window, cx);
                            }),
                        );
                    if is_sel {
                        row = row.bg(theme.accent.opacity(0.18));
                    }
                    row
                }))
                .into_any_element(),
        )
    }

    fn render_wikilink_preview_popover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preview = self.wikilink_preview.as_ref()?;
        let theme = cx.theme();
        let title = preview
            .display_name
            .clone()
            .unwrap_or_else(|| preview.note_name.clone());

        Some(
            v_flex()
                .id("wikilink-preview-popover")
                .absolute()
                .left(px(48.0))
                .top(px(48.0))
                .w(px(320.0))
                .max_h(px(240.0))
                .p_2p5()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_lg()
                .gap_1p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground)
                                .child(title),
                        )
                        .child(
                            Button::new("close-wikilink-preview")
                                .xsmall()
                                .ghost()
                                .label("×")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.wikilink_preview = None;
                                    cx.notify();
                                })),
                        ),
                )
                .children(preview.path.as_ref().map(|p| {
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(p.clone())
                }))
                .children(preview.missing.then(|| {
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("This note is missing from the active collection.")
                }))
                .children((!preview.ambiguous_candidates.is_empty()).then(|| {
                    v_flex()
                        .gap_1()
                        .children(preview.ambiguous_candidates.iter().take(5).map(|cand| {
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(format!("{} — {}", cand.display_name, cand.path))
                        }))
                }))
                .children(preview.error.as_ref().map(|err| {
                    div()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(format!("Preview unavailable: {err}"))
                }))
                .children(preview.preview.as_ref().map(|snippet| {
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(snippet.clone())
                }))
                .into_any_element(),
        )
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Slash menu keyboard navigation
        if !self.slash_items.is_empty() {
            match event.keystroke.key.as_str() {
                "down" => {
                    self.slash_selected_index =
                        (self.slash_selected_index + 1) % self.slash_items.len();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "up" => {
                    self.slash_selected_index = self
                        .slash_selected_index
                        .checked_sub(1)
                        .unwrap_or(self.slash_items.len() - 1);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "enter" | "tab" => {
                    let idx = self.slash_selected_index;
                    self.accept_slash_item(idx, window, cx);
                    cx.stop_propagation();
                    return;
                }
                "escape" => {
                    self.slash_query = None;
                    self.slash_items.clear();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        if event.keystroke.key == "escape" && self.wikilink_preview.is_some() {
            self.wikilink_preview = None;
            cx.notify();
            return;
        }

        // Interactive HTML Read preview selection shortcuts (`Ctrl+C`, `Ctrl+A`, `Escape`)
        if is_html_preview_mode(Some(self.file_kind), self.file_path.as_deref(), self.mode) {
            let key = event.keystroke.key.as_str();
            let mods = &event.keystroke.modifiers;
            let primary = mods.control || mods.platform;
            if primary && !mods.alt {
                if key == "c" {
                    let selected = self.html_selection.selected_text();
                    if !selected.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(selected));
                        cx.stop_propagation();
                    }
                    return;
                }
                if key == "a" {
                    self.html_selection.select_all();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
            }
            if key == "escape" && self.html_selection.has_selection() {
                self.html_selection.clear_selection();
                cx.notify();
                cx.stop_propagation();
                return;
            }
        }

        if self.read_only || self.mode == EditorMode::View {
            return;
        }

        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let primary = mods.control || mods.platform;
        let is_md = self.file_kind == DocumentFileKind::Markdown;

        // Write-mode rendered/multi-block/table selection keyboard handling (`Issue 3` & `Issue 4`):
        // Supports Backspace/Delete, Ctrl+X (Cut), Ctrl+C (Copy), Ctrl+A (Select All), Escape,
        // and typing directly to replace selected rendered blocks or tables.
        if is_md && self.mode == EditorMode::EditRender && self.active_block_index.is_none() {
            if key == "escape"
                && (self.doc_selection_range.is_some() || TextSelection::has_selection(window, cx))
            {
                self.clear_doc_selection(window, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if primary && !mods.alt && !mods.shift && key == "a" && !self.source.is_empty() {
                self.set_doc_selection(Some(0..self.source.len()), cx);
                self.focus_handle.focus(window, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if primary
                && !mods.alt
                && !mods.shift
                && key == "x"
                && let Some(text) = self.selected_text_for_action(window, cx)
                && !text.is_empty()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                if self.delete_active_doc_selection(None, window, cx) {
                    cx.stop_propagation();
                    return;
                }
            }
            if primary
                && !mods.alt
                && !mods.shift
                && key == "c"
                && let Some(text) = self.selected_text_for_action(window, cx)
                && !text.is_empty()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                cx.stop_propagation();
                return;
            }
            if (key == "backspace" || key == "delete")
                && !primary
                && !mods.alt
                && self.delete_active_doc_selection(None, window, cx)
            {
                cx.stop_propagation();
                return;
            }
            if !primary
                && !mods.alt
                && let Some(ch_str) = event.keystroke.key_char.as_deref()
                && !ch_str.is_empty()
                && (self.doc_selection_range.is_some() || TextSelection::has_selection(window, cx))
                && self.delete_active_doc_selection(Some(ch_str), window, cx)
            {
                cx.stop_propagation();
                return;
            }
        }

        // Ctrl+V when Write mode has no active block: paste clipboard image/media directly into note
        if primary
            && !mods.alt
            && !mods.shift
            && key == "v"
            && is_md
            && self.mode == EditorMode::EditRender
            && self.active_block_index.is_none()
        {
            let clip = cx.read_from_clipboard();
            if self.try_paste_media(clip.as_ref(), window, cx) {
                cx.stop_propagation();
                return;
            }
        }

        // Undo / Redo (full-document history)
        if primary && !mods.alt {
            if key == "z" && !mods.shift {
                if !self.undo_stack.is_empty() {
                    self.undo(window, cx);
                    cx.stop_propagation();
                    return;
                }
            } else if ((key == "y" && !mods.shift) || (key == "z" && mods.shift))
                && !self.redo_stack.is_empty()
            {
                self.redo(window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Ctrl+Enter: Toggle task list (single & multi-line)
        if key == "enter" && primary && !mods.alt && !mods.shift && is_md {
            self.apply_markdown_formatting(toggle_task_list, window, cx);
            cx.stop_propagation();
            return;
        }

        // Shift+Enter: Soft aligned continuation in Markdown lists & blockquotes
        if key == "enter" && mods.shift && !primary && !mods.alt && is_md {
            let sel = self.current_selection(cx);
            if let Some(res) = insert_soft_continuation_newline(&self.source, sel) {
                self.push_undo_snapshot();
                self.replace_document(res.new_text, res.new_selection, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Plain Enter: Smart Enter in Markdown (auto-close fence, draft commit, list continuation)
        if key == "enter" && !primary && !mods.alt && !mods.shift && is_md {
            let sel = self.current_selection(cx);
            if let Some(res) = handle_smart_enter(
                &self.source,
                sel,
                self.mode == EditorMode::EditRender,
                self.read_only,
            ) {
                self.push_undo_snapshot();
                self.replace_document(res.new_text, res.new_selection, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Tab / Shift+Tab: 2-space indent/outdent in code files, fenced code blocks, and Markdown lists
        if key == "tab" && !primary && !mods.alt {
            let sel = self.current_selection(cx);
            let delta: i8 = if mods.shift { -1 } else { 1 };
            let in_code_ctx = !is_md || in_fenced_code_body(&self.source, &sel);
            let edit = if in_code_ctx {
                indent_code_selection(&self.source, sel, delta)
            } else {
                indent_list_item(&self.source, sel, delta)
            };
            if let Some(res) = edit {
                self.push_undo_snapshot();
                self.replace_document(res.new_text, res.new_selection, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Alt+Up/Down (Move lines) and Shift+Alt+Up/Down (Duplicate lines)
        if mods.alt && !primary && (key == "up" || key == "down") {
            let sel = self.current_selection(cx);
            let up = key == "up";
            let edit = if mods.shift {
                duplicate_lines(&self.source, sel, up)
            } else {
                move_lines(&self.source, sel, up)
            };
            if let Some(res) = edit {
                self.push_undo_snapshot();
                self.replace_document(res.new_text, res.new_selection, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Backspace / Delete empty delimiter or bracket pair removal
        if (key == "backspace" || key == "delete") && !primary && !mods.alt && !mods.shift {
            let sel = self.current_selection(cx);
            let in_code_ctx = !is_md || in_fenced_code_body(&self.source, &sel);
            let edit = if in_code_ctx {
                if key == "backspace" {
                    code_symmetric_backspace(&self.source, sel)
                } else {
                    None
                }
            } else if key == "backspace" {
                markdown_asymmetric_backspace(&self.source, sel)
            } else {
                markdown_asymmetric_delete(&self.source, sel)
            };
            if let Some(res) = edit {
                self.push_undo_snapshot();
                self.replace_document(res.new_text, res.new_selection, window, cx);
                cx.stop_propagation();
                return;
            }
        }

        // Delimiter & bracket pairing / wrapping / overtype (`delimiter-pairs.ts`)
        if !primary
            && !mods.alt
            && let Some(ch_str) = event.keystroke.key_char.as_deref()
        {
            let mut chars = ch_str.chars();
            if let (Some(ch), None) = (chars.next(), chars.next())
                && matches!(
                    ch,
                    '*' | '_' | '~' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\''
                )
            {
                let sel = self.current_selection(cx);
                let in_code_ctx = !is_md || in_fenced_code_body(&self.source, &sel);
                if in_code_ctx {
                    if let Some(res) = code_bracket_edit(&self.source, sel, ch) {
                        self.push_undo_snapshot();
                        self.replace_document(res.new_text, res.new_selection, window, cx);
                        cx.stop_propagation();
                    }
                } else if let Some(ed) =
                    markdown_delimiter_edit(&self.source, sel.start, sel.end, ch)
                {
                    self.push_undo_snapshot();
                    let mut next = String::with_capacity(self.source.len() + ed.insert.len());
                    next.push_str(&self.source[..ed.from]);
                    next.push_str(&ed.insert);
                    next.push_str(&self.source[ed.to..]);
                    self.replace_document(next, ed.cursor..ed.cursor, window, cx);
                    cx.stop_propagation();
                }
            }
        }

        // Refresh `DEC-001` active syntax delimiter highlights after arrow/home/end cursor movement
        if self.mode == EditorMode::EditRender
            && self.active_block_index.is_some()
            && matches!(key, "left" | "right" | "up" | "down" | "home" | "end")
        {
            self.update_active_block_decorations(cx);
        }
    }
    #[inline(never)]
    fn attach_formatting_actions(el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        el.on_action(cx.listener(|this, _: &ToggleBold, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_wrap(text, sel, "**", "**", false),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleItalic, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_wrap(text, sel, "*", "*", true),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleInlineCode, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_wrap(text, sel, "`", "`", true),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleStrikethrough, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_wrap(text, sel, "~~", "~~", false),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &InsertLink, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| Some(insert_markdown_link(text, sel)),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading0, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 0),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading1, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 1),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading2, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 2),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading3, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 3),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading4, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 4),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading5, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 5),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &SetHeading6, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_heading_level(text, sel, 6),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleBulletList, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_line_prefix(text, sel, LinePrefixKind::Unordered),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleOrderedList, window, cx| {
            this.apply_markdown_formatting(
                |text, sel| toggle_line_prefix(text, sel, LinePrefixKind::Ordered),
                window,
                cx,
            );
        }))
        .on_action(cx.listener(|this, _: &ToggleTaskList, window, cx| {
            this.apply_markdown_formatting(toggle_task_list, window, cx);
        }))
    }

    #[inline(never)]
    fn attach_command_actions(el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        el.on_action(cx.listener(|this, _: &InsertCodeBlock, window, cx| {
            this.apply_text_transform(|text, sel| Some(toggle_code_block(text, sel)), window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertTable, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::Table, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChart, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartBar, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartBar, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartBar, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartLine, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartLine, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartArea, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartArea, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartPie, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartPie, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertChartDoughnut, window, cx| {
            this.insert_builtin_template(BuiltinSlashCommand::ChartDoughnut, window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &SaveSelectionAsTemplate, _window, cx| {
                let sel = this.current_selection(cx);
                if !this.read_only && sel.start < sel.end && sel.end <= this.source.len() {
                    cx.emit(EditorViewEvent::SaveSelectionAsTemplateRequested {
                        content: this.source[sel].to_string(),
                    });
                }
            }),
        )
        .on_action(cx.listener(|this, _: &InputCut, window, cx| {
            if this.read_only || this.mode == EditorMode::View {
                return;
            }
            if this.mode == EditorMode::EditRender
                && this.active_block_index.is_none()
                && let Some(text) = this.selected_text_for_action(window, cx)
                && !text.is_empty()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                this.delete_active_doc_selection(None, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &InputPaste, window, cx| {
            if this.read_only || this.mode == EditorMode::View {
                return;
            }
            if this.mode == EditorMode::EditRender && this.active_block_index.is_none() {
                let clip = cx.read_from_clipboard();
                if this.try_paste_media(clip.as_ref(), window, cx) {
                    return;
                }
                if let Some(text) = clip.as_ref().and_then(ClipboardItem::text)
                    && !text.is_empty()
                {
                    let _ = this.delete_active_doc_selection(Some(&text), window, cx);
                }
            }
        }))
        .on_action(cx.listener(|this, _: &InputSelectAll, window, cx| {
            if this.file_kind == DocumentFileKind::Markdown
                && this.mode == EditorMode::EditRender
                && !this.source.is_empty()
            {
                this.commit_and_deactivate_active_block(window, cx);
                this.set_doc_selection(Some(0..this.source.len()), cx);
                this.focus_handle.focus(window, cx);
                cx.notify();
            }
        }))
        .on_action(cx.listener(|this, _: &InputCopy, window, cx| {
            let text =
                if is_html_preview_mode(Some(this.file_kind), this.file_path.as_deref(), this.mode)
                    && this.html_selection.has_selection()
                {
                    Some(this.html_selection.selected_text())
                } else {
                    this.selected_text_for_action(window, cx)
                };
            if let Some(text) = text
                && !text.is_empty()
            {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        }))
        .on_action(cx.listener(|this, _: &ContentSearch, window, cx| {
            let query =
                if is_html_preview_mode(Some(this.file_kind), this.file_path.as_deref(), this.mode)
                    && this.html_selection.has_selection()
                {
                    this.html_selection
                        .selected_text()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    this.selected_text_for_action(window, cx)
                        .map(|raw| raw.split_whitespace().collect::<Vec<_>>().join(" "))
                        .unwrap_or_default()
                };
            cx.emit(EditorViewEvent::SearchInNotesRequested { query });
        }))
        .on_action(cx.listener(|_this, _: &SaveDocument, _window, cx| {
            cx.emit(EditorViewEvent::SaveRequested);
        }))
        .on_action(cx.listener(|this, _: &RefreshRender, _window, cx| {
            this.refresh_render(cx);
            cx.propagate();
        }))
        .on_action(cx.listener(|this, _: &FormatDocument, window, cx| {
            if let Err(err) = this.format_document(window, cx) {
                cx.emit(EditorViewEvent::Notice { message: err });
            }
        }))
        .on_action(cx.listener(|this, _: &CycleEditorMode, window, cx| {
            let modes =
                available_modes_for(this.file_kind, this.file_path.as_deref(), this.read_only);
            if let Some(pos) = modes.iter().position(|m| m.mode == this.mode) {
                let next = modes[(pos + 1) % modes.len()].mode;
                this.set_mode(next, window, cx);
            }
        }))
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.file_kind.is_media() {
            return div()
                .id("collectives-editor-root")
                .key_context("Editor")
                .track_focus(&self.focus_handle)
                .relative()
                .size_full()
                .bg(cx.theme().background)
                .child(self.media_viewer.clone())
                .into_any_element();
        }

        let is_pdf = self.file_kind == DocumentFileKind::Pdf;
        let is_html_preview =
            is_html_preview_mode(Some(self.file_kind), self.file_path.as_deref(), self.mode);

        let main_surface: AnyElement = if is_pdf {
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(self.pdf_view.clone())
                .into_any_element()
        } else if is_html_preview {
            let source_hash = {
                use std::hash::{Hash as _, Hasher as _};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                self.source.hash(&mut h);
                h.finish()
            };
            let needs_parse = match &self.html_preview_cache {
                Some((ver, h, _)) => *ver != self.render_version || *h != source_hash,
                None => true,
            };
            if needs_parse {
                let parsed = HtmlPreviewDocument::parse(&self.source);
                self.html_preview_cache = Some((self.render_version, source_hash, parsed));
                self.html_selection.clear_selection();
            }
            let vp_w: f32 = window.viewport_size().width.into();
            let weak_self = cx.entity().downgrade();
            let on_toggle_details: std::rc::Rc<dyn Fn(usize, &mut Window, &mut App)> =
                std::rc::Rc::new(move |details_idx, _win, cx| {
                    let _ = weak_self.update(cx, |this, cx| {
                        let default_open = this
                            .html_preview_cache
                            .as_ref()
                            .and_then(|(_, _, doc)| {
                                doc.details_defaults().get(details_idx).copied()
                            })
                            .unwrap_or(false);
                        let current = this
                            .html_details_open
                            .get(&details_idx)
                            .copied()
                            .unwrap_or(default_open);
                        this.html_details_open.insert(details_idx, !current);
                        this.html_selection.clear_selection();
                        cx.notify();
                    });
                });
            let selection_color = cx.theme().selection;
            let (_, _, doc) = self.html_preview_cache.as_ref().unwrap();
            let preview_el = doc.render_to_gpui_with_selection(
                self.render_version,
                vp_w.max(360.0),
                &self.html_details_open,
                Some(on_toggle_details),
                Some(&self.html_scroll_handle),
                Some(&mut self.html_selection),
                selection_color,
            );
            let weak_menu = cx.entity().downgrade();
            div()
                .id(("html-preview-interaction", self.render_version as usize))
                .size_full()
                .min_h_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.html_selection.begin_drag(ev.position, ev.click_count);
                        cx.notify();
                    }),
                )
                .on_mouse_move(
                    cx.listener(|this, ev: &gpui_kit::MouseMoveEvent, _window, cx| {
                        if !this.html_selection.is_dragging {
                            return;
                        }
                        if ev.pressed_button != Some(MouseButton::Left) {
                            this.html_selection.end_drag();
                            return;
                        }
                        if this.html_selection.update_drag(ev.position) {
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _ev: &gpui_kit::MouseUpEvent, _window, _cx| {
                        this.html_selection.end_drag();
                    }),
                )
                .child(preview_el)
                .context_menu(move |menu, _win, cx| {
                    let (has_sel, selected_text) = weak_menu
                        .read_with(cx, |this, _| {
                            (
                                this.html_selection.has_selection(),
                                this.html_selection.selected_text(),
                            )
                        })
                        .unwrap_or((false, String::new()));

                    let weak_copy = weak_menu.clone();
                    let weak_search = weak_menu.clone();
                    let weak_all = weak_menu.clone();
                    let query = selected_text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");

                    menu.item(PopupMenuItem::new("Copy").disabled(!has_sel).on_click(
                        move |_ev, _win, cx| {
                            let _ = weak_copy.update(cx, |this, cx| {
                                let text = this.html_selection.selected_text();
                                if !text.is_empty() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                }
                            });
                        },
                    ))
                    .item(
                        PopupMenuItem::new("Search")
                            .disabled(query.is_empty())
                            .on_click(move |_ev, win, cx| {
                                let q = query.clone();
                                let weak = weak_search.clone();
                                win.defer(cx, move |_win, cx| {
                                    let _ = weak.update(cx, |_this, cx| {
                                        cx.emit(EditorViewEvent::SearchInNotesRequested {
                                            query: q,
                                        });
                                    });
                                });
                            }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new("Select All").on_click(move |_ev, _win, cx| {
                            let _ = weak_all.update(cx, |this, cx| {
                                this.html_selection.select_all();
                                cx.notify();
                            });
                        }),
                    )
                })
                .into_any_element()
        } else if self.file_kind == DocumentFileKind::Markdown {
            match self.mode {
                EditorMode::EditRender => self.render_write_live_surface(cx),
                EditorMode::View => self.render_read_markdown_surface(cx),
                EditorMode::EditSource => self.render_source_surface(cx),
            }
        } else {
            self.render_source_surface(cx)
        };

        let scrollbar_el: Option<AnyElement> = if is_pdf {
            None
        } else if is_html_preview {
            Some(
                div()
                    .absolute()
                    .top(px(24.0))
                    .bottom(px(24.0))
                    .right(px(4.0))
                    .w(px(12.0))
                    .child(Scrollbar::vertical(&self.html_scroll_handle))
                    .into_any_element(),
            )
        } else if self.file_kind == DocumentFileKind::Markdown
            && self.mode != EditorMode::EditSource
        {
            Some(
                div()
                    .absolute()
                    .top(px(24.0))
                    .bottom(px(24.0))
                    .right(px(4.0))
                    .w(px(12.0))
                    .child(Scrollbar::vertical(&self.block_list_state))
                    .into_any_element(),
            )
        } else {
            None
        };

        let root = div()
            .id("collectives-editor-root")
            .key_context("Editor")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .on_key_down(cx.listener(Self::handle_key_down));
        let root = Self::attach_formatting_actions(root, cx);
        let root = Self::attach_command_actions(root, cx);

        root.child(main_surface)
            .children(scrollbar_el)
            .when(!is_pdf, |el| el.child(self.render_mode_switcher(cx)))
            .children(self.render_slash_popup(cx))
            .children(self.render_wikilink_preview_popover(cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_mode_matrix_for_markdown_html_and_code() {
        let md_modes = available_modes_for(DocumentFileKind::Markdown, Some("note.md"), false);
        assert_eq!(
            md_modes.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Read", "Write", "Source"]
        );

        let html_modes =
            available_modes_for(DocumentFileKind::TextSource, Some("demo.html"), false);
        assert_eq!(
            html_modes.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Read", "Source"]
        );
        assert_eq!(
            initial_mode_for_document(
                DocumentFileKind::TextSource,
                Some("demo.html"),
                false,
                EditorMode::EditRender
            ),
            EditorMode::View
        );

        let ts_modes = available_modes_for(DocumentFileKind::TextSource, Some("app.ts"), false);
        assert_eq!(
            ts_modes.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Source"]
        );

        let ro_html = available_modes_for(DocumentFileKind::TextSource, Some("ro.htm"), true);
        assert_eq!(
            ro_html.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Read"]
        );

        let pdf_modes = available_modes_for(DocumentFileKind::Pdf, Some("spec.pdf"), false);
        assert_eq!(
            pdf_modes.iter().map(|m| m.label).collect::<Vec<_>>(),
            vec!["Read"]
        );
        assert_eq!(
            initial_mode_for_document(
                DocumentFileKind::Pdf,
                Some("spec.pdf"),
                false,
                EditorMode::EditRender
            ),
            EditorMode::View
        );
    }

    #[test]
    fn render_refresh_visibility_matches_spec() {
        assert!(is_render_refresh_visible(
            Some(DocumentFileKind::Markdown),
            Some("note.md"),
            EditorMode::EditRender
        ));
        assert!(is_render_refresh_visible(
            Some(DocumentFileKind::Markdown),
            Some("note.md"),
            EditorMode::View
        ));
        assert!(!is_render_refresh_visible(
            Some(DocumentFileKind::Markdown),
            Some("note.md"),
            EditorMode::EditSource
        ));
        assert!(is_render_refresh_visible(
            Some(DocumentFileKind::TextSource),
            Some("index.html"),
            EditorMode::View
        ));
        assert!(!is_render_refresh_visible(
            Some(DocumentFileKind::TextSource),
            Some("index.html"),
            EditorMode::EditSource
        ));
        assert!(!is_render_refresh_visible(
            Some(DocumentFileKind::TextSource),
            Some("main.rs"),
            EditorMode::EditSource
        ));
        assert!(is_render_refresh_visible(
            Some(DocumentFileKind::Pdf),
            Some("manual.pdf"),
            EditorMode::View
        ));
    }

    #[test]
    fn segments_orbital_mission_showcase_with_code_blocks_table_and_five_charts() {
        let showcase_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/samples/orbital-mission-showcase.md");
        let source = std::fs::read_to_string(&showcase_path)
            .expect("orbital-mission-showcase.md sample must exist");
        let blocks = parse_markdown_blocks(&source);
        let tables = blocks
            .iter()
            .filter(|b| matches!(b.kind, MarkdownBlockKind::Table(_)))
            .count();
        let charts = blocks
            .iter()
            .filter(|b| matches!(b.kind, MarkdownBlockKind::Chart { .. }))
            .count();
        let code_blocks = blocks
            .iter()
            .filter(|b| matches!(b.kind, MarkdownBlockKind::FencedCode { .. }))
            .count();
        assert_eq!(tables, 1);
        assert_eq!(charts, 5);
        assert_eq!(code_blocks, 6);
        assert!(extract_outline_headings(&source).len() >= 10);
    }

    #[test]
    fn smooth_scroll_interpolates_monotonically_and_lands_exactly_on_target() {
        let (start_ix, _) = interpolate_list_scroll(2, 0.0, 42, 0.0, 44.0);
        assert_eq!(start_ix, 2);

        let (mid_ix, _) = interpolate_list_scroll(2, 0.0, 42, 0.5, 44.0);
        // Cubic ease-out at t=0.5 is 0.875, so 2 + 40 * 0.875 = 37
        assert_eq!(mid_ix, 37);

        let (end_ix, end_off) = interpolate_list_scroll(2, 0.0, 42, 1.0, 44.0);
        assert_eq!(end_ix, 42);
        assert_eq!(end_off, 0.0);

        // Reverse scrolling back toward top
        let (rev_mid, _) = interpolate_list_scroll(40, 0.0, 0, 0.5, 44.0);
        assert_eq!(rev_mid, 5);
        let (rev_end, rev_off) = interpolate_list_scroll(40, 0.0, 0, 1.0, 44.0);
        assert_eq!(rev_end, 0);
        assert_eq!(rev_off, 0.0);
    }

    #[test]
    fn clamp_preserved_list_offset_keeps_exact_scroll_and_clamps_bounds() {
        let exact = clamp_preserved_list_offset(
            ListOffset {
                item_ix: 18,
                offset_in_item: px(24.5),
            },
            30,
        );
        assert_eq!(exact.item_ix, 18);
        assert_eq!(exact.offset_in_item, px(24.5));

        let clamped = clamp_preserved_list_offset(
            ListOffset {
                item_ix: 42,
                offset_in_item: px(16.0),
            },
            10,
        );
        assert_eq!(clamped.item_ix, 9);
        assert_eq!(clamped.offset_in_item, px(0.0));

        let empty = clamp_preserved_list_offset(
            ListOffset {
                item_ix: 5,
                offset_in_item: px(12.0),
            },
            0,
        );
        assert_eq!(empty.item_ix, 0);
        assert_eq!(empty.offset_in_item, px(0.0));
    }

    #[test]
    fn estimate_average_block_height_reflects_headings_charts_and_tables() {
        assert_eq!(estimate_average_block_height(&[]), 44.0);

        let md = "# Title\n\nParagraph text.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n```chart\ntype: bar\ndata:\n  labels: [A]\n  datasets:\n    - label: S\n      data: [1]\n```";
        let blocks = parse_markdown_blocks(md);
        let avg = estimate_average_block_height(&blocks);
        assert!(avg > 80.0 && avg < 240.0, "unexpected avg height: {avg}");
        assert!(blocks.len() < MEASURE_ALL_BLOCK_LIMIT);
    }

    #[test]
    fn visual_markdown_map_maps_paragraphs_headings_lists_and_inline_formatting_to_exact_source_bytes()
     {
        // Heading: `# Mission Overview` -> visible "Mission Overview", offset 0 maps to byte 2 ('M')
        let h_raw = "## Mission **Overview**";
        let h_map = build_visual_markdown_map(
            h_raw,
            &MarkdownBlockKind::Heading {
                level: 2,
                text: "Mission **Overview**".into(),
            },
        );
        assert_eq!(h_map.visible_text, "Mission Overview");
        assert_eq!(h_map.raw_offset_for_visible(0), 3); // 'M' after "## "
        assert_eq!(h_map.raw_offset_for_visible(8), 13); // 'O' inside "**Overview**"
        assert_eq!(
            h_map.raw_offset_for_visible(h_map.visible_text.len()),
            h_raw.len()
        );

        // List item & task item with inline link and code
        let list_raw = "  - [ ] Read `spec.md` and [docs](https://example.com)";
        let list_map =
            build_visual_markdown_map(list_raw, &MarkdownBlockKind::ListItem { indent_spaces: 2 });
        assert_eq!(list_map.visible_text, "Read spec.md and docs");
        assert_eq!(
            &list_raw[list_map.raw_offset_for_visible(0)..list_map.raw_offset_for_visible(0) + 4],
            "Read"
        );
        assert_eq!(
            &list_raw[list_map.raw_offset_for_visible(5)..list_map.raw_offset_for_visible(5) + 7],
            "spec.md"
        );
        let docs_vis = list_map.visible_text.find("docs").unwrap();
        let docs_raw = list_map.raw_offset_for_visible(docs_vis);
        assert_eq!(&list_raw[docs_raw..docs_raw + 4], "docs");

        // Blockquote with WikiLink alias and multi-byte Vietnamese UTF-8
        let bq_raw = "> Khi ấn vào [[Note|đoạn này]] thì *vào* đúng chỗ";
        let bq_map = build_visual_markdown_map(bq_raw, &MarkdownBlockKind::Blockquote { depth: 1 });
        assert_eq!(bq_map.visible_text, "Khi ấn vào đoạn này thì vào đúng chỗ");
        let alias_vis = bq_map.visible_text.find("đoạn này").unwrap();
        let alias_raw = bq_map.raw_offset_for_visible(alias_vis);
        assert!(bq_raw.is_char_boundary(alias_raw));
        assert!(bq_raw[alias_raw..].starts_with("đoạn này"));
        let italic_vis = bq_map.visible_text.find("vào đúng").unwrap();
        let italic_raw = bq_map.raw_offset_for_visible(italic_vis);
        assert!(bq_raw[italic_raw..].starts_with("vào"));

        // Plain paragraph with snake_case_ident (underscores inside identifiers are preserved!)
        let para_raw = "Use snake_case_var and **bold** text";
        let para_map = build_visual_markdown_map(para_raw, &MarkdownBlockKind::Paragraph);
        assert_eq!(para_map.visible_text, "Use snake_case_var and bold text");
        let bold_vis = para_map.visible_text.find("bold").unwrap();
        let bold_raw = para_map.raw_offset_for_visible(bold_vis);
        assert_eq!(&para_raw[bold_raw..bold_raw + 4], "bold");
    }

    #[test]
    fn context_menu_spec_surfaces_search_cut_copy_paste_for_selection_in_write_and_read_modes() {
        // Write mode with active selection: Search, Cut, Copy, Paste all enabled at top
        let write_sel = build_context_menu_spec(true, true, true);
        let top4: Vec<(&str, bool)> = write_sel
            .iter()
            .take(4)
            .map(|i| (i.label, i.disabled))
            .collect();
        assert_eq!(
            top4,
            vec![
                ("Search", false),
                ("Cut", false),
                ("Copy", false),
                ("Paste", false),
            ]
        );

        // Read mode with active selection: Search & Copy enabled, Cut & Paste disabled
        let read_sel = build_context_menu_spec(true, false, false);
        let read_top4: Vec<(&str, bool)> = read_sel
            .iter()
            .take(4)
            .map(|i| (i.label, i.disabled))
            .collect();
        assert_eq!(
            read_top4,
            vec![
                ("Search", false),
                ("Cut", true),
                ("Copy", false),
                ("Paste", true),
            ]
        );
        assert!(!read_sel.iter().any(|i| matches!(
            i.kind,
            EditorContextMenuItemKind::HeadingSubmenu | EditorContextMenuItemKind::Table
        )));

        // No selection in Write mode: Copy/Cut disabled, Paste enabled
        let write_empty = build_context_menu_spec(false, true, true);
        let copy_item = write_empty
            .iter()
            .find(|i| i.kind == EditorContextMenuItemKind::Copy)
            .unwrap();
        let paste_item = write_empty
            .iter()
            .find(|i| i.kind == EditorContextMenuItemKind::Paste)
            .unwrap();
        assert!(copy_item.disabled);
        assert!(!paste_item.disabled);
    }

    #[test]
    fn outline_pixel_scroll_is_strictly_monotonic_with_zero_overshoot_and_selects_heading_title() {
        // Clamped target never exceeds max_scroll_y even for headings near document bottom
        assert_eq!(
            compute_clamped_scroll_target_y(1850.0, 1200.0, 12.0),
            1200.0
        );
        assert_eq!(compute_clamped_scroll_target_y(4.0, 1200.0, 12.0), 0.0);
        assert_eq!(compute_clamped_scroll_target_y(512.0, 1200.0, 12.0), 500.0);

        // Downward glide: strictly non-decreasing, never exceeds target_y
        let mut prev = 100.0_f32;
        for step in 0..=25 {
            let t = step as f32 / 25.0;
            let y = interpolate_scroll_y(100.0, 950.0, t);
            assert!(
                y >= prev,
                "downward scroll went backward at t={t}: {y} < {prev}"
            );
            assert!(y <= 950.0, "downward scroll overshot target at t={t}: {y}");
            prev = y;
        }
        assert_eq!(prev, 950.0);

        // Upward glide: strictly non-increasing, never drops below target_y
        let mut prev_up = 950.0_f32;
        for step in 0..=25 {
            let t = step as f32 / 25.0;
            let y = interpolate_scroll_y(950.0, 120.0, t);
            assert!(
                y <= prev_up,
                "upward scroll went forward at t={t}: {y} > {prev_up}"
            );
            assert!(y >= 120.0, "upward scroll overshot target at t={t}: {y}");
            prev_up = y;
        }
        assert_eq!(prev_up, 120.0);

        // Heading title selection ranges exclude leading `# ` and closing ` ##`
        let h1 = "# Orbital Telemetry";
        assert_eq!(&h1[heading_title_range_in_block(h1)], "Orbital Telemetry");

        let h3 = "### Tiêu đề tiếng Việt ###";
        assert_eq!(&h3[heading_title_range_in_block(h3)], "Tiêu đề tiếng Việt");

        let setext = "Summary Section\n===============";
        assert_eq!(
            &setext[heading_title_range_in_block(setext)],
            "Summary Section"
        );
    }

    #[test]
    fn issue_1_cross_block_column_mapping_and_backspace_delete_merging() {
        // Preserves column when arrowing between H1 and multi-line paragraph
        assert_eq!(
            target_offset_in_block_for_column("Hello\nWorld", true, 3),
            3
        );
        assert_eq!(
            target_offset_in_block_for_column("Hello\nWorld", false, 3),
            9
        );
        assert_eq!(
            target_offset_in_block_for_column("Tiếng Việt", true, 5),
            "Tiếng".len()
        );

        // Backspace at byte 0 of empty line after Heading removes the empty line cleanly
        let doc_empty = "# Issue 1\n";
        let (blocks, idx) = build_blocks_with_caret_slot(doc_empty, doc_empty.len());
        assert_eq!(idx, 1);
        assert!(blocks[1].range.is_empty());
        let merged = merge_adjacent_blocks_on_backspace(doc_empty, &blocks, idx).unwrap();
        assert_eq!(merged.new_text, "# Issue 1");
        assert_eq!(merged.new_selection, 9..9);

        // Backspace at byte 0 of paragraph after blank line collapses `\n\n` -> `\n` first, then joins
        let doc_gap = "# Heading\n\nBody";
        let blocks_gap = parse_markdown_blocks(doc_gap);
        let step1 = merge_adjacent_blocks_on_backspace(doc_gap, &blocks_gap, 1).unwrap();
        assert_eq!(step1.new_text, "# Heading\nBody");
        let blocks_tight = parse_markdown_blocks(&step1.new_text);
        let step2 = merge_adjacent_blocks_on_backspace(&step1.new_text, &blocks_tight, 1).unwrap();
        assert_eq!(step2.new_text, "# HeadingBody");
        assert_eq!(step2.new_selection, 9..9);

        // Delete at end of empty leading line removes it and lands on the next block
        let doc_lead = "\nSecond line";
        let (lead_blocks, lead_idx) = build_blocks_with_caret_slot(doc_lead, 0);
        assert_eq!(lead_idx, 0);
        let del = merge_adjacent_blocks_on_delete(doc_lead, &lead_blocks, 0).unwrap();
        assert_eq!(del.new_text, "Second line");
        assert_eq!(del.new_selection, 0..0);
    }

    #[test]
    fn issue_3_and_4_rendered_selection_resolves_single_block_multi_block_and_tables_and_deletes_cleanly()
     {
        let doc = "# Heading\n\nIntro **bold** text.\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nOutro line.";
        let blocks = parse_markdown_blocks(doc);
        let table_blk = blocks
            .iter()
            .find(|b| matches!(b.kind, MarkdownBlockKind::Table(_)))
            .expect("table block must exist");

        // 1. Selecting an entire formatted word (`bold`) inside `**bold**` consumes its matching
        //    markers cleanly instead of leaving orphan `****` or unbalanced `**`.
        let full_bold =
            resolve_rendered_selection_range(doc, &blocks, None, "bold").expect("matches bold");
        assert_eq!(&doc[full_bold.clone()], "**bold**");
        let after_bold = delete_document_range(doc, full_bold);
        assert!(after_bold.new_text.contains("Intro  text."));

        // Selecting a partial slice (`ol`) inside `**bold**` deletes ONLY those exact bytes.
        let part_bold =
            resolve_rendered_selection_range(doc, &blocks, None, "ol").expect("matches ol");
        assert_eq!(&doc[part_bold.clone()], "ol");
        let after_part = delete_document_range(doc, part_bold);
        assert!(after_part.new_text.contains("Intro **bd** text."));

        // 2. Selecting full visible heading title includes the leading `# ` marker so no orphan `# ` remains
        let full_h1 = resolve_rendered_selection_range(doc, &blocks, None, "Heading")
            .expect("matches full heading");
        assert_eq!(&doc[full_h1.clone()], "# Heading");
        let after_h1 = delete_document_range(doc, full_h1);
        assert!(after_h1.new_text.starts_with("Intro **bold** text."));

        // 3. Dragging across a table encloses the entire table range and deletes it cleanly
        let mid_table = (table_blk.range.start + table_blk.range.end) / 2;
        let table_sel = resolve_rendered_selection_range(
            doc,
            &blocks,
            Some(mid_table.saturating_sub(2)..(mid_table + 2)),
            "",
        )
        .expect("encloses table");
        assert_eq!(table_sel, table_blk.range);
        let after_table = delete_document_range(doc, table_sel);
        assert!(!after_table.new_text.contains("| A | B |"));
        assert!(
            after_table
                .new_text
                .contains("Intro **bold** text.\n\nOutro line."),
            "unexpected table deletion result: {:?}",
            after_table.new_text
        );
    }

    #[test]
    fn issue_5_splits_heading_and_media_embed_blocks_immediately_on_newline() {
        // Pressing Enter after `# Issue 5` must split so the next line is a normal Paragraph (not H1!)
        let h1_kind = MarkdownBlockKind::Heading {
            level: 1,
            text: "Issue 5".into(),
        };
        assert!(!should_resplit_active_block(&h1_kind, "# Issue 5"));
        assert!(should_resplit_active_block(&h1_kind, "# Issue 5\n"));
        assert!(should_resplit_active_block(
            &h1_kind,
            "# Issue 5\nKhi type xuống dòng"
        ));

        let after_h1_enter = "# Issue 5\n";
        let (blocks, active_idx) =
            build_blocks_with_caret_slot(after_h1_enter, after_h1_enter.len());
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            blocks[0].kind,
            MarkdownBlockKind::Heading { level: 1, .. }
        ));
        assert_eq!(blocks[1].kind, MarkdownBlockKind::Paragraph);
        assert_eq!(active_idx, 1);

        // Pressing Enter after `![[Pasted image 20261229004720.png]]` splits it into a rendered MediaEmbed block
        assert!(should_resplit_active_block(
            &MarkdownBlockKind::Paragraph,
            "![[Pasted image 20261229004720.png]]\n"
        ));
        let img_doc = "Khi type\n\n![[Pasted image 20261229004720.png]]\n";
        let (img_blocks, img_active) = build_blocks_with_caret_slot(img_doc, img_doc.len());
        assert_eq!(img_blocks.len(), 3);
        assert!(matches!(
            img_blocks[1].kind,
            MarkdownBlockKind::MediaEmbed(ref spec) if spec.target == "Pasted image 20261229004720.png"
        ));
        assert_eq!(img_blocks[2].kind, MarkdownBlockKind::Paragraph);
        assert_eq!(img_active, 2);

        // Plain single newline inside a normal paragraph stays in the same paragraph block
        assert!(!should_resplit_active_block(
            &MarkdownBlockKind::Paragraph,
            "Line 1\nLine 2"
        ));
        // Double newline (blank line) inside a paragraph splits cleanly into a new block
        assert!(should_resplit_active_block(
            &MarkdownBlockKind::Paragraph,
            "Line 1\n\n"
        ));
    }
}
