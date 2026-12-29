//! Interactive GFM Markdown Table engine (`DEC-018`, `TASK-142`, `TASK-094`)
//! built on `gpui_kit::component::table::{Table, TableHeader, TableBody, TableRow, TableHead, TableCell}`
//! and `gpui_kit::component::input::{Input, InputState}`.

use crate::editor::commands::all_line_bounds;
use crate::editor::hscroll::{
    DEFAULT_HORIZONTAL_FADE_WIDTH_PX, handle_gated_horizontal_wheel, horizontal_fade_overlay,
};
use crate::shell::icons::UiIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use gpui_kit::component::table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AppContext as _, ClickEvent, Context, Entity, EventEmitter, FontStyle, FontWeight,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    Render, ScrollEvent, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    StrikethroughStyle, Styled as _, StyledText, Subscription, Task, TextAlign, UnderlineStyle,
    Window, div, prelude::FluentBuilder as _, px, relative, transparent_black,
};
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;
use std::time::Duration;

const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(160);

static DELIMITER_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\|?(\s*:?-+:?\s*\|)+(\s*:?-+:?\s*)?$").unwrap());
static HTML_BR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());

/// Convert stored GFM table cell Markdown (`<br>` line breaks) into editable multi-line text.
pub fn table_cell_source_to_edit_text(source: &str) -> String {
    HTML_BR_RE.replace_all(source, "\n").into_owned()
}

/// Convert multi-line edited cell text back to GFM table cell source (`\n` -> `<br>`, escaping `|`).
pub fn table_cell_edit_text_to_source(value: &str) -> String {
    let normalized_nl = value.replace("\r\n", "\n").replace('\r', "\n");
    let with_br = normalized_nl.replace('\n', "<br>");
    normalize_table_cell(&with_br)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAlignment {
    Left,
    Center,
    Right,
}

impl TableAlignment {
    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Center,
            Self::Center => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub fn to_text_align(self) -> TextAlign {
        match self {
            Self::Left => TextAlign::Left,
            Self::Center => TextAlign::Center,
            Self::Right => TextAlign::Right,
        }
    }

    fn marker(self) -> &'static str {
        match self {
            Self::Left => ":---",
            Self::Center => ":---:",
            Self::Right => "---:",
        }
    }
}

/// Column sizing rule (`TASK-142`): `1–4` columns fit container width; `5+` scroll horizontally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableLayoutMode {
    FitContainer,
    HorizontalScroll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCellModel {
    pub source: String,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableModel {
    pub from: usize,
    pub to: usize,
    pub source: String,
    pub headers: Vec<TableCellModel>,
    pub rows: Vec<Vec<TableCellModel>>,
    pub alignments: Vec<TableAlignment>,
}

impl TableModel {
    pub fn column_count(&self) -> usize {
        self.headers.len()
    }

    pub fn layout_mode(&self) -> TableLayoutMode {
        if self.headers.len() >= 5 {
            TableLayoutMode::HorizontalScroll
        } else {
            TableLayoutMode::FitContainer
        }
    }

    /// Clone a mutation-owned draft (`DEC-018`: mutation drafts own their alignment arrays).
    pub fn to_source_draft(&self) -> TableSourceDraft {
        let cols = self.headers.len();
        TableSourceDraft {
            headers: self.headers.iter().map(|c| c.source.clone()).collect(),
            rows: self
                .rows
                .iter()
                .map(|row| {
                    (0..cols)
                        .map(|c| {
                            row.get(c)
                                .map(|cell| cell.source.clone())
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .collect(),
            alignments: self.alignments.clone(),
        }
    }
}

/// Mutable owned table draft used for structural & cell edits (`DEC-018`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableSourceDraft {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub alignments: Vec<TableAlignment>,
}

impl TableSourceDraft {
    pub fn update_cell(&mut self, row: isize, col: usize, value: &str) -> bool {
        let normalized = table_cell_edit_text_to_source(value);
        if row < 0 {
            if let Some(slot) = self.headers.get_mut(col) {
                if *slot == normalized {
                    return false;
                }
                *slot = normalized;
                return true;
            }
            false
        } else if let Some(target_row) = self.rows.get_mut(row as usize) {
            while target_row.len() <= col {
                target_row.push(String::new());
            }
            if target_row[col] == normalized {
                return false;
            }
            target_row[col] = normalized;
            true
        } else {
            false
        }
    }

    /// Insert an empty row directly below `row` (`-1` = below header, `0..` = below body row).
    pub fn add_row_below(&mut self, row: isize) -> usize {
        let insert_idx = ((row + 1).max(0) as usize).min(self.rows.len());
        self.rows
            .insert(insert_idx, vec![String::new(); self.headers.len()]);
        insert_idx
    }

    /// Delete body row `row` (header row cannot be deleted).
    pub fn delete_row(&mut self, row: usize) -> Option<isize> {
        if row >= self.rows.len() {
            return None;
        }
        self.rows.remove(row);
        if self.rows.is_empty() {
            Some(-1)
        } else {
            Some(row.min(self.rows.len() - 1) as isize)
        }
    }

    /// Insert a new left-aligned column immediately to the right of `col`.
    pub fn add_column_right(&mut self, col: usize) -> usize {
        let insert_idx = (col + 1).min(self.headers.len());
        self.headers
            .insert(insert_idx, format!("Column {}", insert_idx + 1));
        self.alignments.insert(insert_idx, TableAlignment::Left);
        for row in &mut self.rows {
            while row.len() < insert_idx {
                row.push(String::new());
            }
            row.insert(insert_idx, String::new());
        }
        insert_idx
    }

    /// Delete column `col` when more than one column exists.
    pub fn delete_column(&mut self, col: usize) -> Option<usize> {
        if self.headers.len() <= 1 || col >= self.headers.len() {
            return None;
        }
        self.headers.remove(col);
        if col < self.alignments.len() {
            self.alignments.remove(col);
        }
        for row in &mut self.rows {
            if col < row.len() {
                row.remove(col);
            }
        }
        Some(col.min(self.headers.len() - 1))
    }

    pub fn cycle_column_alignment(&mut self, col: usize) -> bool {
        if let Some(align) = self.alignments.get_mut(col) {
            *align = align.next();
            true
        } else {
            false
        }
    }

    /// Serialize back to canonical GFM pipe-table Markdown.
    pub fn serialize(&self) -> String {
        let cols = self.headers.len().max(1);
        let mut headers = self.headers.clone();
        headers.resize(cols, String::new());
        let mut alignments = self.alignments.clone();
        alignments.resize(cols, TableAlignment::Left);

        let format_row = |cells: &[String]| -> String {
            let rendered: Vec<String> = (0..cols)
                .map(|idx| normalize_table_cell(cells.get(idx).map(String::as_str).unwrap_or("")))
                .collect();
            format!("| {} |", rendered.join(" | "))
        };

        let sep = format!(
            "| {} |",
            alignments
                .iter()
                .map(|a| a.marker())
                .collect::<Vec<_>>()
                .join(" | ")
        );

        let mut lines = Vec::with_capacity(self.rows.len() + 2);
        lines.push(format_row(&headers));
        lines.push(sep);
        for row in &self.rows {
            lines.push(format_row(row));
        }
        lines.join("\n")
    }
}

/// Escape unescaped `|` outside matched inline backtick spans (`normalizeTableCell` parity).
pub fn normalize_table_cell(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut i = 0usize;
    let mut escaped = false;
    let mut code_ticks = 0usize;

    while i < chars.len() {
        let (byte_idx, ch) = chars[i];
        if ch == '`' && !escaped {
            let start = byte_idx;
            let mut end_i = i + 1;
            while end_i < chars.len() && chars[end_i].1 == '`' {
                end_i += 1;
            }
            let tick_len = end_i - i;
            if code_ticks == 0 {
                code_ticks = tick_len;
            } else if code_ticks == tick_len {
                code_ticks = 0;
            }
            let end_byte = chars.get(end_i).map(|&(b, _)| b).unwrap_or(source.len());
            output.push_str(&source[start..end_byte]);
            i = end_i;
            escaped = false;
            continue;
        }
        if ch == '|' && !escaped && code_ticks == 0 {
            output.push_str("\\|");
            escaped = false;
        } else {
            output.push(ch);
            escaped = !escaped && ch == '\\';
        }
        i += 1;
    }
    output
}

fn has_pipe_outside_code(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut escaped = false;
    let mut code_ticks = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' && !escaped {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let len = i - start;
            if code_ticks == 0 {
                code_ticks = len;
            } else if code_ticks == len {
                code_ticks = 0;
            }
            escaped = false;
            continue;
        }
        if bytes[i] == b'|' && !escaped && code_ticks == 0 {
            return true;
        }
        escaped = !escaped && bytes[i] == b'\\';
        i += 1;
    }
    false
}

/// Scan a GFM table row into cells without splitting pipes inside backtick code spans or `\|`.
fn scan_table_row(raw_line: &str, line_offset: usize) -> Vec<TableCellModel> {
    let line = raw_line.trim_end_matches('\r');
    let bytes = line.as_bytes();
    let mut cells = Vec::new();
    let mut cell_start: Option<usize> = None;
    let mut cell_end: usize = 0;
    let mut seg_start: usize = 0;
    let mut first = true;
    let mut escaped = false;
    let mut code_ticks = 0usize;

    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'`' && !escaped {
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let run_len = i - run_start;
            if code_ticks == 0 {
                code_ticks = run_len;
            } else if code_ticks == run_len {
                code_ticks = 0;
            }
            if cell_start.is_none() {
                cell_start = Some(run_start);
            }
            cell_end = i;
            escaped = false;
            continue;
        }
        if b == b'|' && !escaped && code_ticks == 0 {
            let has_cell_before = !first || cell_start.is_some();
            first = false;
            if has_cell_before {
                if let Some(cs) = cell_start {
                    cells.push(TableCellModel {
                        source: line[cs..cell_end].to_string(),
                        range: (line_offset + cs)..(line_offset + cell_end),
                    });
                } else {
                    let mid = line_offset + (seg_start + i) / 2;
                    cells.push(TableCellModel {
                        source: String::new(),
                        range: mid..mid,
                    });
                }
            }
            cell_start = None;
            cell_end = 0;
            seg_start = i + 1;
            i += 1;
            escaped = false;
            continue;
        }
        if escaped || (b != b' ' && b != b'\t') {
            if cell_start.is_none() {
                cell_start = Some(i);
            }
            let ch_len = line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            cell_end = i + ch_len;
            i += ch_len;
            escaped = !escaped && b == b'\\';
            continue;
        }
        escaped = false;
        i += 1;
    }

    if let Some(cs) = cell_start {
        cells.push(TableCellModel {
            source: line[cs..cell_end].to_string(),
            range: (line_offset + cs)..(line_offset + cell_end),
        });
    }
    cells
}

fn parse_alignments(delimiter_line: &str, col_count: usize) -> Vec<TableAlignment> {
    let trimmed = delimiter_line.trim();
    let stripped = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed);
    let parts: Vec<&str> = stripped.split('|').collect();
    (0..col_count)
        .map(|idx| {
            let cell = parts.get(idx).copied().unwrap_or("---").trim();
            let left = cell.starts_with(':');
            let right = cell.ends_with(':');
            match (left, right) {
                (true, true) => TableAlignment::Center,
                (false, true) => TableAlignment::Right,
                _ => TableAlignment::Left,
            }
        })
        .collect()
}

/// Parse all GFM tables in `source` (skipping fenced code blocks).
pub fn parse_tables(source: &str) -> Vec<TableModel> {
    let lines = all_line_bounds(source);
    let mut tables = Vec::new();
    let mut i = 0usize;
    let mut in_fence: Option<(char, usize)> = None;

    while i < lines.len() {
        let (s, e) = lines[i];
        let line = &source[s..e];
        let trimmed = line.trim_start();

        if let Some((fc, fl)) = in_fence {
            if trimmed.starts_with(fc)
                && trimmed.chars().take_while(|&c| c == fc).count() >= fl
                && trimmed.trim_start_matches(fc).trim().is_empty()
            {
                in_fence = None;
            }
            i += 1;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fc = trimmed.chars().next().unwrap_or('`');
            let fl = trimmed.chars().take_while(|&c| c == fc).count();
            if fl >= 3 {
                in_fence = Some((fc, fl));
                i += 1;
                continue;
            }
        }

        if i + 1 < lines.len() && has_pipe_outside_code(line) {
            let (ds, de) = lines[i + 1];
            let delim_line = &source[ds..de];
            if DELIMITER_LINE_RE.is_match(delim_line.trim()) {
                let headers = scan_table_row(line, s);
                let delim_cells = scan_table_row(delim_line, ds);
                if !headers.is_empty() && headers.len() == delim_cells.len() {
                    let alignments = parse_alignments(delim_line, headers.len());
                    let mut rows = Vec::new();
                    let mut end_idx = i + 1;
                    let mut r = i + 2;
                    while r < lines.len() {
                        let (rs, re) = lines[r];
                        let rline = &source[rs..re];
                        if rline.trim().is_empty() || !has_pipe_outside_code(rline) {
                            break;
                        }
                        rows.push(scan_table_row(rline, rs));
                        end_idx = r;
                        r += 1;
                    }
                    let table_from = s;
                    let table_to = lines[end_idx].1;
                    tables.push(TableModel {
                        from: table_from,
                        to: table_to,
                        source: source[table_from..table_to].to_string(),
                        headers,
                        rows,
                        alignments,
                    });
                    i = end_idx + 1;
                    continue;
                }
            }
        }
        i += 1;
    }

    tables
}

// ---------------------------------------------------------------------------
// GPUI Interactive Table Widget (using `gpui_kit::component::table` & `Input`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum TableWidgetEvent {
    /// Table source was mutated (cell edit or row/column add/delete/alignment).
    TableChanged {
        from: usize,
        to: usize,
        replacement: String,
    },
    /// User requested deleting the entire table block (e.g. from the table toolbar).
    DeleteRequested { from: usize, to: usize },
    /// Cursor pressed Up on the first visual line of the header row to leave upward.
    ExitUp { from: usize },
    /// Cursor pressed Down on the last visual line of the last body row to leave downward.
    ExitDown { to: usize },
}

/// Inline formatting kind extracted from a Markdown table cell for rendered display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableInlineStyle {
    Bold,
    Italic,
    BoldItalic,
    Strikethrough,
    InlineCode,
    Link,
    WikiLink,
}

fn find_markdown_link_dest_end(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() => i += 2,
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
                i += 1;
            }
            b'\r' | b'\n' => return None,
            _ => i += 1,
        }
    }
    None
}

/// Parse inline Markdown inside an inactive table cell (`**bold**`, `*italic*`, `~~strike~~`,
/// `` `code` ``, `[label](url)`, `[[WikiLink]]`, and GFM `\|` pipe escapes) into display text
/// plus UTF-8 byte style spans.
pub fn parse_table_cell_inline_runs(
    source: &str,
) -> (String, Vec<(Range<usize>, TableInlineStyle)>) {
    let normalized_br = HTML_BR_RE.replace_all(source, "\n");
    let source = normalized_br.as_ref();
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut plain = String::with_capacity(len);
    let mut runs = Vec::new();
    let mut i = 0usize;

    while i < len {
        // Escaped pipe or markdown punctuation (`\|`, `\*`, `\\`, etc.)
        if bytes[i] == b'\\' && i + 1 < len {
            let next_ch = source[i + 1..].chars().next().unwrap_or('\\');
            plain.push(next_ch);
            i += 1 + next_ch.len_utf8();
            continue;
        }
        // Inline code span `` `...` `` (GFM unescapes `\|` inside table cell code spans too)
        if bytes[i] == b'`' {
            let ticks = source[i..].bytes().take_while(|&b| b == b'`').count();
            let needle = "`".repeat(ticks);
            if let Some(rel) = source[i + ticks..].find(&needle) {
                let inner = &source[i + ticks..i + ticks + rel];
                let unescaped = inner.replace("\\|", "|");
                let start = plain.len();
                plain.push_str(&unescaped);
                let end = plain.len();
                if start < end {
                    runs.push((start..end, TableInlineStyle::InlineCode));
                }
                i += ticks + rel + ticks;
                continue;
            }
        }
        // WikiLink `[[Target]]` or `[[Target|Alias]]`
        if source[i..].starts_with("[[")
            && let Some(rel) = source[i + 2..].find("]]")
        {
            let inner = &source[i + 2..i + 2 + rel];
            if !inner.is_empty() && !inner.contains('\n') {
                let display = inner
                    .split_once("\\|")
                    .or_else(|| inner.split_once('|'))
                    .map(|(_, alias)| alias.trim())
                    .filter(|alias| !alias.is_empty())
                    .unwrap_or_else(|| inner.trim())
                    .replace("\\|", "|");
                let start = plain.len();
                plain.push_str(&display);
                let end = plain.len();
                if start < end {
                    runs.push((start..end, TableInlineStyle::WikiLink));
                }
                i += 2 + rel + 2;
                continue;
            }
        }
        // Standard Markdown link `[label](url)` -> render clean `label` styled as a link
        if bytes[i] == b'['
            && let Some(rb) = source[i + 1..].find("](")
        {
            let label_raw = &source[i + 1..i + 1 + rb];
            let dest_start = i + 1 + rb + 2;
            if !label_raw.contains('\n')
                && !label_raw.contains('[')
                && let Some(dest_len) = find_markdown_link_dest_end(&source[dest_start..])
            {
                let (label_plain, mut inner_runs) = parse_table_cell_inline_runs(label_raw);
                let start = plain.len();
                plain.push_str(&label_plain);
                let end = plain.len();
                if start < end {
                    runs.push((start..end, TableInlineStyle::Link));
                    for (r, st) in inner_runs.drain(..) {
                        runs.push(((start + r.start)..(start + r.end), st));
                    }
                }
                i = dest_start + dest_len + 1;
                continue;
            }
        }
        // Bold+Italic / Bold / Italic / Strikethrough delimiters
        let matched = [
            ("***", TableInlineStyle::BoldItalic),
            ("___", TableInlineStyle::BoldItalic),
            ("**", TableInlineStyle::Bold),
            ("__", TableInlineStyle::Bold),
            ("~~", TableInlineStyle::Strikethrough),
            ("*", TableInlineStyle::Italic),
            ("_", TableInlineStyle::Italic),
        ]
        .into_iter()
        .find_map(|(delim, style)| {
            if !source[i..].starts_with(delim) {
                return None;
            }
            // CommonMark intraword underscore rule: don't italicize `snake_case_name`
            if delim.starts_with('_')
                && i > 0
                && source[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
            {
                return None;
            }
            let open_end = i + delim.len();
            if open_end >= len
                || matches!(bytes[open_end], b' ' | b'\t')
                || bytes[open_end] == delim.as_bytes()[0]
            {
                return None;
            }
            let rel = source[open_end..].find(delim)?;
            if rel == 0 || matches!(bytes[open_end + rel - 1], b' ' | b'\t' | b'\\') {
                return None;
            }
            let next_i = open_end + rel + delim.len();
            if delim.starts_with('_')
                && next_i < len
                && source[next_i..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric)
            {
                return None;
            }
            Some((delim, style, &source[open_end..open_end + rel], next_i))
        });

        if let Some((_, style, inner, next_i)) = matched {
            let start = plain.len();
            let unescaped = inner.replace("\\|", "|");
            plain.push_str(&unescaped);
            let end = plain.len();
            if start < end {
                runs.push((start..end, style));
            }
            i = next_i;
            continue;
        }

        let ch = source[i..].chars().next().unwrap_or(' ');
        plain.push(ch);
        i += ch.len_utf8();
    }

    (plain, runs)
}

fn render_formatted_table_cell(
    source: &str,
    code_bg: Hsla,
    code_text: Hsla,
    link_color: Hsla,
) -> StyledText {
    if source.is_empty() {
        return StyledText::new(SharedString::new_static(" "));
    }
    let (plain, runs) = parse_table_cell_inline_runs(source);
    let display = if plain.is_empty() {
        SharedString::new_static(" ")
    } else {
        SharedString::from(plain)
    };
    let highlights: Vec<(Range<usize>, HighlightStyle)> = runs
        .into_iter()
        .map(|(range, style)| {
            let hl = match style {
                TableInlineStyle::Bold => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
                TableInlineStyle::Italic => HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
                TableInlineStyle::BoldItalic => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
                TableInlineStyle::Strikethrough => HighlightStyle {
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.0),
                        color: None,
                    }),
                    ..Default::default()
                },
                TableInlineStyle::InlineCode => HighlightStyle {
                    color: Some(code_text),
                    background_color: Some(code_bg),
                    ..Default::default()
                },
                TableInlineStyle::Link | TableInlineStyle::WikiLink => HighlightStyle {
                    color: Some(link_color),
                    underline: Some(UnderlineStyle {
                        color: Some(link_color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            };
            (range, hl)
        })
        .collect();
    StyledText::new(display).with_highlights(highlights)
}

/// Interactive Markdown table widget embedded in `EditorView` (`EditRender` & `View`).
///
/// - Uses built-in `gpui_kit::component::table::{Table, TableHeader, TableBody, TableRow, TableHead, TableCell}`
/// - Uses built-in `gpui_kit::component::input::{Input, InputState}` for inline cell editing in Write mode
/// - Enforces `1–4` column fit vs `5+` horizontal scroll (`TASK-142`)
/// - Enforces strict Read-mode mutation lock (`TASK-094`)
/// - Provides hover `+`/`−` row & column controls with `160ms` leave grace delay + active row/col highlight
pub struct InteractiveTableWidget {
    table: TableModel,
    read_only: bool,
    selected: bool,
    scroll_handle: ScrollHandle,
    active_cell: Option<(isize, usize)>,
    hovered_cell: Option<(isize, usize)>,
    editing_cell: Option<(isize, usize)>,
    cell_input: Option<Entity<TextareaState>>,
    cell_subscription: Option<Subscription>,
    hide_controls_task: Option<Task<()>>,
}

impl EventEmitter<TableWidgetEvent> for InteractiveTableWidget {}

impl InteractiveTableWidget {
    pub fn new(table: TableModel, read_only: bool) -> Self {
        Self {
            table,
            read_only,
            selected: false,
            scroll_handle: ScrollHandle::new(),
            active_cell: None,
            hovered_cell: None,
            editing_cell: None,
            cell_input: None,
            cell_subscription: None,
            hide_controls_task: None,
        }
    }

    pub fn matches_table(&self, table: &TableModel, read_only: bool) -> bool {
        self.table.source == table.source
            && self.table.from == table.from
            && self.table.to == table.to
            && self.read_only == read_only
    }

    pub fn is_editing(&self) -> bool {
        self.editing_cell.is_some()
    }

    pub fn set_selected(&mut self, selected: bool, cx: &mut Context<Self>) {
        if self.selected == selected {
            return;
        }
        self.selected = selected;
        if selected && self.editing_cell.is_some() {
            self.commit_active_edit(cx);
            self.editing_cell = None;
            self.cell_input = None;
            self.cell_subscription = None;
        }
        cx.notify();
    }

    pub fn start_editing_edge(
        &mut self,
        from_top: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        let target_row = if from_top || self.table.rows.is_empty() {
            -1
        } else {
            (self.table.rows.len() - 1) as isize
        };
        self.start_editing(target_row, 0, window, cx);
    }

    pub fn sync_table(&mut self, table: TableModel, read_only: bool, cx: &mut Context<Self>) {
        if self.matches_table(&table, read_only) {
            return;
        }
        self.table = table;
        self.read_only = read_only;
        if read_only {
            self.editing_cell = None;
            self.cell_input = None;
            self.cell_subscription = None;
        }
        cx.notify();
    }

    fn cell_cursor_visual_edge(&self, cx: &gpui_kit::App) -> (bool, bool) {
        let Some(input) = self.cell_input.as_ref() else {
            return (true, true);
        };
        let state = input.read(cx);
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

    pub fn start_editing(
        &mut self,
        row: isize,
        col: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        if self.editing_cell == Some((row, col)) {
            return;
        }
        self.commit_active_edit(cx);
        self.selected = false;

        let initial_raw = if row < 0 {
            self.table
                .headers
                .get(col)
                .map(|c| c.source.clone())
                .unwrap_or_default()
        } else {
            self.table
                .rows
                .get(row as usize)
                .and_then(|r| r.get(col))
                .map(|c| c.source.clone())
                .unwrap_or_default()
        };
        let initial = table_cell_source_to_edit_text(&initial_raw);
        let initial_len = initial.len();

        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 30)
                .soft_wrap(true)
                .submit_on_enter(true)
                .default_value(initial)
        });
        input.update(cx, |state, cx| {
            state.set_selected_range(initial_len..initial_len, cx);
            state.focus(window, cx);
        });

        let sub =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { shift, .. } => {
                        if *shift {
                            return;
                        }
                        let current = this.editing_cell;
                        this.commit_active_edit(cx);
                        if let Some((cur_row, cur_col)) = current {
                            let next_row = cur_row + 1;
                            if (next_row as usize) < this.table.rows.len() {
                                this.editing_cell = None;
                                this.cell_input = None;
                                this.cell_subscription = None;
                                this.start_editing(next_row, cur_col, window, cx);
                                return;
                            }
                        }
                        this.editing_cell = None;
                        this.cell_input = None;
                        this.cell_subscription = None;
                        cx.notify();
                    }
                    InputEvent::Blur => {
                        this.commit_active_edit(cx);
                        this.editing_cell = None;
                        this.cell_input = None;
                        this.cell_subscription = None;
                        cx.notify();
                    }
                    InputEvent::Change | InputEvent::Focus => {}
                },
            );

        self.active_cell = Some((row, col));
        self.editing_cell = Some((row, col));
        self.cell_input = Some(input);
        self.cell_subscription = Some(sub);
        cx.notify();
    }

    pub fn focus_next_cell(&mut self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let cols = self.table.column_count().max(1);
        let total_rows = self.table.rows.len() as isize + 1;
        let (cur_row, cur_col) = self.editing_cell.or(self.active_cell).unwrap_or((-1, 0));
        let flat = ((cur_row + 1) as usize) * cols + cur_col;
        let total = (total_rows as usize) * cols;
        if total == 0 {
            return;
        }
        let next_flat = if reverse {
            flat.checked_sub(1).unwrap_or(total - 1)
        } else {
            (flat + 1) % total
        };
        let next_row = (next_flat / cols) as isize - 1;
        let next_col = next_flat % cols;
        self.start_editing(next_row, next_col, window, cx);
    }

    pub fn cancel_editing(&mut self, cx: &mut Context<Self>) {
        self.editing_cell = None;
        self.cell_input = None;
        self.cell_subscription = None;
        cx.notify();
    }

    fn commit_active_edit(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let Some((row, col)) = self.editing_cell else {
            return;
        };
        let Some(input) = self.cell_input.as_ref() else {
            return;
        };
        let value = input.read(cx).value().to_string();
        let mut draft = self.table.to_source_draft();
        if draft.update_cell(row, col, &value) {
            self.emit_draft_change(draft, cx);
        }
    }

    fn emit_draft_change(&mut self, draft: TableSourceDraft, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        let replacement = draft.serialize();
        cx.emit(TableWidgetEvent::TableChanged {
            from: self.table.from,
            to: self.table.to,
            replacement,
        });
    }

    fn on_hover_cell(&mut self, row: isize, col: usize, cx: &mut Context<Self>) {
        self.hide_controls_task = None;
        if self.hovered_cell != Some((row, col)) {
            self.hovered_cell = Some((row, col));
            self.active_cell = Some((row, col));
            cx.notify();
        }
    }

    fn schedule_hide_controls(&mut self, cx: &mut Context<Self>) {
        if self.editing_cell.is_some() {
            return;
        }
        self.hide_controls_task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(HOVER_LEAVE_GRACE).await;
            let _ = weak.update(cx, |this, cx| {
                if this.editing_cell.is_none() {
                    this.hovered_cell = None;
                    this.active_cell = None;
                    cx.notify();
                }
            });
        }));
    }
}

impl Render for InteractiveTableWidget {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let border_color = theme.table_row_border;
        let table_bg = theme.table;
        let table_head_bg = theme.table_head;
        let table_head_fg = theme.table_head_foreground;
        let table_even_bg = theme.table_even;
        let table_hover_bg = theme.table_hover;
        let body_font = theme.font_family.clone();
        let body_fg = theme.foreground;
        let code_bg = theme.secondary;
        let code_text = theme.accent_foreground;
        let link_color = theme.link;
        let accent_soft = theme.accent.opacity(0.08);
        let accent_cross = theme.accent.opacity(0.16);
        let selection_tint = theme.selection.opacity(0.32);
        let accent_border = theme.accent;
        let is_selected = self.selected;
        let read_only = self.read_only;
        let wide_columns = self.table.layout_mode() == TableLayoutMode::HorizontalScroll;
        let active = if read_only {
            None
        } else {
            self.editing_cell.or(self.hovered_cell).or(self.active_cell)
        };
        let col_count = self.table.column_count();

        let cell_min_width = if wide_columns { px(144.0) } else { px(64.0) };

        let is_drag_click = |event: &ClickEvent| -> bool {
            if let ClickEvent::Mouse(mouse) = event {
                let dx: f32 = (mouse.up.position.x - mouse.down.position.x).abs().into();
                let dy: f32 = (mouse.up.position.y - mouse.down.position.y).abs().into();
                dx > 4.0 || dy > 4.0
            } else {
                false
            }
        };

        // Header cells
        let header_cells: Vec<TableHead> = self
            .table
            .headers
            .iter()
            .enumerate()
            .map(|(col_ix, cell)| {
                let is_editing = !read_only && self.editing_cell == Some((-1, col_ix));
                let in_row = active.is_some_and(|(r, _)| r == -1);
                let in_col = active.is_some_and(|(_, c)| c == col_ix);
                let align = self
                    .table
                    .alignments
                    .get(col_ix)
                    .copied()
                    .unwrap_or(TableAlignment::Left);

                let content = if is_editing {
                    if let Some(input) = self.cell_input.as_ref() {
                        div()
                            .w_full()
                            .min_w_0()
                            .ml(px(-4.0))
                            .mr(px(-4.0))
                            .child(
                                Textarea::new(input)
                                    .xsmall()
                                    .appearance(false)
                                    .bordered(false)
                                    .bg(transparent_black())
                                    .font_family(body_font.clone())
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .line_height(relative(1.45)),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .child(render_formatted_table_cell(
                                &cell.source,
                                code_bg,
                                code_text,
                                link_color,
                            ))
                            .into_any_element()
                    }
                } else {
                    div()
                        .id(("tbl-hdr", col_ix))
                        .w_full()
                        .min_w_0()
                        .min_h(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(table_head_fg)
                        .text_align(align.to_text_align())
                        .child(render_formatted_table_cell(
                            &cell.source,
                            code_bg,
                            code_text,
                            link_color,
                        ))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if !this.read_only {
                                this.on_hover_cell(-1, col_ix, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            if !this.read_only && !is_drag_click(event) {
                                cx.stop_propagation();
                                this.start_editing(-1, col_ix, window, cx);
                            }
                        }))
                        .into_any_element()
                };

                let mut head = TableHead::new()
                    .items_start()
                    .min_w(cell_min_width)
                    .px_3()
                    .py_2()
                    .when(col_ix + 1 < col_count, |el| {
                        el.border_r_1().border_color(border_color)
                    })
                    .child(content);
                if is_selected {
                    head = head.bg(selection_tint);
                } else if in_row && in_col {
                    head = head.bg(accent_cross);
                } else if in_row || in_col {
                    head = head.bg(accent_soft);
                }
                head
            })
            .collect();

        // Body rows
        let body_rows: Vec<TableRow> = self
            .table
            .rows
            .iter()
            .enumerate()
            .map(|(row_ix, row)| {
                let row_id = row_ix as isize;
                let row_bg = if row_ix % 2 == 1 {
                    table_even_bg
                } else {
                    table_bg
                };
                let cells: Vec<TableCell> = (0..col_count)
                    .map(|col_ix| {
                        let cell_text = row
                            .get(col_ix)
                            .map(|c| c.source.clone())
                            .unwrap_or_default();
                        let is_editing = !read_only && self.editing_cell == Some((row_id, col_ix));
                        let in_row = active.is_some_and(|(r, _)| r == row_id);
                        let in_col = active.is_some_and(|(_, c)| c == col_ix);
                        let align = self
                            .table
                            .alignments
                            .get(col_ix)
                            .copied()
                            .unwrap_or(TableAlignment::Left);

                        let content = if is_editing {
                            if let Some(input) = self.cell_input.as_ref() {
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .ml(px(-4.0))
                                    .mr(px(-4.0))
                                    .child(
                                        Textarea::new(input)
                                            .xsmall()
                                            .appearance(false)
                                            .bordered(false)
                                            .bg(transparent_black())
                                            .font_family(body_font.clone())
                                            .text_sm()
                                            .line_height(relative(1.45)),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .child(render_formatted_table_cell(
                                        &cell_text, code_bg, code_text, link_color,
                                    ))
                                    .into_any_element()
                            }
                        } else {
                            div()
                                .id(("tbl-cell", row_ix * 1024 + col_ix))
                                .w_full()
                                .min_w_0()
                                .min_h(px(22.0))
                                .text_color(body_fg)
                                .text_align(align.to_text_align())
                                .child(render_formatted_table_cell(
                                    &cell_text, code_bg, code_text, link_color,
                                ))
                                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                    if !this.read_only {
                                        this.on_hover_cell(row_id, col_ix, cx);
                                    }
                                }))
                                .on_click(cx.listener(
                                    move |this, event: &ClickEvent, window, cx| {
                                        if !this.read_only && !is_drag_click(event) {
                                            cx.stop_propagation();
                                            this.start_editing(row_id, col_ix, window, cx);
                                        }
                                    },
                                ))
                                .into_any_element()
                        };

                        let mut td = TableCell::new()
                            .items_start()
                            .min_w(cell_min_width)
                            .px_3()
                            .py_2()
                            .when(col_ix + 1 < col_count, |el| {
                                el.border_r_1().border_color(border_color)
                            })
                            .child(content);
                        if is_selected {
                            td = td.bg(selection_tint);
                        } else if in_row && in_col {
                            td = td.bg(accent_cross);
                        } else if in_row || in_col {
                            td = td.bg(accent_soft);
                        }
                        td
                    })
                    .collect();

                TableRow::new()
                    .id(("tbl-row", row_ix))
                    .bg(row_bg)
                    .hover(move |s| s.bg(table_hover_bg))
                    .children(cells)
            })
            .collect();

        // Built-in `gpui_kit::component::table::Table` with full Collectives theme styling
        let mut table_el = Table::new()
            .accessibility_label("Markdown table")
            .small()
            .font_family(body_font)
            .text_sm()
            .line_height(relative(1.45))
            .bg(table_bg)
            .overflow_hidden()
            .child(
                TableHeader::new()
                    .bg(table_head_bg)
                    .text_color(table_head_fg)
                    .border_b_1()
                    .border_color(border_color)
                    .child(TableRow::new().children(header_cells)),
            )
            .child(TableBody::new().children(body_rows));

        let outer_border = if is_selected {
            accent_border
        } else {
            border_color
        };

        let table_scroll = if wide_columns {
            // Keep the rounded outer border fixed to the viewport while columns scroll smoothly
            // inside via `Shift + Wheel` (or horizontal trackpad swipe), letting plain vertical
            // mouse wheel bubble up to scroll the parent note (`TASK-173`).
            let scroll_handle = self.scroll_handle.clone();
            div()
                .relative()
                .w_full()
                .rounded_md()
                .when(is_selected, |d| d.border_2())
                .when(!is_selected, |d| d.border_1())
                .border_color(outer_border)
                .bg(table_bg)
                .overflow_hidden()
                .child(
                    div()
                        .id(("tbl-hscroll", self.table.from))
                        .w_full()
                        .overflow_x_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll_handle)
                        .on_scroll(cx.listener(move |_this, event: &ScrollEvent, window, cx| {
                            if handle_gated_horizontal_wheel(&scroll_handle, event, window) {
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .w_full()
                                .min_w(px((col_count as f32) * 148.0))
                                .child(table_el),
                        ),
                )
                .child(horizontal_fade_overlay(
                    self.scroll_handle.clone(),
                    table_bg,
                    DEFAULT_HORIZONTAL_FADE_WIDTH_PX,
                    px(0.0),
                ))
                .into_any_element()
        } else {
            table_el = table_el
                .when(is_selected, |t| t.border_2())
                .when(!is_selected, |t| t.border_1())
                .border_color(outer_border)
                .rounded_md();
            div().w_full().child(table_el).into_any_element()
        };

        // Hover structural icon toolbar (add/delete row, add/delete column, cycle alignment) — Write mode ONLY (`TASK-094`)
        let controls = if !read_only {
            if let Some((active_row, active_col)) = active {
                let row_label = if active_row < 0 {
                    "header row".to_string()
                } else {
                    format!("row {}", active_row + 1)
                };
                let can_delete_row = active_row >= 0;
                let can_delete_col = col_count > 1;
                let current_align = self
                    .table
                    .alignments
                    .get(active_col)
                    .copied()
                    .unwrap_or(TableAlignment::Left);
                let (align_icon_path, align_label) = match current_align {
                    TableAlignment::Left => (UiIcon::AlignLeft.asset_path(), "Left"),
                    TableAlignment::Center => (UiIcon::AlignCenter.asset_path(), "Center"),
                    TableAlignment::Right => (UiIcon::AlignRight.asset_path(), "Right"),
                };
                let toolbar_bg = theme.secondary;
                let divider = || div().w(px(1.0)).h(px(14.0)).mx(px(2.0)).bg(border_color);
                Some(
                    h_flex().mt_1p5().justify_end().child(
                        h_flex()
                            .gap(px(2.0))
                            .px(px(4.0))
                            .py(px(2.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(border_color)
                            .bg(toolbar_bg)
                            .shadow_xs()
                            .items_center()
                            .child(
                                Button::new(("tbl-add-row", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::RowInsert.asset_path()))
                                    .tooltip(format!("Insert row below {row_label}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.commit_active_edit(cx);
                                        let mut draft = this.table.to_source_draft();
                                        draft.add_row_below(active_row);
                                        this.emit_draft_change(draft, cx);
                                    })),
                            )
                            .child(
                                Button::new(("tbl-del-row", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::RowDelete.asset_path()))
                                    .disabled(!can_delete_row)
                                    .tooltip(format!("Delete {row_label}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if active_row >= 0 {
                                            this.commit_active_edit(cx);
                                            let mut draft = this.table.to_source_draft();
                                            if draft.delete_row(active_row as usize).is_some() {
                                                this.emit_draft_change(draft, cx);
                                            }
                                        }
                                    })),
                            )
                            .child(divider())
                            .child(
                                Button::new(("tbl-add-col", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ColInsert.asset_path()))
                                    .tooltip(format!(
                                        "Insert column right of column {}",
                                        active_col + 1
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.commit_active_edit(cx);
                                        let mut draft = this.table.to_source_draft();
                                        draft.add_column_right(active_col);
                                        this.emit_draft_change(draft, cx);
                                    })),
                            )
                            .child(
                                Button::new(("tbl-del-col", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ColDelete.asset_path()))
                                    .disabled(!can_delete_col)
                                    .tooltip(format!("Delete column {}", active_col + 1))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.commit_active_edit(cx);
                                        let mut draft = this.table.to_source_draft();
                                        if draft.delete_column(active_col).is_some() {
                                            this.emit_draft_change(draft, cx);
                                        }
                                    })),
                            )
                            .child(divider())
                            .child(
                                Button::new(("tbl-align-col", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(align_icon_path))
                                    .tooltip(format!(
                                        "Column {} alignment: {align_label} (click to cycle)",
                                        active_col + 1
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.commit_active_edit(cx);
                                        let mut draft = this.table.to_source_draft();
                                        if draft.cycle_column_alignment(active_col) {
                                            this.emit_draft_change(draft, cx);
                                        }
                                    })),
                            )
                            .child(divider())
                            .child(
                                Button::new(("tbl-del-table", self.table.from))
                                    .xsmall()
                                    .ghost()
                                    .icon(
                                        Icon::default()
                                            .path(UiIcon::Trash.asset_path())
                                            .text_color(theme.danger),
                                    )
                                    .tooltip("Delete table")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let from = this.table.from;
                                        let to = this.table.to;
                                        this.editing_cell = None;
                                        this.cell_input = None;
                                        this.cell_subscription = None;
                                        cx.emit(TableWidgetEvent::DeleteRequested { from, to });
                                    })),
                            ),
                    ),
                )
            } else {
                None
            }
        } else {
            None
        };

        v_flex()
            .id(("tbl-container", self.table.from))
            .w_full()
            .my_3()
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.read_only {
                    return;
                }
                let Some((cur_row, cur_col)) = this.editing_cell else {
                    return;
                };
                let (on_first, _) = this.cell_cursor_visual_edge(cx);
                if !on_first {
                    return;
                }
                cx.stop_propagation();
                this.commit_active_edit(cx);
                if cur_row > -1 {
                    this.editing_cell = None;
                    this.cell_input = None;
                    this.cell_subscription = None;
                    this.start_editing(cur_row - 1, cur_col, window, cx);
                } else {
                    let from = this.table.from;
                    this.editing_cell = None;
                    this.cell_input = None;
                    this.cell_subscription = None;
                    cx.emit(TableWidgetEvent::ExitUp { from });
                    cx.notify();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.read_only {
                    return;
                }
                let Some((cur_row, cur_col)) = this.editing_cell else {
                    return;
                };
                let (_, on_last) = this.cell_cursor_visual_edge(cx);
                if !on_last {
                    return;
                }
                cx.stop_propagation();
                this.commit_active_edit(cx);
                let next_row = cur_row + 1;
                if (next_row as usize) < this.table.rows.len() {
                    this.editing_cell = None;
                    this.cell_input = None;
                    this.cell_subscription = None;
                    this.start_editing(next_row, cur_col, window, cx);
                } else {
                    let to = this.table.to;
                    this.editing_cell = None;
                    this.cell_input = None;
                    this.cell_subscription = None;
                    cx.emit(TableWidgetEvent::ExitDown { to });
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.read_only || this.editing_cell.is_none() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "tab" => {
                        this.focus_next_cell(event.keystroke.modifiers.shift, window, cx);
                        cx.stop_propagation();
                    }
                    "escape" => {
                        this.cancel_editing(cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hide_controls_task = None;
                } else {
                    this.schedule_hide_controls(cx);
                }
            }))
            .child(table_scroll)
            .children(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_table_with_pipe_inside_code_span_and_alignments() {
        let md = "Intro\n\n| Name | Expr | Count |\n| :--- | :---: | ---: |\n| A | `x | y` | 10 |\n\nAfter";
        let tables = parse_tables(md);
        assert_eq!(tables.len(), 1);
        let t = &tables[0];
        assert_eq!(t.headers.len(), 3);
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0][1].source, "`x | y`");
        assert_eq!(
            t.alignments,
            vec![
                TableAlignment::Left,
                TableAlignment::Center,
                TableAlignment::Right
            ]
        );
        assert_eq!(t.layout_mode(), TableLayoutMode::FitContainer);
    }

    #[test]
    fn switches_to_horizontal_scroll_at_five_columns() {
        let md = "| 1 | 2 | 3 | 4 | 5 |\n| --- | --- | --- | --- | --- |\n| a | b | c | d | e |";
        let tables = parse_tables(md);
        assert_eq!(tables[0].layout_mode(), TableLayoutMode::HorizontalScroll);
    }

    #[test]
    fn structural_mutations_clone_alignments_and_escape_pipes() {
        let md = "| A | B |\n| :--- | ---: |\n| 1 | 2 |";
        let table = &parse_tables(md)[0];
        let mut draft = table.to_source_draft();
        draft.add_column_right(0);
        draft.add_row_below(0);
        draft.update_cell(1, 0, "left | right");
        // Original table alignments remain untouched (`DEC-018`)
        assert_eq!(table.alignments.len(), 2);
        assert_eq!(draft.alignments.len(), 3);
        let serialized = draft.serialize();
        assert!(serialized.contains("left \\| right"));
        assert!(serialized.contains("Column 2"));
    }

    #[test]
    fn wide_table_wheel_gating_only_consumes_shift_or_horizontal_gestures() {
        use crate::editor::hscroll::{
            HorizontalFadeState, HorizontalWheelAction, classify_horizontal_wheel,
        };

        let md = "| C1 | C2 | C3 | C4 | C5 | C6 |\n| --- | --- | --- | --- | --- | --- |\n| 1 | 2 | 3 | 4 | 5 | 6 |";
        let table = &parse_tables(md)[0];
        assert_eq!(table.layout_mode(), TableLayoutMode::HorizontalScroll);

        // Plain vertical wheel over a wide table passes through so the parent note scrolls.
        assert_eq!(
            classify_horizontal_wheel(0.0, -72.0, false, 240.0),
            HorizontalWheelAction::PassThrough
        );
        // Shift + wheel scrolls the table horizontally instead of scrolling the note.
        assert_eq!(
            classify_horizontal_wheel(-72.0, 0.0, true, 240.0),
            HorizontalWheelAction::ConsumeNativeHorizontal
        );
        assert_eq!(
            classify_horizontal_wheel(0.0, -72.0, true, 240.0),
            HorizontalWheelAction::ApplyHorizontalDelta(-72.0)
        );
        // Edge fade reflects overflow on right initially, both in middle, left at end.
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 240.0),
            HorizontalFadeState {
                show_left: false,
                show_right: true
            }
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(-120.0, 240.0),
            HorizontalFadeState {
                show_left: true,
                show_right: true
            }
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(-240.0, 240.0),
            HorizontalFadeState {
                show_left: true,
                show_right: false
            }
        );
    }

    #[test]
    fn table_cell_multiline_br_roundtrip_and_rendering() {
        let raw = "Line 1<br>Line 2<BR />**Bold**";
        let editable = table_cell_source_to_edit_text(raw);
        assert_eq!(editable, "Line 1\nLine 2\n**Bold**");

        let serialized = table_cell_edit_text_to_source("Line 1\nLine 2 | pipe\n**Bold**");
        assert_eq!(serialized, "Line 1<br>Line 2 \\| pipe<br>**Bold**");

        let (plain, runs) = parse_table_cell_inline_runs("First<br>**Second**");
        assert_eq!(plain, "First\nSecond");
        assert_eq!(runs, vec![(6..12, TableInlineStyle::Bold)]);
    }
}
