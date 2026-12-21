//! Complete keyboard shortcut, typing QoL, delimiter pairing, smart URL paste,
//! and JSON/HTML formatting engine for Markdown and code files.
//!
//! Pure, deterministic text-transform primitives operate on UTF-8 byte ranges so
//! they can be invoked directly from GPUI action handlers, keystroke filters,
//! context menu items, and unit tests.

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// Result of an atomic text transformation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEditResult {
    pub new_text: String,
    pub new_selection: Range<usize>,
    pub isolate_history: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinePrefixKind {
    Ordered,
    Unordered,
    Blockquote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DelimiterEdit {
    pub from: usize,
    pub to: usize,
    pub insert: String,
    pub cursor: usize,
    pub overtype: bool,
}

static LIST_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)([-*+]|\d+\.)\s").unwrap());
static TASK_LIST_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?:[ \t]|$)").unwrap());
static TASK_LINE_ENTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([ \t]*)([-*+])([ \t]+)\[([ xX])\](?:([ \t]+)(.*)|([ \t]*))$").unwrap()
});
static ORDERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)(\d+\.\s)").unwrap());
static UNORDERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)([-*+]\s)").unwrap());
static BLOCKQUOTE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)(>\s?)").unwrap());
static HEADING_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#{1,6}(?:[ \t]+|$)").unwrap());
static FENCE_OPEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([ \t]{0,3})(`{3,}|~{3,})([^\r\n]*)\r?$").unwrap());
static FENCE_CLOSE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]{0,3}(`{3,}|~{3,})[ \t]*\r?$").unwrap());

/// Return `(line_start, line_end)` byte bounds (excluding `\n`) for the line containing `pos`.
pub fn line_bounds_at(text: &str, pos: usize) -> (usize, usize) {
    let clamped = clamp_char_boundary(text, pos);
    let start = text[..clamped].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = text[clamped..]
        .find('\n')
        .map(|i| clamped + i)
        .unwrap_or(text.len());
    (start, end)
}

/// Return 0-based line spans `(start, end)` for the entire document.
pub fn all_line_bounds(text: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if ch == '\n' {
            result.push((start, idx));
            start = idx + 1;
        }
    }
    result.push((start, text.len()));
    result
}

pub fn clamp_char_boundary(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

/// Return inclusive 0-based line indices covered by `selection`.
/// Matches CodeMirror's `lineNumbersInSelection`: if a non-empty selection ends
/// right at the start of the next line, exclude that trailing line.
pub fn selected_line_indices(
    text: &str,
    sel: &Range<usize>,
) -> (usize, usize, Vec<(usize, usize)>) {
    let lines = all_line_bounds(text);
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));

    let from_line = lines
        .iter()
        .position(|&(s, e)| from >= s && from <= e)
        .unwrap_or(0);
    let mut to_line = lines
        .iter()
        .position(|&(s, e)| to >= s && to <= e)
        .unwrap_or(lines.len().saturating_sub(1));
    if to > from && to_line > from_line && to == lines[to_line].0 {
        to_line -= 1;
    }
    (from_line, to_line.max(from_line), lines)
}

pub fn is_list_line(line: &str) -> bool {
    LIST_LINE_RE.is_match(line)
}

pub fn is_task_list_line(line: &str) -> bool {
    TASK_LIST_LINE_RE.is_match(line)
}

/// Validates an `http://` or `https://` URL with non-empty host and no whitespace.
pub fn is_http_url(text: &str) -> bool {
    let trimmed = text;
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_no_port = if host.starts_with('[') {
        host.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or("")
    };
    !host_no_port.is_empty()
}

/// Fenced code block line ranges `(open_line_idx, close_line_idx, closed)`.
pub fn scan_fenced_code_blocks(text: &str) -> Vec<(usize, usize, bool)> {
    let lines = all_line_bounds(text);
    let mut blocks = Vec::new();
    let mut open: Option<(usize, char, usize)> = None;

    for (idx, &(s, e)) in lines.iter().enumerate() {
        let line = &text[s..e];
        if let Some((start_idx, ch, len)) = open {
            if let Some(cap) = FENCE_CLOSE_RE.captures(line) {
                let marker = &cap[1];
                if marker.starts_with(ch) && marker.len() >= len {
                    blocks.push((start_idx, idx, true));
                    open = None;
                }
            }
        } else if let Some(cap) = FENCE_OPEN_RE.captures(line) {
            let fence = &cap[2];
            let info = &cap[3];
            let ch = fence.chars().next().unwrap_or('`');
            if !(ch == '`' && info.contains('`')) {
                open = Some((idx, ch, fence.len()));
            }
        }
    }
    if let Some((start_idx, _, _)) = open {
        blocks.push((start_idx, lines.len().saturating_sub(1), false));
    }
    blocks
}

/// Returns true if `pos` is inside any fenced code block (including fence lines).
pub fn is_inside_fenced_code(text: &str, pos: usize) -> bool {
    let lines = all_line_bounds(text);
    let pos = clamp_char_boundary(text, pos);
    let line_idx = lines
        .iter()
        .position(|&(s, e)| pos >= s && pos <= e)
        .unwrap_or(0);
    scan_fenced_code_blocks(text)
        .iter()
        .any(|&(open_idx, close_idx, _)| line_idx >= open_idx && line_idx <= close_idx)
}

/// Returns true if `sel` lies strictly inside the body lines of a closed fenced code block
/// (i.e. NOT on the opening or closing fence lines).
pub fn in_fenced_code_body(text: &str, sel: &Range<usize>) -> bool {
    let (from_line, to_line, _) = selected_line_indices(text, sel);
    scan_fenced_code_blocks(text)
        .iter()
        .any(|&(open_idx, close_idx, closed)| {
            from_line > open_idx
                && (if closed {
                    to_line < close_idx
                } else {
                    to_line <= close_idx
                })
        })
}

/// Returns true if `pos` sits inside an inline code span on the current line.
pub fn is_inside_inline_code(text: &str, pos: usize) -> bool {
    let pos = clamp_char_boundary(text, pos);
    let (line_start, line_end) = line_bounds_at(text, pos);
    let line = &text[line_start..line_end];
    let rel = pos - line_start;
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut open_ticks = 0usize;
    let mut open_start = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && open_ticks == 0 {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let len = i - start;
            if open_ticks == 0 {
                open_ticks = len;
                open_start = start;
            } else if open_ticks == len {
                if rel >= open_start && rel <= i {
                    return true;
                }
                open_ticks = 0;
            }
            continue;
        }
        i += 1;
    }
    false
}

/// Returns true if `pos` sits inside a fenced code block, 4-space indented code block, or inline code span.
pub fn is_inside_markdown_code(text: &str, pos: usize) -> bool {
    if is_inside_fenced_code(text, pos) || is_inside_inline_code(text, pos) {
        return true;
    }
    let (line_start, line_end) = line_bounds_at(text, pos);
    let line = &text[line_start..line_end];
    (line.starts_with("    ") || line.starts_with('\t')) && !is_list_line(line)
}

// ---------------------------------------------------------------------------
// Inline formatting wrap / unwrap (`Mod-B`, `Mod-I`, `Mod-E`, `Mod-Shift-S`)
// ---------------------------------------------------------------------------

fn count_marker_backward(text: &str, pos: usize, marker: &str) -> usize {
    let mut count = 0;
    let mut cursor = pos;
    while cursor >= marker.len() && &text[cursor - marker.len()..cursor] == marker {
        count += 1;
        cursor -= marker.len();
    }
    count
}

fn count_marker_forward(text: &str, pos: usize, marker: &str) -> usize {
    let mut count = 0;
    let mut cursor = pos;
    while cursor + marker.len() <= text.len() && &text[cursor..cursor + marker.len()] == marker {
        count += 1;
        cursor += marker.len();
    }
    count
}

fn count_str_leading(s: &str, marker: &str) -> usize {
    let mut count = 0;
    let mut rest = s;
    while let Some(next) = rest.strip_prefix(marker) {
        count += 1;
        rest = next;
    }
    count
}

fn count_str_trailing(s: &str, marker: &str) -> usize {
    let mut count = 0;
    let mut rest = s;
    while let Some(next) = rest.strip_suffix(marker) {
        count += 1;
        rest = next;
    }
    count
}

fn is_wrapped_by(
    text: &str,
    from: usize,
    to: usize,
    open: &str,
    close: &str,
    single_char: bool,
) -> bool {
    if from < open.len() || to + close.len() > text.len() {
        return false;
    }
    if &text[from - open.len()..from] != open || &text[to..to + close.len()] != close {
        return false;
    }
    if single_char {
        let open_run = count_marker_backward(text, from, open);
        let close_run = count_marker_forward(text, to, close);
        if open_run.is_multiple_of(2) || close_run.is_multiple_of(2) {
            return false;
        }
    }
    true
}

fn is_selection_self_wrapped(selected: &str, open: &str, close: &str, single_char: bool) -> bool {
    if selected.len() <= open.len() + close.len() {
        return false;
    }
    if !selected.starts_with(open) || !selected.ends_with(close) {
        return false;
    }
    if single_char {
        let leading = count_str_leading(selected, open);
        let trailing = count_str_trailing(selected, close);
        if leading.is_multiple_of(2) || trailing.is_multiple_of(2) {
            return false;
        }
    }
    true
}

fn apply_single_replace(text: &str, from: usize, to: usize, insert: &str) -> String {
    let mut out = String::with_capacity(text.len() - (to - from) + insert.len());
    out.push_str(&text[..from]);
    out.push_str(insert);
    out.push_str(&text[to..]);
    out
}

fn trim_horizontal_ws(s: &str) -> (usize, usize) {
    if s.trim().is_empty() {
        return (0, 0);
    }
    let leading = s.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    let trailing = s
        .bytes()
        .rev()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    (leading, trailing)
}

/// Exact parity with `buildToggleWrapSpec` in `formatting-utils.ts`.
pub fn toggle_wrap(
    text: &str,
    sel: Range<usize>,
    open: &str,
    close: &str,
    single_char: bool,
) -> Option<TextEditResult> {
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));

    if from == to {
        // Empty pair check
        if from >= open.len()
            && from + close.len() <= text.len()
            && &text[from - open.len()..from] == open
            && &text[from..from + close.len()] == close
        {
            let new_text = apply_single_replace(text, from - open.len(), from + close.len(), "");
            let caret = from - open.len();
            return Some(TextEditResult {
                new_text,
                new_selection: caret..caret,
                isolate_history: false,
            });
        }
        let pair = format!("{open}{close}");
        let new_text = apply_single_replace(text, from, from, &pair);
        let caret = from + open.len();
        return Some(TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        });
    }

    if is_wrapped_by(text, from, to, open, close, single_char) {
        let inner = &text[from..to];
        let new_text = apply_single_replace(text, from - open.len(), to + close.len(), inner);
        return Some(TextEditResult {
            new_text,
            new_selection: (from - open.len())..(to - open.len()),
            isolate_history: false,
        });
    }

    let raw_selected = &text[from..to];
    if is_selection_self_wrapped(raw_selected, open, close, single_char) {
        let inner = &raw_selected[open.len()..raw_selected.len() - close.len()];
        let new_text = apply_single_replace(text, from, to, inner);
        return Some(TextEditResult {
            new_text,
            new_selection: from..(from + inner.len()),
            isolate_history: false,
        });
    }

    let (leading, trailing) = trim_horizontal_ws(raw_selected);
    let inner_from = from + leading;
    let inner_to = to - trailing;
    let inner = &text[inner_from..inner_to];

    if inner_from != from || inner_to != to {
        if is_wrapped_by(text, inner_from, inner_to, open, close, single_char) {
            let new_text =
                apply_single_replace(text, inner_from - open.len(), inner_to + close.len(), inner);
            return Some(TextEditResult {
                new_text,
                new_selection: (inner_from - open.len())..(inner_to - open.len()),
                isolate_history: false,
            });
        }
        if is_selection_self_wrapped(inner, open, close, single_char) {
            let stripped = &inner[open.len()..inner.len() - close.len()];
            let new_text = apply_single_replace(text, inner_from, inner_to, stripped);
            return Some(TextEditResult {
                new_text,
                new_selection: inner_from..(inner_from + stripped.len()),
                isolate_history: false,
            });
        }
    }

    let wrapped = format!("{open}{inner}{close}");
    let new_text = apply_single_replace(text, inner_from, inner_to, &wrapped);
    let sel_start = inner_from + open.len();
    Some(TextEditResult {
        new_text,
        new_selection: sel_start..(sel_start + inner.len()),
        isolate_history: false,
    })
}

/// Exact parity with `buildInsertLinkSpec` (`Mod-K`).
pub fn insert_markdown_link(text: &str, sel: Range<usize>) -> TextEditResult {
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    if from == to {
        let new_text = apply_single_replace(text, from, from, "[]()");
        let caret = from + 1;
        return TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        };
    }

    let raw = &text[from..to];
    let (leading, trailing) = trim_horizontal_ws(raw);
    let inner_from = from + leading;
    let inner_to = to - trailing;
    let inner = &text[inner_from..inner_to];

    if is_http_url(inner) {
        let inserted = format!("[]({inner})");
        let new_text = apply_single_replace(text, inner_from, inner_to, &inserted);
        let caret = inner_from + 1;
        TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        }
    } else {
        let inserted = format!("[{inner}]()");
        let new_text = apply_single_replace(text, inner_from, inner_to, &inserted);
        let caret = inner_from + 1 + inner.len() + 2;
        TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        }
    }
}

/// Apply ordered non-overlapping edits `[(from, to, replacement)]` and map `sel` forward.
fn apply_multi_edits(
    text: &str,
    sel: &Range<usize>,
    edits: &[(usize, usize, String)],
    isolate_history: bool,
) -> Option<TextEditResult> {
    if edits.is_empty() {
        return None;
    }
    let mut new_text = String::with_capacity(text.len() + 32);
    let mut last = 0usize;
    for (from, to, insert) in edits {
        new_text.push_str(&text[last..*from]);
        new_text.push_str(insert);
        last = *to;
    }
    new_text.push_str(&text[last..]);

    let map_pos = |pos: usize| -> usize {
        let mut delta: isize = 0;
        for (from, to, insert) in edits {
            if pos < *from {
                break;
            } else if pos <= *to {
                return ((*from as isize) + delta + (insert.len() as isize)).max(0) as usize;
            } else {
                delta += insert.len() as isize - (*to - *from) as isize;
            }
        }
        ((pos as isize) + delta).max(0) as usize
    };

    let new_start = map_pos(clamp_char_boundary(text, sel.start)).min(new_text.len());
    let new_end = map_pos(clamp_char_boundary(text, sel.end)).min(new_text.len());

    Some(TextEditResult {
        new_text,
        new_selection: new_start..new_end,
        isolate_history,
    })
}

/// Exact parity with `buildToggleHeadingSpec` (`Mod-0`..`Mod-6`).
pub fn toggle_heading_level(text: &str, sel: Range<usize>, level: u8) -> Option<TextEditResult> {
    let level = level.min(6);
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    let target_prefix = if level > 0 {
        format!("{} ", "#".repeat(level as usize))
    } else {
        String::new()
    };

    let all_match_target = level > 0
        && (from_line..=to_line).all(|idx| {
            let (s, e) = lines[idx];
            let line = &text[s..e];
            HEADING_PREFIX_RE.find(line).is_some_and(|m| {
                m.as_str().bytes().take_while(|&b| b == b'#').count() == level as usize
            })
        });

    let mut edits = Vec::new();
    for &(s, e) in &lines[from_line..=to_line] {
        let line = &text[s..e];
        let existing = HEADING_PREFIX_RE
            .find(line)
            .map(|m| m.as_str())
            .unwrap_or("");
        if level == 0 || all_match_target {
            if !existing.is_empty() {
                edits.push((s, s + existing.len(), String::new()));
            }
        } else if existing != target_prefix {
            edits.push((s, s + existing.len(), target_prefix.clone()));
        }
    }
    apply_multi_edits(text, &sel, &edits, false)
}

/// Exact parity with `buildToggleTaskListSpec` (`Mod-Enter`).
pub fn toggle_task_list(text: &str, sel: Range<usize>) -> Option<TextEditResult> {
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    let single_line = from_line == to_line;
    let active_indices: Vec<usize> = (from_line..=to_line)
        .filter(|&idx| {
            let (s, e) = lines[idx];
            single_line || !text[s..e].trim().is_empty()
        })
        .collect();
    if active_indices.is_empty() {
        return None;
    }

    let all_tasks = active_indices
        .iter()
        .all(|&idx| TASK_LIST_LINE_RE.is_match(&text[lines[idx].0..lines[idx].1]));
    let all_checked = all_tasks
        && active_indices.iter().all(|&idx| {
            TASK_LIST_LINE_RE
                .captures(&text[lines[idx].0..lines[idx].1])
                .is_some_and(|cap| cap[4].eq_ignore_ascii_case("x"))
        });

    let mut edits = Vec::new();
    for idx in active_indices {
        let (s, e) = lines[idx];
        let line = &text[s..e];
        if all_tasks {
            if let Some(cap) = TASK_LIST_LINE_RE.captures(line) {
                let bracket_idx = cap[1].len() + cap[2].len() + cap[3].len() + 1;
                let next_mark = if all_checked { " " } else { "x" };
                if &cap[4] != next_mark {
                    edits.push((s + bracket_idx, s + bracket_idx + 1, next_mark.to_string()));
                }
            }
            continue;
        }
        if TASK_LIST_LINE_RE.is_match(line) {
            continue;
        }
        if let Some(cap) = UNORDERED_PREFIX_RE.captures(line) {
            let insert_at = s + cap[1].len() + cap[2].len();
            edits.push((insert_at, insert_at, "[ ] ".to_string()));
            continue;
        }
        if let Some(cap) = ORDERED_PREFIX_RE.captures(line) {
            edits.push((
                s + cap[1].len(),
                s + cap[1].len() + cap[2].len(),
                "- [ ] ".to_string(),
            ));
            continue;
        }
        let indent = line
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        edits.push((s + indent, s + indent, "- [ ] ".to_string()));
    }

    apply_multi_edits(text, &sel, &edits, false)
}

/// Exact parity with `buildLinePrefixSpec` (`Mod-Shift-7`, `Mod-Shift-8`, `Mod-Shift->`).
pub fn toggle_line_prefix(
    text: &str,
    sel: Range<usize>,
    kind: LinePrefixKind,
) -> Option<TextEditResult> {
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    let regex: &Regex = match kind {
        LinePrefixKind::Ordered => &ORDERED_PREFIX_RE,
        LinePrefixKind::Unordered => &UNORDERED_PREFIX_RE,
        LinePrefixKind::Blockquote => &BLOCKQUOTE_PREFIX_RE,
    };

    let all_have =
        (from_line..=to_line).all(|idx| regex.is_match(&text[lines[idx].0..lines[idx].1]));
    let mut edits = Vec::new();
    let mut ordered_number = 1usize;

    for &(s, e) in &lines[from_line..=to_line] {
        let line = &text[s..e];
        if all_have {
            if let Some(cap) = regex.captures(line) {
                edits.push((
                    s + cap[1].len(),
                    s + cap[1].len() + cap[2].len(),
                    String::new(),
                ));
            }
            continue;
        }
        match kind {
            LinePrefixKind::Ordered => {
                let next_prefix = format!("{ordered_number}. ");
                ordered_number += 1;
                if let Some(cap) = regex.captures(line) {
                    if cap[2] != next_prefix {
                        edits.push((
                            s + cap[1].len(),
                            s + cap[1].len() + cap[2].len(),
                            next_prefix,
                        ));
                    }
                } else if let Some(cap) = UNORDERED_PREFIX_RE.captures(line) {
                    edits.push((
                        s + cap[1].len(),
                        s + cap[1].len() + cap[2].len(),
                        next_prefix,
                    ));
                } else {
                    let indent = line
                        .bytes()
                        .take_while(|&b| b == b' ' || b == b'\t')
                        .count();
                    edits.push((s + indent, s + indent, next_prefix));
                }
            }
            LinePrefixKind::Unordered => {
                if !regex.is_match(line) {
                    if let Some(cap) = ORDERED_PREFIX_RE.captures(line) {
                        edits.push((
                            s + cap[1].len(),
                            s + cap[1].len() + cap[2].len(),
                            "- ".to_string(),
                        ));
                    } else {
                        let indent = line
                            .bytes()
                            .take_while(|&b| b == b' ' || b == b'\t')
                            .count();
                        edits.push((s + indent, s + indent, "- ".to_string()));
                    }
                }
            }
            LinePrefixKind::Blockquote => {
                if !regex.is_match(line) {
                    edits.push((s, s, "> ".to_string()));
                }
            }
        }
    }

    apply_multi_edits(text, &sel, &edits, false)
}

/// Exact parity with `buildToggleCodeBlockSpec` (`Mod-`` ` ``).
pub fn toggle_code_block(text: &str, sel: Range<usize>) -> TextEditResult {
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    let (sel_start_line, sel_end_line, lines) = selected_line_indices(text, &(from..to));

    let fence_lines: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(idx, &(s, e))| text[s..e].trim_start().starts_with("```").then_some(idx))
        .collect();

    let mut best: Option<(usize, usize)> = None;
    for pair in fence_lines.windows(2) {
        let open_idx = pair[0];
        let close_idx = pair[1];
        if sel_start_line >= open_idx
            && sel_end_line <= close_idx
            && best.is_none_or(|(bo, bc)| (close_idx - open_idx) < (bc - bo))
        {
            best = Some((open_idx, close_idx));
        }
    }

    if let Some((open_idx, close_idx)) = best {
        let block_from = lines[open_idx].0;
        let block_to = lines[close_idx].1;
        let mut inner_from = (lines[open_idx].1 + 1).min(text.len());
        let mut inner_to = lines[close_idx].0;
        while inner_from < inner_to && text.as_bytes()[inner_from] == b'\n' {
            inner_from += 1;
        }
        while inner_to > inner_from && text.as_bytes()[inner_to - 1] == b'\n' {
            inner_to -= 1;
        }
        let inner = if inner_from <= inner_to {
            &text[inner_from..inner_to]
        } else {
            ""
        };
        let new_text = apply_single_replace(text, block_from, block_to, inner);
        return TextEditResult {
            new_text,
            new_selection: block_from..(block_from + inner.len()),
            isolate_history: false,
        };
    }

    if from == to {
        let insert = "```\n\n```";
        let new_text = apply_single_replace(text, from, from, insert);
        let caret = from + 4;
        return TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        };
    }

    let selected = &text[from..to];
    let insert = format!("```\n{selected}\n```");
    let new_text = apply_single_replace(text, from, to, &insert);
    TextEditResult {
        new_text,
        new_selection: (from + 4)..(from + 4 + selected.len()),
        isolate_history: false,
    }
}

// ---------------------------------------------------------------------------
// Indentation (`Tab` / `Shift-Tab`) & Line Move / Duplicate
// ---------------------------------------------------------------------------

fn outdent_length(line: &str) -> usize {
    if line.starts_with("  ") {
        2
    } else if line.starts_with('\t') || line.starts_with(' ') {
        1
    } else {
        0
    }
}

/// Exact parity with `buildListIndentSpec`.
pub fn indent_list_item(text: &str, sel: Range<usize>, delta: i8) -> Option<TextEditResult> {
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    let mut target_lines = Vec::new();
    if from_line == to_line {
        let (s, e) = lines[from_line];
        if !is_list_line(&text[s..e]) {
            return None;
        }
        target_lines.push((s, e));
    } else {
        for &(s, e) in &lines[from_line..=to_line] {
            if text[s..e].trim().is_empty() {
                continue;
            }
            if !is_list_line(&text[s..e]) {
                return None;
            }
            target_lines.push((s, e));
        }
        if target_lines.is_empty() {
            return None;
        }
    }

    let mut edits = Vec::new();
    for (s, e) in target_lines {
        if delta > 0 {
            edits.push((s, s, "  ".to_string()));
        } else {
            let remove = outdent_length(&text[s..e]);
            if remove > 0 {
                edits.push((s, s + remove, String::new()));
            }
        }
    }
    apply_multi_edits(text, &sel, &edits, false)
}

/// Exact parity with `buildCodeIndentSpec`.
pub fn indent_code_selection(text: &str, sel: Range<usize>, delta: i8) -> Option<TextEditResult> {
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    if delta > 0 && from == to {
        let new_text = apply_single_replace(text, from, from, "  ");
        let caret = from + 2;
        return Some(TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: false,
        });
    }

    let (from_line, to_line, lines) = selected_line_indices(text, &(from..to));
    let mut edits = Vec::new();
    for &(s, e) in &lines[from_line..=to_line] {
        if delta > 0 {
            edits.push((s, s, "  ".to_string()));
        } else {
            let remove = outdent_length(&text[s..e]);
            if remove > 0 {
                edits.push((s, s + remove, String::new()));
            }
        }
    }
    apply_multi_edits(text, &(from..to), &edits, false)
}

/// `Alt+Up` / `Alt+Down`: move selected lines up or down by one line.
pub fn move_lines(text: &str, sel: Range<usize>, up: bool) -> Option<TextEditResult> {
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    if up && from_line == 0 {
        return None;
    }
    if !up && to_line + 1 >= lines.len() {
        return None;
    }

    let from = clamp_char_boundary(text, sel.start);
    let to = clamp_char_boundary(text, sel.end);

    if up {
        let prev = lines[from_line - 1];
        let block_start = lines[from_line].0;
        let block_end = lines[to_line].1;
        let prev_text = &text[prev.0..prev.1];
        let block_text = &text[block_start..block_end];
        let replacement = format!("{block_text}\n{prev_text}");
        let new_text = apply_single_replace(text, prev.0, block_end, &replacement);
        let shift = prev_text.len() + 1;
        Some(TextEditResult {
            new_text,
            new_selection: (from.saturating_sub(shift))..(to.saturating_sub(shift)),
            isolate_history: true,
        })
    } else {
        let next = lines[to_line + 1];
        let block_start = lines[from_line].0;
        let block_end = lines[to_line].1;
        let block_text = &text[block_start..block_end];
        let next_text = &text[next.0..next.1];
        let replacement = format!("{next_text}\n{block_text}");
        let new_text = apply_single_replace(text, block_start, next.1, &replacement);
        let shift = next_text.len() + 1;
        Some(TextEditResult {
            new_text,
            new_selection: (from + shift)..(to + shift),
            isolate_history: true,
        })
    }
}

/// `Shift+Alt+Up` / `Shift+Alt+Down`: duplicate selected lines above or below.
pub fn duplicate_lines(text: &str, sel: Range<usize>, up: bool) -> Option<TextEditResult> {
    let (from_line, to_line, lines) = selected_line_indices(text, &sel);
    let block_start = lines[from_line].0;
    let block_end = lines[to_line].1;
    let block_text = &text[block_start..block_end];
    let replacement = format!("{block_text}\n{block_text}");
    let new_text = apply_single_replace(text, block_start, block_end, &replacement);
    let from = clamp_char_boundary(text, sel.start);
    let to = clamp_char_boundary(text, sel.end);
    let shift = if up { 0 } else { block_text.len() + 1 };
    Some(TextEditResult {
        new_text,
        new_selection: (from + shift)..(to + shift),
        isolate_history: true,
    })
}

// ---------------------------------------------------------------------------
// Smart `Enter` & `Shift-Enter` Pipeline
// ---------------------------------------------------------------------------

/// Auto-close unclosed ```` ``` ```` or `~~~` opening fence on Enter.
pub fn auto_close_fenced_code_on_enter(text: &str, sel: &Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end {
        return None;
    }
    let head = clamp_char_boundary(text, sel.start);
    let (line_start, line_end) = line_bounds_at(text, head);
    if head != line_end {
        return None;
    }
    let line = &text[line_start..line_end];
    let cap = FENCE_OPEN_RE.captures(line)?;
    let indent = &cap[1];
    let fence = &cap[2];
    let info = &cap[3];
    let fence_char = fence.chars().next()?;
    if fence_char == '`' && info.contains('`') {
        return None;
    }

    let lines = all_line_bounds(text);
    let line_idx = lines.iter().position(|&(s, _)| s == line_start)?;

    // Ensure no outer fence is open before this line.
    let mut open_fence: Option<(char, usize)> = None;
    for &(s, e) in &lines[..line_idx] {
        let t = &text[s..e];
        if let Some((och, olen)) = open_fence {
            if let Some(c) = FENCE_CLOSE_RE.captures(t)
                && c[1].starts_with(och)
                && c[1].len() >= olen
            {
                open_fence = None;
            }
        } else if let Some(o) = FENCE_OPEN_RE.captures(t) {
            let och = o[2].chars().next().unwrap_or('`');
            if !(och == '`' && o[3].contains('`')) {
                open_fence = Some((och, o[2].len()));
            }
        }
    }
    if open_fence.is_some() {
        return None;
    }

    // Ensure no matching closing fence already exists below before any new info-tagged fence.
    for &(s, e) in &lines[line_idx + 1..] {
        let t = &text[s..e];
        if let Some(c) = FENCE_CLOSE_RE.captures(t)
            && c[1].starts_with(fence_char)
            && c[1].len() >= fence.len()
        {
            return None;
        }
        if let Some(later) = FENCE_OPEN_RE.captures(t) {
            let lch = later[2].chars().next().unwrap_or('`');
            if !later[3].trim().is_empty() && !(lch == '`' && later[3].contains('`')) {
                break;
            }
        }
    }

    let insert = format!("\n{indent}\n{indent}{fence}");
    let new_text = apply_single_replace(text, head, head, &insert);
    let caret = head + 1 + indent.len();
    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

/// Continue or exit a task list item on `Enter`.
pub fn continue_task_list_on_enter(text: &str, sel: &Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end {
        return None;
    }
    let head = clamp_char_boundary(text, sel.start);
    if is_inside_fenced_code(text, head) {
        return None;
    }
    let (line_start, line_end) = line_bounds_at(text, head);
    let line = &text[line_start..line_end];
    let cap = TASK_LINE_ENTER_RE.captures(line)?;
    let indent = &cap[1];
    let bullet = &cap[2];
    let space_after_bullet = &cap[3];
    let space_after_box = cap.get(5).map(|m| m.as_str()).unwrap_or("");
    let rest = cap.get(6).map(|m| m.as_str()).unwrap_or("");

    let checkbox_end = line_start + indent.len() + bullet.len() + space_after_bullet.len() + 3;
    let content_start = checkbox_end + space_after_box.len();

    if rest.trim().is_empty() {
        if head < checkbox_end {
            return None;
        }
        let new_text = apply_single_replace(text, line_start, line_end, "");
        return Some(TextEditResult {
            new_text,
            new_selection: line_start..line_start,
            isolate_history: true,
        });
    }

    if head < content_start {
        return None;
    }

    let mut cut_from = head;
    if text[head..line_end].trim().is_empty() {
        let before_cursor = &text[content_start..head];
        let trailing_spaces = before_cursor
            .bytes()
            .rev()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        cut_from = head - trailing_spaces;
    }

    let insert = format!("\n{indent}{bullet}{space_after_bullet}[ ] ");
    let new_text = apply_single_replace(text, cut_from, head, &insert);
    let caret = cut_from + insert.len();
    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

/// Continue or exit a bullet list, ordered list, or blockquote on `Enter`.
pub fn continue_markdown_markup_on_enter(text: &str, sel: &Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end {
        return None;
    }
    let head = clamp_char_boundary(text, sel.start);
    if is_inside_fenced_code(text, head) {
        return None;
    }
    let (line_start, line_end) = line_bounds_at(text, head);
    let line = &text[line_start..line_end];

    if let Some(cap) = UNORDERED_PREFIX_RE.captures(line) {
        let prefix_end = line_start + cap[1].len() + cap[2].len();
        if head < prefix_end {
            return None;
        }
        if line[cap[1].len() + cap[2].len()..].trim().is_empty() {
            let new_text = apply_single_replace(text, line_start, line_end, "");
            return Some(TextEditResult {
                new_text,
                new_selection: line_start..line_start,
                isolate_history: true,
            });
        }
        let mut cut_from = head;
        if text[head..line_end].trim().is_empty() {
            let trailing = text[prefix_end..head]
                .bytes()
                .rev()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
            cut_from = head - trailing;
        }
        let insert = format!("\n{}{}", &cap[1], &cap[2]);
        let new_text = apply_single_replace(text, cut_from, head, &insert);
        let caret = cut_from + insert.len();
        return Some(TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: true,
        });
    }

    if let Some(cap) = ORDERED_PREFIX_RE.captures(line) {
        let prefix_end = line_start + cap[1].len() + cap[2].len();
        if head < prefix_end {
            return None;
        }
        if line[cap[1].len() + cap[2].len()..].trim().is_empty() {
            let new_text = apply_single_replace(text, line_start, line_end, "");
            return Some(TextEditResult {
                new_text,
                new_selection: line_start..line_start,
                isolate_history: true,
            });
        }
        let num: usize = cap[2].trim_end().trim_end_matches('.').parse().unwrap_or(1);
        let mut cut_from = head;
        if text[head..line_end].trim().is_empty() {
            let trailing = text[prefix_end..head]
                .bytes()
                .rev()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
            cut_from = head - trailing;
        }
        let insert = format!("\n{}{}. ", &cap[1], num + 1);
        let new_text = apply_single_replace(text, cut_from, head, &insert);
        let caret = cut_from + insert.len();
        return Some(TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: true,
        });
    }

    if let Some(cap) = BLOCKQUOTE_PREFIX_RE.captures(line) {
        let prefix_end = line_start + cap[1].len() + cap[2].len();
        if head < prefix_end {
            return None;
        }
        if line[cap[1].len() + cap[2].len()..].trim().is_empty() {
            let new_text = apply_single_replace(text, line_start, line_end, "");
            return Some(TextEditResult {
                new_text,
                new_selection: line_start..line_start,
                isolate_history: true,
            });
        }
        let next_prefix = if cap[2].ends_with('>') {
            format!("{}{} ", &cap[1], &cap[2])
        } else {
            format!("{}{}", &cap[1], &cap[2])
        };
        let insert = format!("\n{next_prefix}");
        let new_text = apply_single_replace(text, head, head, &insert);
        let caret = head + insert.len();
        return Some(TextEditResult {
            new_text,
            new_selection: caret..caret,
            isolate_history: true,
        });
    }

    None
}

/// Complete smart `Enter` chain:
/// 1. Auto-close unclosed fenced code block
/// 2. Write-mode terminal inline draft commit / empty emphasis removal (DEC-002)
/// 3. Task list continuation / empty exit
/// 4. Bullet / ordered / blockquote continuation / empty exit
pub fn handle_smart_enter(
    text: &str,
    sel: Range<usize>,
    is_write_mode: bool,
    read_only: bool,
) -> Option<TextEditResult> {
    if read_only {
        return None;
    }
    if let Some(res) = auto_close_fenced_code_on_enter(text, &sel) {
        return Some(res);
    }
    if is_write_mode
        && let Some(prepared) =
            crate::editor::markdown::finish_inline_formatting_on_enter(text, &sel)
    {
        if let Some(next) = continue_task_list_on_enter(&prepared.new_text, &prepared.new_selection)
            .or_else(|| {
                continue_markdown_markup_on_enter(&prepared.new_text, &prepared.new_selection)
            })
        {
            return Some(next);
        }
        let pos = prepared.new_selection.start;
        let new_text = apply_single_replace(&prepared.new_text, pos, pos, "\n");
        return Some(TextEditResult {
            new_text,
            new_selection: (pos + 1)..(pos + 1),
            isolate_history: true,
        });
    }
    continue_task_list_on_enter(text, &sel)
        .or_else(|| continue_markdown_markup_on_enter(text, &sel))
}

/// Exact parity with `insertSoftContinuationNewline` (`Shift-Enter`).
pub fn insert_soft_continuation_newline(text: &str, sel: Range<usize>) -> Option<TextEditResult> {
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    if is_inside_fenced_code(text, from) {
        return None;
    }
    let (line_start, line_end) = line_bounds_at(text, from);
    let line = &text[line_start..line_end];

    static SOFT_BQ_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([ \t]*(?:>[ \t]?)+)").unwrap());
    static SOFT_TASK_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([ \t]*)([-*+][ \t]+)\[[ xX]\](?:[ \t]+|$)").unwrap());
    static SOFT_LIST_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([ \t]*)((?:[-*+]|\d+\.)[ \t]+)").unwrap());

    let continuation = if let Some(cap) = SOFT_BQ_RE.captures(line) {
        let raw = &cap[1];
        if raw.ends_with('>') {
            format!("{raw} ")
        } else {
            raw.to_string()
        }
    } else if let Some(cap) = SOFT_TASK_RE.captures(line) {
        format!("{}{}", &cap[1], " ".repeat(cap[2].len()))
    } else {
        let cap = SOFT_LIST_RE.captures(line)?;
        format!("{}{}", &cap[1], " ".repeat(cap[2].len()))
    };

    let insert = format!("\n{continuation}");
    let new_text = apply_single_replace(text, from, to, &insert);
    let caret = from + insert.len();
    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

// ---------------------------------------------------------------------------
// Markdown & Code Delimiter Pairing (`delimiter-pairs.ts` & `closeBrackets`)
// ---------------------------------------------------------------------------

fn markdown_matching_close(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '*' => Some('*'),
        '_' => Some('_'),
        '~' => Some('~'),
        '`' => Some('`'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn markdown_matching_open(close: char) -> Option<char> {
    match close {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        '*' => Some('*'),
        '_' => Some('_'),
        '~' => Some('~'),
        '`' => Some('`'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn is_close_char(ch: char) -> bool {
    markdown_matching_open(ch).is_some()
}

fn is_escaped(text: &str, pos: usize) -> bool {
    let mut slashes = 0usize;
    let bytes = text.as_bytes();
    let mut idx = pos;
    while idx > 0 && bytes[idx - 1] == b'\\' {
        slashes += 1;
        idx -= 1;
    }
    slashes % 2 == 1
}

fn has_unclosed_strong_delimiter(text: &str, to: usize, marker: char) -> bool {
    let mut open = false;
    let line_start = text[..to].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let slice = &text[line_start..to];
    let bytes = slice.as_bytes();
    let m = marker as u8;
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] != m || is_escaped(text, line_start + idx) {
            idx += 1;
            continue;
        }
        let mut end = idx + 1;
        while end < bytes.len() && bytes[end] == m && !is_escaped(text, line_start + end) {
            end += 1;
        }
        if ((end - idx) / 2) % 2 == 1 {
            open = !open;
        }
        idx = end;
    }
    open
}

fn has_unclosed_marker(text: &str, to: usize, marker: char) -> bool {
    let mut pending: isize = 0;
    let mut code_ticks = 0usize;
    let start = if marker == '`' {
        0
    } else {
        text[..to].rfind('\n').map(|i| i + 1).unwrap_or(0)
    };
    let chars: Vec<(usize, char)> = text[start..to].char_indices().collect();
    let mut idx = 0;
    while idx < chars.len() {
        let (rel, ch) = chars[idx];
        let abs = start + rel;
        if is_escaped(text, abs) {
            idx += 1;
            continue;
        }
        if marker != '`' && ch == '`' {
            let mut end = idx + 1;
            while end < chars.len() && chars[end].1 == '`' {
                end += 1;
            }
            let len = end - idx;
            if code_ticks == 0 {
                code_ticks = len;
            } else if code_ticks == len {
                code_ticks = 0;
            }
            idx = end;
            continue;
        }
        if code_ticks > 0 || ch != marker {
            idx += 1;
            continue;
        }
        let mut end = idx + 1;
        while end < chars.len() && chars[end].1 == marker {
            end += 1;
        }
        let len = (end - idx) as isize;
        let prev_ch = if idx > 0 {
            Some(chars[idx - 1].1)
        } else {
            None
        };
        let next_ch = chars.get(end).map(|c| c.1);
        let in_word = marker == '_'
            && prev_ch.is_some_and(char::is_alphanumeric)
            && next_ch.is_some_and(char::is_alphanumeric);
        let list_bullet = marker == '*'
            && len == 1
            && text[start..abs].bytes().all(|b| b == b' ' || b == b'\t')
            && next_ch.is_some_and(|c| c == ' ' || c == '\t');
        if !in_word && !list_bullet && !(marker == '`' && pending > 0 && pending != len) {
            pending = (pending - len).abs();
        }
        idx = end;
    }
    pending > 0
}

/// Pure Markdown delimiter pairing, wrapping, overtype, and empty-italic-to-bold expansion.
/// Exact parity with `getDelimiterEdit` in `delimiter-pairs.ts`.
pub fn markdown_delimiter_edit(
    text: &str,
    from: usize,
    to: usize,
    input: char,
) -> Option<DelimiterEdit> {
    if from > to || to > text.len() || !text.is_char_boundary(from) || !text.is_char_boundary(to) {
        return None;
    }
    let prev_char = text[..from].chars().next_back();
    let next_char = text[from..].chars().next();

    // Expand empty italic/strike pair `*|*`, `_|_`, `~|~` into `**|**`, `__ |__`, `~~|~~`.
    if matches!(input, '*' | '_' | '~')
        && from == to
        && prev_char == Some(input)
        && next_char == Some(input)
        && from >= input.len_utf8()
        && !has_unclosed_strong_delimiter(text, from - input.len_utf8(), input)
        && !is_escaped(text, from - input.len_utf8())
        && !is_escaped(text, from)
    {
        return Some(DelimiterEdit {
            from,
            to: from + input.len_utf8(),
            insert: input.to_string().repeat(3),
            cursor: from + input.len_utf8(),
            overtype: false,
        });
    }

    // Overtype existing closing delimiter
    if from == to && is_close_char(input) && next_char == Some(input) {
        return Some(DelimiterEdit {
            from,
            to,
            insert: String::new(),
            cursor: from + input.len_utf8(),
            overtype: true,
        });
    }

    if is_escaped(text, from) {
        return None;
    }

    let close = markdown_matching_close(input)?;

    // Apostrophe guard inside words (`don't`)
    if input == '\'' && prev_char.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }

    // WikiLink double-bracket guard: `[|]` + `[` -> `[[|]`
    if input == '[' && prev_char == Some('[') {
        return Some(DelimiterEdit {
            from,
            to,
            insert: "[".to_string(),
            cursor: from + 1,
            overtype: false,
        });
    }

    // Unclosed symmetric marker guard
    if from == to && input == close && has_unclosed_marker(text, from, input) {
        return None;
    }

    let selected = &text[from..to];
    let insert = format!("{input}{selected}{close}");
    let cursor = from + input.len_utf8() + selected.len();
    Some(DelimiterEdit {
        from,
        to,
        insert,
        cursor,
        overtype: false,
    })
}

/// Asymmetric Backspace in Markdown (`delimiter-pairs.ts`): between an empty pair,
/// deletes ONLY the opening character.
pub fn markdown_asymmetric_backspace(text: &str, sel: Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end || sel.start == 0 {
        return None;
    }
    let pos = clamp_char_boundary(text, sel.start);
    let before = text[..pos].chars().next_back()?;
    let after = text[pos..].chars().next()?;
    let expected_close = markdown_matching_close(before)?;
    if after != expected_close {
        return None;
    }
    let open_start = pos - before.len_utf8();
    let new_text = apply_single_replace(text, open_start, pos, "");
    Some(TextEditResult {
        new_text,
        new_selection: open_start..open_start,
        isolate_history: false,
    })
}

/// Asymmetric forward Delete in Markdown (`delimiter-pairs.ts`): between an empty pair,
/// deletes ONLY the closing character.
pub fn markdown_asymmetric_delete(text: &str, sel: Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end || sel.start >= text.len() {
        return None;
    }
    let pos = clamp_char_boundary(text, sel.start);
    let before = text[..pos].chars().next_back()?;
    let after = text[pos..].chars().next()?;
    let expected_open = markdown_matching_open(after)?;
    if before != expected_open {
        return None;
    }
    let new_text = apply_single_replace(text, pos, pos + after.len_utf8(), "");
    Some(TextEditResult {
        new_text,
        new_selection: pos..pos,
        isolate_history: false,
    })
}

/// Code-file bracket & quote pairing (`()`, `[]`, `{}`, `""`, `''`; NEVER `*`, `_`, `~`).
/// Wraps selections preserving inner selection, and overtypes closing brackets.
pub fn code_bracket_edit(text: &str, sel: Range<usize>, input: char) -> Option<TextEditResult> {
    let close = match input {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    };
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    let next_char = text[from..].chars().next();

    if from == to && matches!(input, ')' | ']' | '}' | '"' | '\'') && next_char == Some(input) {
        let caret = from + input.len_utf8();
        return Some(TextEditResult {
            new_text: text.to_string(),
            new_selection: caret..caret,
            isolate_history: false,
        });
    }

    let close = close?;
    if is_escaped(text, from) {
        return None;
    }
    let selected = &text[from..to];
    let insert = format!("{input}{selected}{close}");
    let new_text = apply_single_replace(text, from, to, &insert);
    let inner_start = from + input.len_utf8();
    Some(TextEditResult {
        new_text,
        new_selection: inner_start..(inner_start + selected.len()),
        isolate_history: false,
    })
}

/// Symmetric Backspace in code files: deletes BOTH characters of an empty pair `{|}` -> `""`.
pub fn code_symmetric_backspace(text: &str, sel: Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end || sel.start == 0 || sel.start >= text.len() {
        return None;
    }
    let pos = clamp_char_boundary(text, sel.start);
    let before = text[..pos].chars().next_back()?;
    let after = text[pos..].chars().next()?;
    let is_pair = matches!(
        (before, after),
        ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\'', '\'')
    );
    if !is_pair {
        return None;
    }
    let start = pos - before.len_utf8();
    let end = pos + after.len_utf8();
    let new_text = apply_single_replace(text, start, end, "");
    Some(TextEditResult {
        new_text,
        new_selection: start..start,
        isolate_history: false,
    })
}

// ---------------------------------------------------------------------------
// Smart URL Paste (`smart-paste.ts`)
// ---------------------------------------------------------------------------

/// When pasting an `http://` or `https://` URL over a single-line non-URL selection
/// in editable Markdown outside code, wraps the selection as `[inner](url)`.
pub fn smart_url_paste(
    text: &str,
    sel: Range<usize>,
    raw_clipboard: &str,
    is_markdown: bool,
    read_only: bool,
) -> Option<TextEditResult> {
    if read_only || !is_markdown {
        return None;
    }
    let from = clamp_char_boundary(text, sel.start.min(sel.end));
    let to = clamp_char_boundary(text, sel.start.max(sel.end));
    if from == to {
        return None;
    }

    let url = raw_clipboard.trim();
    if !is_http_url(url) {
        return None;
    }

    let selected = &text[from..to];
    if selected.contains('\n') || selected.contains('\r') {
        return None;
    }

    let (leading, trailing) = trim_horizontal_ws(selected);
    let inner_from = from + leading;
    let inner_to = to - trailing;
    let inner = &text[inner_from..inner_to];
    if inner.is_empty() || is_http_url(inner) || inner.contains('[') || inner.contains(']') {
        return None;
    }

    if is_inside_markdown_code(text, inner_from) || is_inside_markdown_code(text, inner_to) {
        return None;
    }

    let insert = format!("[{inner}]({url})");
    let new_text = apply_single_replace(text, inner_from, inner_to, &insert);
    let caret = inner_from + insert.len();
    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

// ---------------------------------------------------------------------------
// Document Formatting (`.json`, `.html`, `.htm` — `documentFormatting.ts`)
// ---------------------------------------------------------------------------

pub fn can_format_document(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("json")
                || ext.eq_ignore_ascii_case("html")
                || ext.eq_ignore_ascii_case("htm")
        })
}

/// Token-preserving JSON pretty-printer (matches `formatJson` in `documentFormatting.ts`).
pub fn format_json(source: &str) -> Result<String, String> {
    serde_json::from_str::<serde_json::Value>(source)
        .map_err(|err| format!("Invalid JSON: {err}"))?;
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = String::with_capacity(source.len() + 64);
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut previous = '\0';
    let chars: Vec<char> = source.chars().collect();

    for i in 0..chars.len() {
        let ch = chars[i];
        if quoted {
            output.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                quoted = false;
                previous = '"';
            }
        } else if ch == '"' {
            quoted = true;
            output.push(ch);
        } else if !ch.is_whitespace() {
            match ch {
                '{' | '[' => {
                    output.push(ch);
                    depth += 1;
                    let closing = if ch == '{' { '}' } else { ']' };
                    let mut next = i + 1;
                    while next < chars.len() && chars[next].is_whitespace() {
                        next += 1;
                    }
                    if chars.get(next).copied() != Some(closing) {
                        output.push_str(newline);
                        for _ in 0..depth {
                            output.push_str("  ");
                        }
                    }
                }
                '}' | ']' => {
                    depth = depth.saturating_sub(1);
                    if previous != '{' && previous != '[' {
                        output.push_str(newline);
                        for _ in 0..depth {
                            output.push_str("  ");
                        }
                    }
                    output.push(ch);
                }
                ',' => {
                    output.push(',');
                    output.push_str(newline);
                    for _ in 0..depth {
                        output.push_str("  ");
                    }
                }
                ':' => output.push_str(": "),
                other => output.push(other),
            }
            previous = ch;
        }
    }
    output.push_str(newline);
    Ok(output)
}

/// Lightweight 2-space HTML pretty formatter for `.html`/`.htm` files.
pub fn format_html(source: &str) -> String {
    const VOID_TAGS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = Vec::<String>::new();
    let mut depth = 0usize;
    let mut rest = source.trim();

    while !rest.is_empty() {
        if rest.starts_with('<') {
            if let Some(end) = rest.find('>') {
                let token = rest[..=end].trim();
                rest = rest[end + 1..].trim_start();
                let lower = token.to_ascii_lowercase();
                if lower.starts_with("</") {
                    depth = depth.saturating_sub(1);
                    out.push(format!("{}{token}", "  ".repeat(depth)));
                } else if lower.starts_with("<!")
                    || lower.starts_with("<?")
                    || lower.ends_with("/>")
                {
                    out.push(format!("{}{token}", "  ".repeat(depth)));
                } else {
                    let tag_name = lower
                        .trim_start_matches('<')
                        .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                        .next()
                        .unwrap_or("");
                    out.push(format!("{}{token}", "  ".repeat(depth)));
                    if !VOID_TAGS.contains(&tag_name) {
                        depth += 1;
                    }
                }
            } else {
                out.push(format!("{}{rest}", "  ".repeat(depth)));
                break;
            }
        } else {
            let next_tag = rest.find('<').unwrap_or(rest.len());
            let text_chunk = rest[..next_tag].trim();
            rest = &rest[next_tag..];
            if !text_chunk.is_empty() {
                out.push(format!("{}{text_chunk}", "  ".repeat(depth)));
            }
        }
    }

    let mut result = out.join(newline);
    result.push_str(newline);
    result
}

pub fn format_document_source(source: &str, path: &str) -> Result<String, String> {
    if !can_format_document(path) {
        return Err("Formatting is available for JSON and HTML documents.".into());
    }
    let is_json = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if is_json {
        format_json(source)
    } else {
        Ok(format_html(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_wrap_preserves_selection_trims_spaces_and_chains_bold_italic() {
        // "say |hello |now"
        let r1 = toggle_wrap("say hello now", 4..10, "**", "**", false).unwrap();
        assert_eq!(r1.new_text, "say **hello** now");
        assert_eq!(&r1.new_text[r1.new_selection.clone()], "hello");

        // Chain italic inside bold
        let r2 = toggle_wrap(&r1.new_text, r1.new_selection, "*", "*", true).unwrap();
        assert_eq!(r2.new_text, "say ***hello*** now");
        assert_eq!(&r2.new_text[r2.new_selection.clone()], "hello");

        // Toggle italic off cleanly
        let r3 = toggle_wrap(&r2.new_text, r2.new_selection, "*", "*", true).unwrap();
        assert_eq!(r3.new_text, "say **hello** now");

        // Toggle bold off cleanly
        let r4 = toggle_wrap(&r3.new_text, r3.new_selection, "**", "**", false).unwrap();
        assert_eq!(r4.new_text, "say hello now");

        // Marker-inclusive unwrap
        let r5 = toggle_wrap("**bold**", 0..8, "**", "**", false).unwrap();
        assert_eq!(r5.new_text, "bold");
        assert_eq!(r5.new_selection, 0..4);
    }

    #[test]
    fn insert_link_handles_empty_text_and_url() {
        let empty = insert_markdown_link("go ", 3..3);
        assert_eq!(empty.new_text, "go []()");
        assert_eq!(empty.new_selection, 4..4);

        let text = insert_markdown_link("see docs", 4..8);
        assert_eq!(text.new_text, "see [docs]()");
        assert_eq!(text.new_selection, 11..11);

        let url = insert_markdown_link("https://example.com", 0..19);
        assert_eq!(url.new_text, "[](https://example.com)");
        assert_eq!(url.new_selection, 1..1);
    }

    #[test]
    fn toggle_heading_levels_and_clear() {
        let r1 = toggle_heading_level("Title", 5..5, 2).unwrap();
        assert_eq!(r1.new_text, "## Title");
        let r2 = toggle_heading_level(&r1.new_text, r1.new_selection, 3).unwrap();
        assert_eq!(r2.new_text, "### Title");
        let r3 = toggle_heading_level(&r2.new_text, r2.new_selection, 3).unwrap();
        assert_eq!(r3.new_text, "Title");
        let cleared = toggle_heading_level("# One\n## Two", 0..12, 0).unwrap();
        assert_eq!(cleared.new_text, "One\nTwo");
    }

    #[test]
    fn task_list_toggle_and_enter_continuation() {
        let r1 = toggle_task_list("Plain line", 10..10).unwrap();
        assert_eq!(r1.new_text, "- [ ] Plain line");
        let r2 = toggle_task_list(&r1.new_text, r1.new_selection).unwrap();
        assert_eq!(r2.new_text, "- [x] Plain line");
        let r3 = toggle_task_list(&r2.new_text, r2.new_selection).unwrap();
        assert_eq!(r3.new_text, "- [ ] Plain line");

        let multi = toggle_task_list("- [ ] a\n- [x] b", 0..15).unwrap();
        assert_eq!(multi.new_text, "- [x] a\n- [x] b");

        let cont = continue_task_list_on_enter("- [ ] First task", &(16..16)).unwrap();
        assert_eq!(cont.new_text, "- [ ] First task\n- [ ] ");

        let exit = continue_task_list_on_enter("- [ ] ", &(6..6)).unwrap();
        assert_eq!(exit.new_text, "");
    }

    #[test]
    fn auto_closes_fenced_code_and_skips_already_closed() {
        let closed = auto_close_fenced_code_on_enter("```ts", &(5..5)).unwrap();
        assert_eq!(closed.new_text, "```ts\n\n```");
        assert_eq!(closed.new_selection, 6..6);

        let tilde = auto_close_fenced_code_on_enter("  ~~~py", &(7..7)).unwrap();
        assert_eq!(tilde.new_text, "  ~~~py\n  \n  ~~~");
        assert_eq!(tilde.new_selection, 10..10);

        assert!(auto_close_fenced_code_on_enter("```ts\nconst x = 1;\n```", &(5..5)).is_none());
        let above =
            auto_close_fenced_code_on_enter("```ts\n\n```js\nconst a = 1;\n```", &(5..5)).unwrap();
        assert_eq!(above.new_text, "```ts\n\n```\n\n```js\nconst a = 1;\n```");
    }

    #[test]
    fn soft_continuation_lists_and_blockquotes() {
        assert_eq!(
            insert_soft_continuation_newline("- item", 6..6)
                .unwrap()
                .new_text,
            "- item\n  "
        );
        assert_eq!(
            insert_soft_continuation_newline("  1. numbered", 13..13)
                .unwrap()
                .new_text,
            "  1. numbered\n     "
        );
        assert_eq!(
            insert_soft_continuation_newline("> > nested", 10..10)
                .unwrap()
                .new_text,
            "> > nested\n> > "
        );
    }

    #[test]
    fn markdown_delimiter_pairing_and_asymmetric_backspace() {
        let expand = markdown_delimiter_edit("**", 1, 1, '*').unwrap();
        assert_eq!(expand.insert, "***");
        assert_eq!(expand.cursor, 2);

        let wiki = markdown_delimiter_edit("[]", 1, 1, '[').unwrap();
        assert_eq!(wiki.insert, "[");
        assert_eq!(wiki.cursor, 2);

        assert!(markdown_delimiter_edit("dont", 3, 3, '\'').is_none());
        assert!(markdown_delimiter_edit("**bold", 6, 6, '*').is_none());

        let bs = markdown_asymmetric_backspace("()", 1..1).unwrap();
        assert_eq!(bs.new_text, ")");

        let code_bs = code_symmetric_backspace("{}", 1..1).unwrap();
        assert_eq!(code_bs.new_text, "");
        assert!(code_bracket_edit("", 0..0, '*').is_none());
    }

    #[test]
    fn smart_url_paste_wraps_and_guards_code() {
        let pasted = smart_url_paste(
            "Read the docs here",
            5..14,
            "https://example.com/guide",
            true,
            false,
        )
        .unwrap();
        assert_eq!(
            pasted.new_text,
            "Read [the docs](https://example.com/guide) here"
        );
        assert!(smart_url_paste("`code`", 1..5, "https://example.com", true, false).is_none());
        assert!(smart_url_paste("a\nb", 0..3, "https://example.com", true, false).is_none());
    }

    #[test]
    fn indent_and_line_move_duplicate_work() {
        let ind = indent_list_item("- one\n- two", 0..11, 2).unwrap();
        assert_eq!(ind.new_text, "  - one\n  - two");
        let out = indent_list_item(&ind.new_text, ind.new_selection, -2).unwrap();
        assert_eq!(out.new_text, "- one\n- two");

        let moved = move_lines("first\nsecond", 0..0, false).unwrap();
        assert_eq!(moved.new_text, "second\nfirst");
        let dup = duplicate_lines("first\nsecond", 5..5, false).unwrap();
        assert_eq!(dup.new_text, "first\nfirst\nsecond");
    }

    #[test]
    fn formats_json_preserving_numbers_and_html() {
        let json = format_document_source(r#"{"a":1.00,"b":[1,2]}"#, "demo.json").unwrap();
        assert!(json.contains("\"a\": 1.00"));
        assert!(json.contains("  \"b\": [\n    1,\n    2\n  ]"));

        let html = format_document_source("<div><p>Hello</p></div>", "page.html").unwrap();
        assert_eq!(html, "<div>\n  <p>\n    Hello\n  </p>\n</div>\n");
    }
}
