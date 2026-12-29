//! Markdown block segmentation, real-time Write-mode active syntax reveal (`DEC-001`),
//! trailing-whitespace draft projection & exit/Enter normalization (`DEC-002`),
//! outline extraction, and built-in `TextView::markdown` configuration.

use crate::editor::chart::ChartMarkdownPlugin;
use crate::editor::commands::{
    TextEditResult, all_line_bounds, clamp_char_boundary, is_inside_markdown_code, line_bounds_at,
};
use crate::editor::highlight::format_code_language_label;
use crate::editor::media_paste::{MediaEmbedSpec, parse_standalone_media_embed_line};
use crate::editor::table::{TableModel, parse_tables};
use crate::editor::wikilink::{WikiLinkStatus, preprocess_markdown_for_text_view};
use crate::shell::icons::{mix_rgb, parse_hex_rgb};
use crate::types::{OutlineHeading, ThemeTokens};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::TextDecoration;
use gpui_kit::component::text::{FrontmatterPlugin, MarkdownExtensions, TaskToggleEvent, TextView};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::{
    App, ClickEvent, FontStyle, FontWeight, HighlightStyle, Hsla, ParentElement as _, SharedString,
    StrikethroughStyle, Styled as _, UnderlineStyle, Window, div, px, rgb,
};
use regex::Regex;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

static ATX_HEADING_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#{1,6})(?:[ \t]+(.*)|[ \t]*)$").unwrap());
static FENCE_OPEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}(`{3,}|~{3,})([^\r\n]*)\r?$").unwrap());
static FENCE_CLOSE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}(`{3,}|~{3,})[ \t]*\r?$").unwrap());
static EMPTY_FORMATTING_HR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\*(?:[\t ]*\*){3,}|_(?:[\t ]*_){3,})[\t ]*\r?$").unwrap());
static DRAFT_CLOSER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\t ]+(\*\*\*|\*\*|___|__|~~|\*|_)").unwrap());
static HR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ {0,3}(?:([-*_])[ \t]*){3,}\r?$").unwrap());
static TASK_CHECKBOX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*[-*+][ \t]+(\[[ xX]\])(?:[ \t]|$|\r)").unwrap());

/// Shared, constant-revision `MarkdownExtensions` bundle reused across every `TextView::markdown`
/// frame so `gpui-base` hits its O(1) revision cache instead of reparsing Markdown and re-running
/// syntax highlighting on every scroll or hover frame.
static SHARED_MARKDOWN_EXTENSIONS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    MarkdownExtensions::default()
        .parser_revision(1)
        .frontmatter()
        .raw_html(false)
        .plugin(FrontmatterPlugin::new())
        .plugin(ChartMarkdownPlugin::new())
});

/// High-level segmented Markdown block used by `EditorMode::EditRender` (real-time live render).
#[derive(Debug, Clone, PartialEq)]
pub enum MarkdownBlockKind {
    Frontmatter,
    Heading {
        level: u8,
        text: String,
    },
    FencedCode {
        lang: String,
        body_range: Range<usize>,
        closed: bool,
    },
    Chart {
        yaml_range: Range<usize>,
        yaml: String,
        closed: bool,
    },
    Table(TableModel),
    MediaEmbed(MediaEmbedSpec),
    Blockquote {
        depth: u8,
    },
    /// Individual list or task item (with non-list continuation lines attached) so clicking
    /// a bullet/numbered item in Write mode edits ONLY that item seamlessly in place while
    /// sibling items remain rendered (Obsidian Live Preview behavior).
    ListItem {
        indent_spaces: usize,
    },
    HorizontalRule,
    Paragraph,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownBlock {
    pub index: usize,
    pub range: Range<usize>,
    pub kind: MarkdownBlockKind,
}

/// Incrementally segment a Markdown document into contiguous byte-ranged blocks so
/// `EditorMode::EditRender` can render inactive blocks natively with `TextView::markdown`,
/// `InteractiveTableWidget`, and `ChartBlockView` while editing the active block live!
pub fn parse_markdown_blocks(source: &str) -> Vec<MarkdownBlock> {
    if source.is_empty() {
        return vec![MarkdownBlock {
            index: 0,
            range: 0..0,
            kind: MarkdownBlockKind::Paragraph,
        }];
    }

    let lines = all_line_bounds(source);
    let tables = parse_tables(source);
    let mut blocks = Vec::new();
    let mut i = 0usize;

    // Leading YAML frontmatter (`--- ... ---`)
    if lines.len() >= 2
        && source[lines[0].0..lines[0].1].trim() == "---"
        && let Some(close_idx) = (1..lines.len())
            .find(|&idx| matches!(source[lines[idx].0..lines[idx].1].trim(), "---" | "..."))
    {
        blocks.push(MarkdownBlock {
            index: blocks.len(),
            range: lines[0].0..lines[close_idx].1,
            kind: MarkdownBlockKind::Frontmatter,
        });
        i = close_idx + 1;
    }

    while i < lines.len() {
        let (s, e) = lines[i];
        let line = &source[s..e];

        // Skip empty separator lines (attach single blank lines cleanly or keep empty block if trailing)
        if line.trim().is_empty() {
            i += 1;
            continue;
        }

        // Check if a parsed GFM table starts on this line
        if let Some(table) = tables.iter().find(|t| t.from == s) {
            let end_line = lines
                .iter()
                .rposition(|&(ls, le)| ls <= table.to && table.to <= le)
                .unwrap_or(i);
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: table.from..table.to,
                kind: MarkdownBlockKind::Table(table.clone()),
            });
            i = end_line + 1;
            continue;
        }

        // Fenced code block or `chart` fenced block
        if let Some(cap) = FENCE_OPEN_RE.captures(line) {
            let fence = &cap[1];
            let info = cap[2].trim();
            let fence_char = fence.chars().next().unwrap_or('`');
            if !(fence_char == '`' && info.contains('`')) {
                let mut close_idx = None;
                for (offset, &(js, je)) in lines[(i + 1)..].iter().enumerate() {
                    if let Some(cc) = FENCE_CLOSE_RE.captures(&source[js..je])
                        && cc[1].starts_with(fence_char)
                        && cc[1].len() >= fence.len()
                    {
                        close_idx = Some(i + 1 + offset);
                        break;
                    }
                }
                let closed = close_idx.is_some();
                let end_idx = close_idx.unwrap_or(lines.len() - 1);
                let block_end = lines[end_idx].1;
                let body_start = (e + 1).min(block_end);
                let body_end = if let Some(ci) = close_idx {
                    let before_nl = lines[ci].0.saturating_sub(1);
                    let trimmed_cr = if before_nl > body_start
                        && source.as_bytes().get(before_nl - 1) == Some(&b'\r')
                    {
                        before_nl - 1
                    } else {
                        before_nl
                    };
                    trimmed_cr.max(body_start)
                } else {
                    block_end
                };
                let lang_token = info.split_whitespace().next().unwrap_or("").to_string();

                let kind = if lang_token.eq_ignore_ascii_case("chart") && closed {
                    let yaml = if body_start <= body_end && body_end <= source.len() {
                        source[body_start..body_end].to_string()
                    } else {
                        String::new()
                    };
                    MarkdownBlockKind::Chart {
                        yaml_range: body_start..body_end,
                        yaml,
                        closed: true,
                    }
                } else {
                    MarkdownBlockKind::FencedCode {
                        lang: lang_token,
                        body_range: body_start..body_end,
                        closed,
                    }
                };
                blocks.push(MarkdownBlock {
                    index: blocks.len(),
                    range: s..block_end,
                    kind,
                });
                i = end_idx + 1;
                continue;
            }
        }

        // ATX Heading
        if let Some(cap) = ATX_HEADING_RE.captures(line) {
            let level = cap[1].len() as u8;
            let text = cap
                .get(2)
                .map(|m| m.as_str().trim())
                .unwrap_or("")
                .to_string();
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: s..e,
                kind: MarkdownBlockKind::Heading { level, text },
            });
            i += 1;
            continue;
        }

        // Horizontal rule
        if HR_RE.is_match(line) {
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: s..e,
                kind: MarkdownBlockKind::HorizontalRule,
            });
            i += 1;
            continue;
        }

        // Standalone media embed (`![[file.png]]`, `![[clip.mp4]]`, `![alt](rel/img.webp)`)
        if let Some(embed) = parse_standalone_media_embed_line(line) {
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: s..e,
                kind: MarkdownBlockKind::MediaEmbed(embed),
            });
            i += 1;
            continue;
        }

        // Blockquote (consecutive `>` lines)
        if line.trim_start().starts_with('>') {
            let start = s;
            let mut max_depth = count_blockquote_depth(line);
            let mut end_idx = i;
            let mut j = i + 1;
            while j < lines.len() {
                let (js, je) = lines[j];
                let jl = &source[js..je];
                if jl.trim_start().starts_with('>') {
                    max_depth = max_depth.max(count_blockquote_depth(jl));
                    end_idx = j;
                    j += 1;
                } else {
                    break;
                }
            }
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: start..lines[end_idx].1,
                kind: MarkdownBlockKind::Blockquote {
                    depth: max_depth.clamp(1, 4),
                },
            });
            i = end_idx + 1;
            continue;
        }

        // Individual list item (with indented non-list continuation lines attached) so Write mode
        // edits a single bullet/ordered/task item in place while sibling items remain rendered!
        if is_list_or_task_start(line) {
            let start = s;
            let indent_spaces = leading_indent_spaces(line);
            let mut end_idx = i;
            let mut j = i + 1;
            while j < lines.len() {
                let (js, je) = lines[j];
                let jl = &source[js..je];
                if jl.trim().is_empty() || is_list_or_task_start(jl) {
                    break;
                }
                if jl.starts_with("  ") || jl.starts_with('\t') {
                    end_idx = j;
                    j += 1;
                } else {
                    break;
                }
            }
            blocks.push(MarkdownBlock {
                index: blocks.len(),
                range: start..lines[end_idx].1,
                kind: MarkdownBlockKind::ListItem { indent_spaces },
            });
            i = end_idx + 1;
            continue;
        }

        // Paragraph (group consecutive non-empty non-special lines)
        let start = s;
        let mut end_idx = i;
        let mut j = i + 1;
        while j < lines.len() {
            let (js, je) = lines[j];
            let jl = &source[js..je];
            if jl.trim().is_empty()
                || ATX_HEADING_RE.is_match(jl)
                || FENCE_OPEN_RE.is_match(jl)
                || HR_RE.is_match(jl)
                || parse_standalone_media_embed_line(jl).is_some()
                || jl.trim_start().starts_with('>')
                || is_list_or_task_start(jl)
                || tables.iter().any(|t| t.from == js)
            {
                break;
            }
            end_idx = j;
            j += 1;
        }
        blocks.push(MarkdownBlock {
            index: blocks.len(),
            range: start..lines[end_idx].1,
            kind: MarkdownBlockKind::Paragraph,
        });
        i = end_idx + 1;
    }

    if blocks.is_empty() {
        blocks.push(MarkdownBlock {
            index: 0,
            range: 0..source.len(),
            kind: MarkdownBlockKind::Paragraph,
        });
    }
    blocks
}

fn count_blockquote_depth(line: &str) -> u8 {
    let mut depth = 0u8;
    for ch in line.chars() {
        if ch == '>' {
            depth = depth.saturating_add(1);
        } else if ch != ' ' && ch != '\t' {
            break;
        }
    }
    depth.clamp(1, 4)
}

fn leading_indent_spaces(line: &str) -> usize {
    let mut spaces = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => spaces += 1,
            '\t' => spaces += 2,
            _ => break,
        }
    }
    spaces
}

/// Strip up to `indent_spaces` columns of leading indentation from each line of a nested
/// `ListItem` slice before handing it to `TextView::markdown`, preventing 4+ space nested
/// items from being misinterpreted as CommonMark indented code blocks.
pub fn dedent_list_item_for_render(slice: &str, indent_spaces: usize) -> String {
    if indent_spaces == 0 {
        return slice.to_string();
    }
    slice
        .split('\n')
        .map(|line| {
            let mut removed = 0usize;
            let mut byte_idx = 0usize;
            for (idx, ch) in line.char_indices() {
                if removed >= indent_spaces {
                    break;
                }
                match ch {
                    ' ' => {
                        removed += 1;
                        byte_idx = idx + 1;
                    }
                    '\t' => {
                        removed += 2;
                        byte_idx = idx + 1;
                    }
                    _ => break,
                }
            }
            &line[byte_idx..]
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_list_or_task_start(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && trimmed[digits..].starts_with(". ")
}

/// Extract up to 500 `OutlineHeading` entries (`H1`..`H6`) skipping fenced code blocks.
pub fn extract_outline_headings(source: &str) -> Vec<OutlineHeading> {
    let mut headings = Vec::new();
    let mut in_fence: Option<(char, usize)> = None;

    for (line_idx, line) in source.lines().enumerate() {
        if headings.len() >= 500 {
            break;
        }
        let trimmed = line.trim_start();
        if let Some((fc, fl)) = in_fence {
            if trimmed.starts_with(fc)
                && trimmed.chars().take_while(|&c| c == fc).count() >= fl
                && trimmed.trim_start_matches(fc).trim().is_empty()
            {
                in_fence = None;
            }
            continue;
        }
        if let Some(cap) = FENCE_OPEN_RE.captures(line) {
            let fc = cap[1].chars().next().unwrap_or('`');
            if !(fc == '`' && cap[2].contains('`')) {
                in_fence = Some((fc, cap[1].len()));
                continue;
            }
        }
        if let Some(cap) = ATX_HEADING_RE.captures(line) {
            let level = cap[1].len() as u8;
            let text = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            if !text.is_empty() {
                let slug = text
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect::<String>()
                    .trim_matches('-')
                    .to_string();
                headings.push(OutlineHeading {
                    level,
                    text: text.to_string(),
                    line: line_idx + 1,
                    slug,
                });
            }
        }
    }
    headings
}

// ---------------------------------------------------------------------------
// Active Syntax Reveal (`DEC-001`) & Trailing-Whitespace Draft Projection (`DEC-002`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineSpanKind {
    Strong,
    Emphasis,
    Strikethrough,
    InlineCode,
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineFormattingSpan {
    pub kind: InlineSpanKind,
    pub from: usize,
    pub to: usize,
    pub open_to: usize,
    pub close_from: usize,
    pub draft: bool,
}

/// Exact `DEC-001` active intersection rule for inline spans:
/// - Empty caret: `head > from && head <= to` (inclusive closing boundary!)
/// - Non-empty selection: `sel.start < to && sel.end > from`
pub fn is_span_active(
    span_from: usize,
    span_to: usize,
    sel: &Range<usize>,
    editable: bool,
) -> bool {
    if !editable {
        return false;
    }
    if sel.start == sel.end {
        sel.start > span_from && sel.start <= span_to
    } else {
        sel.start.min(sel.end) < span_to && sel.start.max(sel.end) > span_from
    }
}

/// Exact `DEC-001` active empty formatting run detector (`****`, `____`, `** **`, `- ****`, `1. ****`).
pub fn is_active_empty_formatting_run(
    line_text: &str,
    line_from: usize,
    sel: &Range<usize>,
    editable: bool,
) -> bool {
    let trimmed = line_text.trim_start();
    let content = if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
    {
        rest
    } else {
        let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && trimmed[digits..].starts_with(". ") {
            &trimmed[digits + 2..]
        } else {
            trimmed
        }
    };
    let rel_start = line_text.len() - content.len();
    let abs_from = line_from + rel_start;
    let abs_to = line_from + line_text.len();
    is_span_active(abs_from, abs_to, sel, editable) && EMPTY_FORMATTING_HR_RE.is_match(content)
}

/// Native inline spans plus active trailing-whitespace drafts recovered via same-length
/// projection (`DEC-002`, `inlineFormattingAt` parity).
pub fn inline_formatting_at(text: &str, position: usize) -> Vec<InlineFormattingSpan> {
    let pos = clamp_char_boundary(text, position);
    if is_inside_markdown_code(text, pos) {
        return Vec::new();
    }
    let (line_start, line_end) = line_bounds_at(text, pos);
    let line = &text[line_start..line_end];
    let mut spans = scan_line_inline_spans(line, line_start, false)
        .into_iter()
        .filter(|s| s.from < pos && s.to >= pos)
        .collect::<Vec<_>>();

    // Same-length projection: replace the whitespace byte right before closing marker with 'x'
    for m in DRAFT_CLOSER_RE.find_iter(line) {
        let end = m.end();
        if line_start + end < pos {
            continue;
        }
        let delim = DRAFT_CLOSER_RE
            .captures(m.as_str())
            .and_then(|c| c.get(1))
            .map(|g| g.as_str())
            .unwrap_or("");
        let closing_start = end - delim.len();
        if closing_start == 0 {
            continue;
        }
        let ws_end = closing_start - 1;
        if !line.is_char_boundary(ws_end) || !line.is_char_boundary(closing_start) {
            continue;
        }
        let mut projected = String::with_capacity(line.len());
        projected.push_str(&line[..ws_end]);
        projected.push('x');
        projected.push_str(&line[closing_start..]);

        for span in scan_line_inline_spans(&projected, line_start, true) {
            if span.from < line_start + ws_end
                && span.to > line_start + closing_start
                && span.to <= line_start + end
                && span.from < pos
                && span.to >= pos
            {
                let already = spans.iter().any(|other| {
                    other.kind == span.kind && other.from <= span.from && other.to >= span.to
                });
                if !already {
                    spans.push(span);
                }
            }
        }
    }
    spans
}

fn scan_line_inline_spans(line: &str, base: usize, draft: bool) -> Vec<InlineFormattingSpan> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    'outer: while i < len {
        // Escaped character
        if bytes[i] == b'\\' {
            i = (i + 2).min(len);
            continue;
        }
        // Inline code
        if bytes[i] == b'`' {
            let ticks = line[i..].bytes().take_while(|&b| b == b'`').count();
            let needle = "`".repeat(ticks);
            if let Some(rel) = line[i + ticks..].find(&needle) {
                let close_from = i + ticks + rel;
                let end = close_from + ticks;
                out.push(InlineFormattingSpan {
                    kind: InlineSpanKind::InlineCode,
                    from: base + i,
                    to: base + end,
                    open_to: base + i + ticks,
                    close_from: base + close_from,
                    draft,
                });
                i = end;
                continue;
            }
        }
        // Markdown link `[label](url)` — skip destination contents
        if bytes[i] == b'['
            && let Some(rb) = line[i + 1..].find("](")
        {
            let close_bracket = i + 1 + rb;
            if let Some(rp) = line[close_bracket + 2..].find(')') {
                let end = close_bracket + 2 + rp + 1;
                out.push(InlineFormattingSpan {
                    kind: InlineSpanKind::Link,
                    from: base + i,
                    to: base + end,
                    open_to: base + i + 1,
                    close_from: base + close_bracket,
                    draft,
                });
                i = end;
                continue;
            }
        }

        // Emphasis / Strong / Strikethrough
        if matches!(bytes[i], b'*' | b'_' | b'~') {
            let marker_byte = bytes[i];
            let run = line[i..].bytes().take_while(|&b| b == marker_byte).count();
            if run >= 4 {
                i += run;
                continue 'outer;
            }
            let candidates: &[(&str, InlineSpanKind)] = match (marker_byte, run) {
                (b'*', 3) => &[("***", InlineSpanKind::Strong)],
                (b'_', 3) => &[("___", InlineSpanKind::Strong)],
                (b'*', 2) => &[("**", InlineSpanKind::Strong)],
                (b'_', 2) => &[("__", InlineSpanKind::Strong)],
                (b'~', 2) => &[("~~", InlineSpanKind::Strikethrough)],
                (b'*', 1) => &[("*", InlineSpanKind::Emphasis)],
                (b'_', 1) => &[("_", InlineSpanKind::Emphasis)],
                _ => &[],
            };
            for &(delim, kind) in candidates {
                let open_to = i + delim.len();
                // Standard CommonMark rule: cannot open immediately before whitespace or identical delimiter
                if open_to >= len
                    || matches!(bytes[open_to], b' ' | b'\t')
                    || bytes[open_to] == marker_byte
                {
                    break;
                }
                if let Some(rel) = find_valid_closer(&line[open_to..], delim) {
                    let close_from = open_to + rel;
                    let end = close_from + delim.len();
                    out.push(InlineFormattingSpan {
                        kind,
                        from: base + i,
                        to: base + end,
                        open_to: base + open_to,
                        close_from: base + close_from,
                        draft,
                    });
                    if delim.len() == 3 {
                        // Also expose inner Emphasis for `***both***`
                        out.push(InlineFormattingSpan {
                            kind: InlineSpanKind::Emphasis,
                            from: base + i + 2,
                            to: base + end - 2,
                            open_to: base + open_to,
                            close_from: base + close_from,
                            draft,
                        });
                    }
                    i = end;
                    continue 'outer;
                }
            }
            i += run;
            continue 'outer;
        }
        i += line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }

    out
}

fn find_valid_closer(haystack: &str, delim: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut search = 0usize;
    while let Some(rel) = haystack[search..].find(delim) {
        let pos = search + rel;
        if pos > 0 && !matches!(bytes[pos - 1], b' ' | b'\t' | b'\\') {
            return Some(pos);
        }
        search = pos + 1;
    }
    None
}

/// Commit trailing horizontal whitespace outside closing markers when the caret exits a
/// trailing-whitespace draft in `EditRender` mode (`DEC-002`, `inlineFormattingExitExtension` parity).
pub fn normalize_draft_on_exit(
    text: &str,
    before_cursor: usize,
    after_cursor: usize,
) -> Option<TextEditResult> {
    let before = clamp_char_boundary(text, before_cursor);
    let after = clamp_char_boundary(text, after_cursor);
    let spans = inline_formatting_at(text, before);
    let mut drafts: Vec<&InlineFormattingSpan> = spans
        .iter()
        .filter(|s| s.draft && (after >= s.to || after <= s.from))
        .collect();
    drafts.sort_by_key(|s| s.from);
    let draft = drafts.first().copied()?;

    let mut ws_starts = Vec::new();
    for span in &spans {
        if span.from >= draft.from && span.to <= draft.to {
            let content = &text[span.open_to..span.close_from];
            if !content.trim().is_empty() {
                let trailing = content
                    .bytes()
                    .rev()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                if trailing > 0 {
                    ws_starts.push(span.close_from - trailing);
                }
            }
        }
    }
    let from = *ws_starts.iter().min()?;
    let suffix = &text[from..draft.to];
    if !suffix
        .chars()
        .all(|c| matches!(c, '*' | '_' | '~' | ' ' | '\t'))
    {
        return None;
    }

    let markers: String = suffix.chars().filter(|&c| c != ' ' && c != '\t').collect();
    let spaces: String = suffix.chars().filter(|&c| c == ' ' || c == '\t').collect();
    let replacement = format!("{markers}{spaces}");
    let mut new_text = String::with_capacity(text.len());
    new_text.push_str(&text[..from]);
    new_text.push_str(&replacement);
    new_text.push_str(&text[draft.to..]);

    Some(TextEditResult {
        new_text,
        new_selection: after..after,
        isolate_history: true,
    })
}

/// Finish terminal emphasis/strikethrough formatting or delete empty emphasis pairs
/// before `Enter` in `EditRender` mode (`DEC-002`, `finishInlineFormattingOnEnter` parity).
pub fn finish_inline_formatting_on_enter(text: &str, sel: &Range<usize>) -> Option<TextEditResult> {
    if sel.start != sel.end {
        return None;
    }
    let head = clamp_char_boundary(text, sel.start);
    let (line_start, line_end) = line_bounds_at(text, head);
    let mut spans = inline_formatting_at(text, head);

    // Detect empty emphasis pairs (`**|**`, `** |**`, `*|*`, `* |*`, `~~|~~`, etc.)
    if spans.is_empty() && !is_inside_markdown_code(text, head) {
        let before = &text[line_start..head];
        let after = &text[head..line_end];
        let open_to = head
            - before
                .bytes()
                .rev()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
        let close_from = head
            + after
                .bytes()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
        for marker in ["***", "**", "__", "~~", "*", "_"] {
            if open_to < line_start + marker.len() || close_from + marker.len() > line_end {
                continue;
            }
            let from = open_to - marker.len();
            let to = close_from + marker.len();
            let first_byte = marker.as_bytes()[0];
            if &text[from..open_to] == marker
                && &text[close_from..to] == marker
                && !(from > line_start && text.as_bytes()[from - 1] == first_byte)
                && !(to < line_end && text.as_bytes()[to] == first_byte)
                && text[line_start..from]
                    .bytes()
                    .rev()
                    .take_while(|&b| b == b'\\')
                    .count()
                    % 2
                    == 0
            {
                spans.push(InlineFormattingSpan {
                    kind: InlineSpanKind::Strong,
                    from,
                    to,
                    open_to,
                    close_from,
                    draft: true,
                });
                break;
            }
        }
    }

    let mut candidates: Vec<&InlineFormattingSpan> = spans
        .iter()
        .filter(|span| {
            span.kind != InlineSpanKind::InlineCode
                && span.from >= line_start
                && span.to <= line_end
                && head >= span.open_to
                && head <= span.close_from
                && text[span.to..line_end]
                    .bytes()
                    .all(|b| b == b' ' || b == b'\t')
                && text[head..span.to].char_indices().all(|(rel, ch)| {
                    ch == ' '
                        || ch == '\t'
                        || spans
                            .iter()
                            .any(|other| head + rel >= other.close_from && head + rel < other.to)
                })
        })
        .collect();
    candidates.sort_by_key(|s| s.from);
    let span = candidates.first().copied()?;

    let content = &text[span.open_to..head];
    let trailing_ws_len = content
        .bytes()
        .rev()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let whitespace = &content[content.len() - trailing_ws_len..];

    if content.trim().is_empty() {
        let mut new_text = String::with_capacity(text.len());
        new_text.push_str(&text[..span.from]);
        new_text.push_str(&text[span.to..]);
        return Some(TextEditResult {
            new_text,
            new_selection: span.from..span.from,
            isolate_history: true,
        });
    }

    let tail = &text[head..span.to];
    let markers: String = tail.chars().filter(|&c| c != ' ' && c != '\t').collect();
    let tail_ws: String = tail.chars().filter(|&c| c == ' ' || c == '\t').collect();
    let replacement = format!("{markers}{whitespace}{tail_ws}");
    let replace_from = head - trailing_ws_len;
    let mut new_text = String::with_capacity(text.len());
    new_text.push_str(&text[..replace_from]);
    new_text.push_str(&replacement);
    new_text.push_str(&text[span.to..]);
    let new_caret = line_end;
    Some(TextEditResult {
        new_text,
        new_selection: new_caret..new_caret,
        isolate_history: true,
    })
}

/// Build live-preview `TextDecoration`s for an actively edited Markdown block (`DEC-001`, `DEC-002`):
/// - Keeps rendered styling on bold, italic, strikethrough, inline code, links, WikiLinks, headings, and drafts
/// - Dims inactive syntax markers (`**`, `*`, `# `, `- `, `> `, `` ` ``, `[...]`) and highlights active markers where the selection intersects!
pub fn build_live_markdown_decorations(
    block_text: &str,
    selection: &Range<usize>,
    is_dark: bool,
) -> Vec<TextDecoration> {
    let tokens = ThemeTokens {
        is_dark,
        ..ThemeTokens::default()
    };
    build_live_markdown_decorations_with_theme(block_text, selection, &tokens)
}

/// Theme-aware live-preview `TextDecoration` builder matching the active Collectives palette
/// (so inline code pills, links, and syntax markers blend naturally with any dark or light theme).
pub fn build_live_markdown_decorations_with_theme(
    block_text: &str,
    selection: &Range<usize>,
    tokens: &ThemeTokens,
) -> Vec<TextDecoration> {
    let mut decs = Vec::new();
    let is_dark = tokens.is_dark;
    let bg_rgb = tokens
        .interface
        .background
        .as_deref()
        .and_then(parse_hex_rgb)
        .unwrap_or(if is_dark { 0x191816 } else { 0xfbfaf8 });
    let surface_rgb = tokens
        .interface
        .surface
        .as_deref()
        .and_then(parse_hex_rgb)
        .unwrap_or(if is_dark { 0x22201e } else { 0xf4f1ea });
    let text_rgb = tokens
        .interface
        .text
        .as_deref()
        .and_then(parse_hex_rgb)
        .unwrap_or(if is_dark { 0xe6e3dd } else { 0x191919 });
    let muted_rgb = tokens
        .interface
        .secondary_text
        .as_deref()
        .and_then(parse_hex_rgb)
        .unwrap_or(if is_dark { 0x8d8880 } else { 0x706b64 });
    let accent_rgb =
        parse_hex_rgb(&tokens.accent).unwrap_or(if is_dark { 0x7fbfdf } else { 0x185c88 });

    let dim_marker: Hsla = rgb(mix_rgb(muted_rgb, bg_rgb, 0.55)).into();
    let active_marker: Hsla = rgb(mix_rgb(accent_rgb, muted_rgb, 0.65)).into();
    let code_bg: Hsla = rgb(mix_rgb(
        surface_rgb,
        text_rgb,
        if is_dark { 0.90 } else { 0.94 },
    ))
    .into();
    let code_text: Hsla = rgb(mix_rgb(text_rgb, accent_rgb, 0.85)).into();
    let strike_color: Hsla = rgb(muted_rgb).into();
    let link_color: Hsla = rgb(accent_rgb).into();

    let lines = all_line_bounds(block_text);
    for (ls, le) in lines {
        let line = &block_text[ls..le];
        let trimmed = line.trim_start();
        let lead_bytes = line.len() - trimmed.len();

        // Heading decoration (`>= SemiBold`)
        if let Some(cap) = ATX_HEADING_RE.captures(line) {
            let hashes = cap[1].len();
            let weight = match hashes {
                1 => FontWeight::EXTRA_BOLD,
                2 => FontWeight::BOLD,
                _ => FontWeight::SEMIBOLD,
            };
            decs.push(TextDecoration::new(
                ls..le,
                HighlightStyle {
                    font_weight: Some(weight),
                    ..Default::default()
                },
            ));
            let mark_end = (ls + hashes + 1).min(le);
            let active = selection.start <= mark_end && selection.end >= ls;
            decs.push(TextDecoration::new(
                ls..mark_end,
                HighlightStyle {
                    color: Some(if active { active_marker } else { dim_marker }),
                    ..Default::default()
                },
            ));
        } else if trimmed.starts_with('>') {
            // Blockquote marker `> `
            let mut prefix_len = 0usize;
            for ch in trimmed.chars() {
                if ch == '>' || ch == ' ' || ch == '\t' {
                    prefix_len += ch.len_utf8();
                } else {
                    break;
                }
            }
            let mark_from = ls + lead_bytes;
            let mark_to = (mark_from + prefix_len).min(le);
            if mark_from < mark_to {
                let active = selection.start <= mark_to && selection.end >= mark_from;
                decs.push(TextDecoration::new(
                    mark_from..mark_to,
                    HighlightStyle {
                        color: Some(if active { active_marker } else { dim_marker }),
                        ..Default::default()
                    },
                ));
            }
        } else if is_list_or_task_start(line) {
            // Subtle muted list marker (`- `, `* `, `+ `, `1. `, `- [ ] `)
            let marker_len = if let Some(cap) = TASK_CHECKBOX_RE.captures(line) {
                cap.get(1).map(|m| m.end()).unwrap_or(lead_bytes + 2)
            } else if trimmed.starts_with("- ")
                || trimmed.starts_with("* ")
                || trimmed.starts_with("+ ")
            {
                lead_bytes + 2
            } else {
                let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
                lead_bytes + digits + 2
            };
            let mark_from = ls + lead_bytes;
            let mark_to = (ls + marker_len).min(le);
            if mark_from < mark_to {
                let active = selection.start <= mark_to && selection.end >= mark_from;
                decs.push(TextDecoration::new(
                    mark_from..mark_to,
                    HighlightStyle {
                        color: Some(if active { active_marker } else { dim_marker }),
                        ..Default::default()
                    },
                ));
            }
        }

        // Active empty `****`/`____` stays styled as bold (`DEC-001`)
        if is_active_empty_formatting_run(line, ls, selection, true) {
            decs.push(TextDecoration::new(
                ls..le,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    color: Some(active_marker),
                    ..Default::default()
                },
            ));
            continue;
        }

        // WikiLink `[[...]]` and media embed `![[...]]` live decorations
        let mut scan_pos = 0usize;
        while let Some(rel) = line[scan_pos..].find("[[") {
            let start = scan_pos + rel;
            if let Some(end_rel) = line[start + 2..].find("]]") {
                let is_embed = start > 0 && line.as_bytes()[start - 1] == b'!';
                let close_from = start + 2 + end_rel;
                let end = close_from + 2;
                let abs_from = ls + if is_embed { start - 1 } else { start };
                let abs_open_to = ls + start + 2;
                let abs_close_from = ls + close_from;
                let abs_to = ls + end;
                let active = is_span_active(abs_from, abs_to, selection, true);
                let marker_color = if active { active_marker } else { dim_marker };
                decs.push(TextDecoration::new(
                    abs_from..abs_open_to,
                    HighlightStyle {
                        color: Some(marker_color),
                        ..Default::default()
                    },
                ));
                if abs_open_to < abs_close_from {
                    let inner_style = if is_embed {
                        HighlightStyle {
                            color: Some(code_text),
                            background_color: Some(code_bg),
                            ..Default::default()
                        }
                    } else {
                        HighlightStyle {
                            color: Some(link_color),
                            underline: Some(UnderlineStyle {
                                color: Some(link_color),
                                thickness: px(1.0),
                                wavy: false,
                            }),
                            ..Default::default()
                        }
                    };
                    decs.push(TextDecoration::new(
                        abs_open_to..abs_close_from,
                        inner_style,
                    ));
                }
                decs.push(TextDecoration::new(
                    abs_close_from..abs_to,
                    HighlightStyle {
                        color: Some(marker_color),
                        ..Default::default()
                    },
                ));
                scan_pos = end;
            } else {
                break;
            }
        }

        // Standard inline spans
        let mut spans = scan_line_inline_spans(line, ls, false);
        // Include active trailing-whitespace draft spans (`DEC-002`)
        if selection.start >= ls && selection.start <= le {
            for draft in inline_formatting_at(block_text, selection.start) {
                if draft.draft {
                    spans.push(draft);
                }
            }
        }

        for span in spans {
            let active = is_span_active(span.from, span.to, selection, true);
            let marker_color = if active { active_marker } else { dim_marker };
            let content_style = match span.kind {
                InlineSpanKind::Strong => HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
                InlineSpanKind::Emphasis => HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                },
                InlineSpanKind::Strikethrough => HighlightStyle {
                    color: Some(strike_color),
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.0),
                        color: Some(strike_color),
                    }),
                    ..Default::default()
                },
                InlineSpanKind::InlineCode => HighlightStyle {
                    color: Some(code_text),
                    background_color: Some(code_bg),
                    ..Default::default()
                },
                InlineSpanKind::Link => HighlightStyle {
                    color: Some(link_color),
                    underline: Some(UnderlineStyle {
                        color: Some(link_color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            };
            decs.push(TextDecoration::new(
                span.open_to..span.close_from,
                content_style,
            ));
            if span.from < span.open_to {
                decs.push(TextDecoration::new(
                    span.from..span.open_to,
                    HighlightStyle {
                        color: Some(marker_color),
                        ..Default::default()
                    },
                ));
            }
            if span.close_from < span.to {
                decs.push(TextDecoration::new(
                    span.close_from..span.to,
                    HighlightStyle {
                        color: Some(marker_color),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    decs
}

/// Locate all `[ ]`/`[x]`/`[X]` task checkbox marker byte ranges in a Markdown block (skipping fences).
pub fn find_task_checkbox_ranges(markdown: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut in_fence: Option<(char, usize)> = None;
    for (ls, le) in all_line_bounds(markdown) {
        let line = &markdown[ls..le];
        if let Some((fc, fl)) = in_fence {
            if let Some(cc) = FENCE_CLOSE_RE.captures(line)
                && cc[1].starts_with(fc)
                && cc[1].len() >= fl
            {
                in_fence = None;
            }
            continue;
        }
        if let Some(oc) = FENCE_OPEN_RE.captures(line) {
            let fc = oc[1].chars().next().unwrap_or('`');
            if !(fc == '`' && oc[2].contains('`')) {
                in_fence = Some((fc, oc[1].len()));
                continue;
            }
        }
        if let Some(cap) = TASK_CHECKBOX_RE.captures(line)
            && let Some(m) = cap.get(1)
        {
            out.push((ls + m.start())..(ls + m.end()));
        }
    }
    out
}

/// Map a `TaskToggleEvent` marker byte range from preprocessed `TextView` Markdown back to the
/// corresponding raw `[ ]`/`[x]` marker range in `raw_block`, immune to WikiLink expansions and
/// stripped ` ^blockId` suffixes.
pub fn resolve_raw_task_marker_range(
    raw_block: &str,
    processed_block: &str,
    processed_marker_range: Range<usize>,
) -> Option<Range<usize>> {
    let raw_ranges = find_task_checkbox_ranges(raw_block);
    if raw_ranges.is_empty() {
        return None;
    }
    let processed_ranges = find_task_checkbox_ranges(processed_block);
    if let Some(idx) = processed_ranges
        .iter()
        .position(|r| *r == processed_marker_range)
        && let Some(raw_range) = raw_ranges.get(idx)
    {
        return Some(raw_range.clone());
    }
    // Fallback: match by closest start offset if `processed_marker_range` came from a nested offset.
    if let Some(idx) = processed_ranges.iter().position(|r| {
        r.start <= processed_marker_range.start && processed_marker_range.start < r.end
    }) && let Some(raw_range) = raw_ranges.get(idx)
    {
        return Some(raw_range.clone());
    }
    raw_ranges
        .into_iter()
        .find(|r| *r == processed_marker_range)
}

/// Callback bundle passed to `build_markdown_text_view` so `TextView::markdown` integrates
/// seamlessly with `EditorView` for Write and Read modes.
pub struct MarkdownTextViewHooks {
    pub read_only: bool,
    pub status_lookup: Arc<dyn Fn(&str) -> WikiLinkStatus + Send + Sync>,
    pub on_link_click: Arc<dyn Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync>,
    pub on_task_toggle:
        Option<Arc<dyn Fn(Range<usize>, bool, &mut Window, &mut App) + Send + Sync>>,
    pub on_code_copy: Arc<dyn Fn(String, String, &mut Window, &mut App) + Send + Sync>,
    pub copied_code_key: Option<String>,
}

/// Construct a fully configured `gpui_kit::component::text::TextView::markdown(...)`
/// reusing `SHARED_MARKDOWN_EXTENSIONS` (constant revision) and pre-processed Markdown
/// so scrolling/hovering hits `gpui-base`'s O(1) cache without re-parsing or re-highlighting.
pub fn build_markdown_text_view_cached(
    id: impl Into<gpui_kit::ElementId>,
    raw_markdown: &str,
    processed_markdown: SharedString,
    hooks: MarkdownTextViewHooks,
) -> TextView {
    let on_code_copy = hooks.on_code_copy;
    let copied_code_key = hooks.copied_code_key;
    let on_link_click = hooks.on_link_click;
    let raw_for_tasks = raw_markdown.to_string();
    let processed_for_tasks = processed_markdown.to_string();

    let mut view = TextView::markdown(id, processed_markdown)
        .markdown_extensions(SHARED_MARKDOWN_EXTENSIONS.clone())
        .selectable(true)
        .code_block_actions(move |code_block, _window, cx| {
            let lang = code_block.lang().map(|s| s.to_string()).unwrap_or_default();
            let label = format_code_language_label(&lang);
            let body = code_block.code().to_string();
            let block_key = format!("{}:{}", lang, body.len());
            let is_copied = copied_code_key.as_deref() == Some(block_key.as_str());
            let btn_label = if is_copied {
                "Copied!".to_string()
            } else {
                label.clone()
            };
            let on_copy = on_code_copy.clone();
            let copy_body = body.clone();
            let copy_key = block_key.clone();
            let theme = cx.theme();
            div().child(
                Button::new(("code-copy", body.len()))
                    .xsmall()
                    .ghost()
                    .label(btn_label)
                    .tooltip(if is_copied {
                        "Code copied"
                    } else {
                        "Copy code"
                    })
                    .text_color(if is_copied {
                        theme.success
                    } else {
                        theme.muted_foreground
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        (on_copy)(copy_key.clone(), copy_body.clone(), window, cx);
                    }),
            )
        })
        .on_link_click(move |url, event, window, cx| {
            (on_link_click)(url, event, window, cx);
        });

    if !hooks.read_only
        && let Some(on_toggle) = hooks.on_task_toggle
    {
        view = view.on_task_toggle(move |event: &TaskToggleEvent, window, cx| {
            if let Some(raw_range) = resolve_raw_task_marker_range(
                &raw_for_tasks,
                &processed_for_tasks,
                event.marker_range(),
            ) {
                (on_toggle)(raw_range, event.checked(), window, cx);
            }
        });
    }

    view
}

/// Construct a fully configured `gpui_kit::component::text::TextView::markdown(...)`
/// honoring every Collectives contract:
/// - `MarkdownExtensions::default().frontmatter().raw_html(false)` (NEVER renders raw HTML in Markdown)
/// - `FrontmatterPlugin` + `ChartMarkdownPlugin`
/// - `code_block_actions`: click-to-copy language label button (excludes fences, preserves exact whitespace)
/// - `on_task_toggle`: clickable task checkboxes in Write mode; omitted in Read mode (`TASK-094`)
/// - `on_link_click`: WikiLinks + external URLs
pub fn build_markdown_text_view(
    id: impl Into<gpui_kit::ElementId>,
    raw_markdown: &str,
    hooks: MarkdownTextViewHooks,
) -> TextView {
    let status_lookup = hooks.status_lookup.clone();
    let processed =
        preprocess_markdown_for_text_view(raw_markdown, move |name| (status_lookup)(name));
    build_markdown_text_view_cached(id, raw_markdown, SharedString::from(processed), hooks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_markdown_into_frontmatter_headings_tables_charts_code_and_paragraphs() {
        let doc = "---\ntitle: Demo\n---\n\n# Heading\n\nParagraph text.\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n```chart\ntype: bar\ndata:\n  labels: [A]\n  datasets:\n    - data: [1]\n```\n\n```rs\nfn main() {}\n```\n";
        let blocks = parse_markdown_blocks(doc);
        assert!(matches!(blocks[0].kind, MarkdownBlockKind::Frontmatter));
        assert!(matches!(
            blocks[1].kind,
            MarkdownBlockKind::Heading { level: 1, .. }
        ));
        assert!(matches!(blocks[2].kind, MarkdownBlockKind::Paragraph));
        assert!(matches!(blocks[3].kind, MarkdownBlockKind::Table(_)));
        assert!(matches!(blocks[4].kind, MarkdownBlockKind::Chart { .. }));
        assert!(matches!(
            blocks[5].kind,
            MarkdownBlockKind::FencedCode { .. }
        ));
    }

    #[test]
    fn recovers_trailing_whitespace_draft_and_commits_on_exit() {
        let doc = "**hello ** after";
        let spans = inline_formatting_at(doc, 8);
        assert_eq!(spans.len(), 1);
        assert!(spans[0].draft);

        let committed = normalize_draft_on_exit(doc, 8, 11).unwrap();
        assert_eq!(committed.new_text, "**hello**  after");
        assert_eq!(committed.new_selection, 11..11);
    }

    #[test]
    fn finishes_inline_formatting_and_cleans_empty_pairs_on_enter() {
        let res = finish_inline_formatting_on_enter("**bold **", &(7..7)).unwrap();
        assert_eq!(res.new_text, "**bold** ");

        let empty = finish_inline_formatting_on_enter("****", &(2..2)).unwrap();
        assert_eq!(empty.new_text, "");
        assert_eq!(empty.new_selection, 0..0);
    }

    #[test]
    fn detects_active_empty_formatting_runs_and_extracts_outline() {
        assert!(is_active_empty_formatting_run("****", 0, &(2..2), true));
        assert!(!is_active_empty_formatting_run("****", 0, &(2..2), false));
        assert!(!is_active_empty_formatting_run("---", 0, &(1..1), true));

        let headings = extract_outline_headings("# One\n```md\n# Not a heading\n```\n## Two");
        assert_eq!(headings.len(), 2);
        assert_eq!(headings[0].level, 1);
        assert_eq!(headings[1].text, "Two");
    }

    #[test]
    fn segments_media_embeds_and_excludes_them_from_wikilinks() {
        let doc = "# Media Note\n\n![[Pasted image 1.png]]\n\n![[demo.mp4]]\n\n![alt](rel/img.webp)\n\nSee [[TargetNote]].";
        let blocks = parse_markdown_blocks(doc);
        let embeds: Vec<_> = blocks
            .iter()
            .filter_map(|b| match &b.kind {
                MarkdownBlockKind::MediaEmbed(spec) => Some(spec.target.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            embeds,
            vec!["Pasted image 1.png", "demo.mp4", "rel/img.webp"]
        );

        let wikilinks = crate::editor::wikilink::find_wikilinks_outside_code(doc);
        assert_eq!(wikilinks.len(), 1);
        assert_eq!(wikilinks[0].token.note_name, "TargetNote");
    }

    #[test]
    fn separates_adjacent_media_embed_line_from_surrounding_paragraph_lines() {
        let doc = "### Issue 3\n**Mô tả:** Khi xem chart:\n![[Pasted image 20261226003948.png]]\n**Giải quyết:** Nếu có chú thích rồi thì bỏ tên.";
        let blocks = parse_markdown_blocks(doc);
        assert_eq!(blocks.len(), 4);
        assert!(matches!(
            blocks[0].kind,
            MarkdownBlockKind::Heading { level: 3, .. }
        ));
        assert_eq!(blocks[1].kind, MarkdownBlockKind::Paragraph);
        assert!(matches!(blocks[2].kind, MarkdownBlockKind::MediaEmbed(_)));
        assert_eq!(blocks[3].kind, MarkdownBlockKind::Paragraph);
    }
}
