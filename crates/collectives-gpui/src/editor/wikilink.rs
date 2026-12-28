//! WikiLink & Block Reference engine (`DEC-004`, `DEC-019`).
//!
//! Handles `[[note]]`, `[[note.md]]`, `[[note#heading]]`, `[[note#^blockId]]`,
//! code-span/fence exclusion, link status & 30s preview caching, Markdown
//! preprocessing for `TextView`, fragment line navigation, and `^blockId`
//! generation/copy (`Ctrl+Shift+L`).

use crate::editor::commands::{
    TextEditResult, clamp_char_boundary, is_inside_markdown_code, line_bounds_at,
};
use crate::types::WikiLinkFragment;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

pub const WIKILINK_URI_PREFIX: &str = "collectives-wikilink://";
const MAX_CACHED_STATUSES: usize = 1000;
const MAX_CACHED_PREVIEWS: usize = 100;
const PREVIEW_TTL: Duration = Duration::from_secs(30);
const PREVIEW_MAX_LINES: usize = 8;
const PREVIEW_MAX_CHARS: usize = 700;

static WIKILINK_EXACT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[\[([^\]#]+?)(?:#(?:\^([a-zA-Z0-9_-]+)|([^\]]+)))?\]\]$").unwrap()
});
static WIKILINK_SCAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\]]+)\]\]").unwrap());
static BLOCK_ID_END_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r" \^([a-zA-Z0-9_-]+)$").unwrap());
static BLOCK_ID_ANY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r" \^([a-zA-Z0-9_-]+)").unwrap());
static BLOCK_FRAGMENT_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\^([a-zA-Z0-9_-]+)$").unwrap());
static HEADING_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(#{1,6})\s+(.+)$").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLinkToken {
    pub raw: String,
    pub note_name: String,
    pub fragment: Option<WikiLinkFragment>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLinkSpan {
    pub range: Range<usize>,
    pub token: WikiLinkToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiLinkStatus {
    Resolved,
    Missing,
    Ambiguous(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLinkCandidateInfo {
    pub display_name: String,
    pub entry_id: String,
    pub path: String,
    pub folder_ref_entry_id: Option<String>,
    pub folder_ref_root_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLinkPreviewData {
    pub note_name: String,
    pub display_name: Option<String>,
    pub path: Option<String>,
    pub preview: Option<String>,
    pub missing: bool,
    pub ambiguous_candidates: Vec<NoteLinkCandidateInfo>,
    pub error: Option<String>,
}

/// Parse a `[[note]]`, `[[note.md]]`, `[[note#Heading]]`, or `[[note#^blockId]]` token.
pub fn parse_wikilink(raw: &str) -> Option<WikiLinkToken> {
    let cap = WIKILINK_EXACT_RE.captures(raw)?;
    let mut note_name = cap[1].trim().to_string();
    if note_name.is_empty() {
        return None;
    }
    if note_name.to_ascii_lowercase().ends_with(".md") {
        let new_len = note_name.len() - 3;
        note_name.truncate(new_len);
        note_name = note_name.trim().to_string();
    }
    if note_name.is_empty() {
        return None;
    }

    let fragment = if let Some(block) = cap.get(2) {
        Some(WikiLinkFragment::Block(block.as_str().trim().to_string()))
    } else {
        cap.get(3)
            .map(|heading| WikiLinkFragment::Heading(heading.as_str().trim().to_string()))
    };

    Some(WikiLinkToken {
        raw: raw.to_string(),
        note_name,
        fragment,
    })
}

pub fn serialize_wikilink(note_name: &str, fragment: Option<&WikiLinkFragment>) -> String {
    let mut out = format!("[[{note_name}");
    if let Some(frag) = fragment {
        match frag {
            WikiLinkFragment::Block(id) => {
                out.push_str("#^");
                out.push_str(id);
            }
            WikiLinkFragment::Heading(h) => {
                out.push('#');
                out.push_str(h);
            }
        }
    }
    out.push_str("]]");
    out
}

/// Find all valid WikiLinks in `text`, strictly excluding fenced code, indented code, inline code spans,
/// and Obsidian `![[...]]` embeds.
pub fn find_wikilinks_outside_code(text: &str) -> Vec<WikiLinkSpan> {
    let mut result = Vec::new();
    for m in WIKILINK_SCAN_RE.find_iter(text) {
        if m.start() > 0 && text.as_bytes()[m.start() - 1] == b'!' {
            continue;
        }
        if is_inside_markdown_code(text, m.start()) {
            continue;
        }
        if let Some(token) = parse_wikilink(m.as_str()) {
            result.push(WikiLinkSpan {
                range: m.start()..m.end(),
                token,
            });
        }
    }
    result
}

/// Encode a `WikiLinkToken` into an internal URI intercepted by `TextView::on_link_click` / `link_tooltip`.
pub fn encode_wikilink_href(token: &WikiLinkToken, status: WikiLinkStatus) -> String {
    let tag = match status {
        WikiLinkStatus::Resolved => "resolved",
        WikiLinkStatus::Missing => "missing",
        WikiLinkStatus::Ambiguous(_) => "ambiguous",
    };
    let encoded_name = percent_encode(&token.note_name);
    match &token.fragment {
        None => format!("{WIKILINK_URI_PREFIX}{tag}/{encoded_name}"),
        Some(WikiLinkFragment::Heading(h)) => {
            format!(
                "{WIKILINK_URI_PREFIX}{tag}/{encoded_name}#{}",
                percent_encode(h)
            )
        }
        Some(WikiLinkFragment::Block(b)) => format!(
            "{WIKILINK_URI_PREFIX}{tag}/{encoded_name}#^ {}",
            percent_encode(b)
        )
        .replace("#^ ", "#^"),
    }
}

/// Decode an internal `collectives-wikilink://...` URI back into `(WikiLinkToken, WikiLinkStatus)`.
pub fn decode_wikilink_href(href: &str) -> Option<(WikiLinkToken, WikiLinkStatus)> {
    let rest = href.strip_prefix(WIKILINK_URI_PREFIX)?;
    let (status_str, target) = rest.split_once('/')?;
    let status = match status_str {
        "missing" => WikiLinkStatus::Missing,
        "ambiguous" => WikiLinkStatus::Ambiguous(2),
        _ => WikiLinkStatus::Resolved,
    };
    let (name_part, frag_part) = match target.split_once('#') {
        Some((n, f)) => (n, Some(f)),
        None => (target, None),
    };
    let note_name = percent_decode(name_part);
    if note_name.is_empty() {
        return None;
    }
    let fragment = frag_part.map(|f| {
        if let Some(block) = f.strip_prefix('^') {
            WikiLinkFragment::Block(percent_decode(block))
        } else {
            WikiLinkFragment::Heading(percent_decode(f))
        }
    });
    let raw = serialize_wikilink(&note_name, fragment.as_ref());
    Some((
        WikiLinkToken {
            raw,
            note_name,
            fragment,
        },
        status,
    ))
}

/// Transform non-code `[[note#frag]]` spans into standard Markdown links pointing to
/// `collectives-wikilink://...` and hide trailing ` ^blockId` markers so `TextView::markdown`
/// renders clean clickable WikiLinks and clean paragraphs.
pub fn preprocess_markdown_for_text_view(
    source: &str,
    status_lookup: impl Fn(&str) -> WikiLinkStatus,
) -> String {
    let links = find_wikilinks_outside_code(source);
    let mut with_links = if links.is_empty() {
        source.to_string()
    } else {
        let mut out = String::with_capacity(source.len() + links.len() * 24);
        let mut last = 0usize;
        for span in links {
            out.push_str(&source[last..span.range.start]);
            let status = status_lookup(&span.token.note_name);
            let href = encode_wikilink_href(&span.token, status);
            let label = match status {
                WikiLinkStatus::Missing => format!("{} ⚠", span.token.note_name),
                WikiLinkStatus::Ambiguous(_) => format!("{} ⋯", span.token.note_name),
                WikiLinkStatus::Resolved => span.token.note_name.clone(),
            };
            out.push('[');
            out.push_str(&label);
            out.push_str("](");
            out.push_str(&href);
            out.push(')');
            last = span.range.end;
        }
        out.push_str(&source[last..]);
        out
    };

    // Strip trailing ` ^blockId` outside code blocks and preserve single newlines inside prose
    // paragraphs / blockquotes as CommonMark hard line breaks (`  \n`, Obsidian-style soft breaks)
    // so `TextView::markdown` renders distinct lines without collapsing them into spaces.
    let raw_lines: Vec<(&str, &str)> = with_links
        .split_inclusive('\n')
        .map(|raw_line| {
            if let Some(stripped) = raw_line.strip_suffix("\r\n") {
                (stripped, "\r\n")
            } else if let Some(stripped) = raw_line.strip_suffix('\n') {
                (stripped, "\n")
            } else {
                (raw_line, "")
            }
        })
        .collect();

    let frontmatter_end_idx = if raw_lines.len() >= 2 && raw_lines[0].0.trim() == "---" {
        (1..raw_lines.len()).find(|&idx| matches!(raw_lines[idx].0.trim(), "---" | "..."))
    } else {
        None
    };

    let mut cleaned = String::with_capacity(with_links.len() + raw_lines.len() * 2);
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 3usize;
    for (idx, &(line, nl)) in raw_lines.iter().enumerate() {
        if frontmatter_end_idx.is_some_and(|end| idx <= end) {
            cleaned.push_str(line);
            cleaned.push_str(nl);
            continue;
        }
        let trimmed = line.trim_start();
        if !in_fence && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            let fc = trimmed.chars().next().unwrap_or('`');
            let fl = trimmed.chars().take_while(|&c| c == fc).count();
            if fl >= 3 {
                in_fence = true;
                fence_char = fc;
                fence_len = fl;
            }
            cleaned.push_str(line);
            cleaned.push_str(nl);
            continue;
        } else if in_fence {
            if trimmed.starts_with(fence_char)
                && trimmed.chars().take_while(|&c| c == fence_char).count() >= fence_len
                && trimmed.trim_start_matches(fence_char).trim().is_empty()
            {
                in_fence = false;
            }
            cleaned.push_str(line);
            cleaned.push_str(nl);
            continue;
        }

        let stripped_line = if let Some(m) = BLOCK_ID_END_RE.find(line) {
            &line[..m.start()]
        } else {
            line
        };
        cleaned.push_str(stripped_line);
        if !nl.is_empty()
            && let Some(&(next_line, _)) = raw_lines.get(idx + 1)
            && should_preserve_single_newline_as_hard_break(stripped_line, next_line)
        {
            cleaned.push_str("  ");
        }
        cleaned.push_str(nl);
    }
    with_links.clear();
    cleaned
}

fn is_structural_markdown_line(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.starts_with("```")
        || trimmed.starts_with("~~~")
        || trimmed.starts_with('#')
        || trimmed.starts_with('|')
        || trimmed.starts_with('<')
    {
        return true;
    }
    let non_ws: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if non_ws.len() >= 3 && matches!(non_ws[0], '-' | '=' | '*' | '_') {
        let first = non_ws[0];
        if non_ws.iter().all(|&c| c == first) {
            return true;
        }
    }
    false
}

fn is_list_marker_start(trimmed: &str) -> bool {
    if trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed.starts_with("-\t")
        || trimmed.starts_with("*\t")
        || trimmed.starts_with("+\t")
    {
        return true;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 9 {
        let rest = &trimmed[digits..];
        if rest.starts_with(". ")
            || rest.starts_with(") ")
            || rest.starts_with(".\t")
            || rest.starts_with(")\t")
        {
            return true;
        }
    }
    false
}

fn strip_blockquote_markers(line: &str) -> (usize, &str) {
    let mut depth = 0usize;
    let mut rest = line.trim_start();
    while let Some(after) = rest.strip_prefix('>') {
        depth += 1;
        rest = after.trim_start();
    }
    (depth, rest)
}

fn should_preserve_single_newline_as_hard_break(line: &str, next_line: &str) -> bool {
    if line.ends_with("  ") || line.ends_with('\\') {
        return false;
    }
    let (cur_bq, cur_inner) = strip_blockquote_markers(line);
    let (next_bq, next_inner) = strip_blockquote_markers(next_line);
    if cur_bq != next_bq {
        return false;
    }
    if is_structural_markdown_line(cur_inner) || is_structural_markdown_line(next_inner) {
        return false;
    }
    if is_list_marker_start(next_inner) {
        return false;
    }
    true
}

/// Detect an open `[[query` autocomplete trigger before `cursor`.
pub fn detect_wikilink_autocomplete(text: &str, cursor: usize) -> Option<(usize, String)> {
    let pos = clamp_char_boundary(text, cursor);
    if is_inside_markdown_code(text, pos) {
        return None;
    }
    let (line_start, _) = line_bounds_at(text, pos);
    let before = &text[line_start..pos];
    let open = before.rfind("[[")?;
    let query = &before[open + 2..];
    if query.contains(']') {
        return None;
    }
    Some((line_start + open, query.to_string()))
}

/// Locate the 0-based line index of a `#heading` or `#^blockId` fragment inside `text`.
pub fn find_fragment_line(text: &str, fragment: &WikiLinkFragment) -> Option<usize> {
    match fragment {
        WikiLinkFragment::Block(target) => {
            for (idx, line) in text.lines().enumerate() {
                if let Some(cap) = BLOCK_FRAGMENT_LINE_RE.captures(line)
                    && &cap[1] == target
                {
                    return Some(idx);
                }
            }
            None
        }
        WikiLinkFragment::Heading(target) => {
            for (idx, line) in text.lines().enumerate() {
                if let Some(cap) = HEADING_LINE_RE.captures(line)
                    && cap[2].trim() == target
                {
                    return Some(idx);
                }
            }
            None
        }
    }
}

/// Extract trailing ` ^blockId` on a single line, if present.
pub fn extract_line_block_id(line: &str) -> Option<&str> {
    BLOCK_ID_END_RE
        .captures(line)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
}

/// Generate a unique 6-character `[a-z0-9]` block ID avoiding all `existing_ids`.
pub fn generate_block_id(existing_ids: &HashSet<String>) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut seed = uuid::Uuid::new_v4().as_u128();
    loop {
        let mut id = String::with_capacity(6);
        let mut v = seed;
        for _ in 0..6 {
            id.push(ALPHABET[(v % 36) as usize] as char);
            v /= 36;
        }
        if !existing_ids.contains(&id) {
            return id;
        }
        seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    }
}

/// Implement `Mod-Shift-L` (`copyBlockLink`): reuses existing ` ^id` on the caret line
/// or generates and appends a new 6-char ID, returning `(optional_doc_edit, wikilink_to_copy)`.
pub fn ensure_block_link(
    text: &str,
    cursor: usize,
    current_file_name: &str,
) -> Option<(Option<TextEditResult>, String)> {
    if current_file_name.trim().is_empty() {
        return None;
    }
    let pos = clamp_char_boundary(text, cursor);
    let (line_start, line_end) = line_bounds_at(text, pos);
    let line = &text[line_start..line_end];

    if let Some(existing) = extract_line_block_id(line) {
        return Some((None, format!("[[{current_file_name}#^{existing}]]")));
    }

    let existing_ids: HashSet<String> = BLOCK_ID_ANY_RE
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect();
    let id = generate_block_id(&existing_ids);
    let insert = format!(" ^{id}");
    let mut new_text = String::with_capacity(text.len() + insert.len());
    new_text.push_str(&text[..line_end]);
    new_text.push_str(&insert);
    new_text.push_str(&text[line_end..]);

    Some((
        Some(TextEditResult {
            new_text,
            new_selection: pos..pos,
            isolate_history: true,
        }),
        format!("[[{current_file_name}#^{id}]]"),
    ))
}

/// Truncate note content into the hover preview snippet (first 8 lines, max 700 chars).
pub fn format_preview_snippet(content: &str) -> String {
    let joined = content
        .lines()
        .take(PREVIEW_MAX_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    joined.chars().take(PREVIEW_MAX_CHARS).collect()
}

/// Bounded WikiLink resolution status & 30s TTL preview cache (`noteLinkServices.ts` parity).
#[derive(Debug, Default)]
pub struct WikiLinkCache {
    statuses: HashMap<(String, String), WikiLinkStatus>,
    previews: HashMap<String, (WikiLinkPreviewData, Instant)>,
    epoch: u64,
}

impl WikiLinkCache {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn invalidate(&mut self) {
        self.statuses.clear();
        self.previews.clear();
        self.epoch = self.epoch.wrapping_add(1);
    }

    pub fn get_status(&self, collection_id: &str, note_name: &str) -> Option<WikiLinkStatus> {
        self.statuses
            .get(&(collection_id.to_string(), note_name.to_string()))
            .copied()
    }

    pub fn set_status(&mut self, collection_id: &str, note_name: &str, status: WikiLinkStatus) {
        if self.statuses.len() >= MAX_CACHED_STATUSES
            && let Some(first_key) = self.statuses.keys().next().cloned()
        {
            self.statuses.remove(&first_key);
        }
        self.statuses
            .insert((collection_id.to_string(), note_name.to_string()), status);
    }

    pub fn get_preview(&mut self, key: &str) -> Option<WikiLinkPreviewData> {
        if let Some((data, cached_at)) = self.previews.get(key) {
            if cached_at.elapsed() < PREVIEW_TTL {
                return Some(data.clone());
            }
            self.previews.remove(key);
        }
        None
    }

    pub fn set_preview(&mut self, key: String, data: WikiLinkPreviewData) {
        if self.previews.len() >= MAX_CACHED_PREVIEWS
            && let Some(oldest_key) = self
                .previews
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(k, _)| k.clone())
        {
            self.previews.remove(&oldest_key);
        }
        self.previews.insert(key, (data, Instant::now()));
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_wikilinks() {
        let simple = parse_wikilink("[[Note]]").unwrap();
        assert_eq!(simple.note_name, "Note");
        assert_eq!(simple.fragment, None);

        let with_md = parse_wikilink("[[My Note.MD]]").unwrap();
        assert_eq!(with_md.note_name, "My Note");

        let heading = parse_wikilink("[[Note#Section One]]").unwrap();
        assert_eq!(
            heading.fragment,
            Some(WikiLinkFragment::Heading("Section One".into()))
        );

        let block = parse_wikilink("[[Note#^abc123]]").unwrap();
        assert_eq!(
            block.fragment,
            Some(WikiLinkFragment::Block("abc123".into()))
        );
        assert_eq!(
            serialize_wikilink(&block.note_name, block.fragment.as_ref()),
            "[[Note#^abc123]]"
        );

        assert!(parse_wikilink("[[]]").is_none());
        assert!(parse_wikilink("[[   ]]").is_none());
        assert!(parse_wikilink("[[#^abc]]").is_none());
    }

    #[test]
    fn excludes_wikilinks_inside_code_spans_and_fences() {
        let doc = "See [[Real]] and `[[InlineCode]]`\n```md\n[[Fenced]]\n```\nAnd [[After#H1]]";
        let links = find_wikilinks_outside_code(doc);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].token.note_name, "Real");
        assert_eq!(links[1].token.note_name, "After");
    }

    #[test]
    fn roundtrips_wikilink_href_and_preprocesses_markdown() {
        let md = preprocess_markdown_for_text_view("Open [[My Note#Part 1]] now ^abc123", |_| {
            WikiLinkStatus::Resolved
        });
        assert!(md.contains("[My Note](collectives-wikilink://resolved/"));
        assert!(!md.contains("^abc123"));

        let href_start = md.find(WIKILINK_URI_PREFIX).unwrap();
        let href_end = md[href_start..].find(')').unwrap() + href_start;
        let (decoded, status) = decode_wikilink_href(&md[href_start..href_end]).unwrap();
        assert_eq!(status, WikiLinkStatus::Resolved);
        assert_eq!(decoded.note_name, "My Note");
        assert_eq!(
            decoded.fragment,
            Some(WikiLinkFragment::Heading("Part 1".into()))
        );
    }

    #[test]
    fn generates_unique_block_ids_and_navigates_fragments() {
        let doc = "# Heading 1\nLine 2 ^abc123\n## Heading 2";
        assert_eq!(
            find_fragment_line(doc, &WikiLinkFragment::Block("abc123".into())),
            Some(1)
        );
        assert_eq!(
            find_fragment_line(doc, &WikiLinkFragment::Heading("Heading 2".into())),
            Some(2)
        );

        let (edit, link) = ensure_block_link("Plain line", 5, "Notes").unwrap();
        let edit = edit.unwrap();
        assert!(link.starts_with("[[Notes#^"));
        assert!(link.ends_with("]]"));
        assert!(edit.new_text.starts_with("Plain line ^"));
    }

    #[test]
    fn preserves_single_newlines_as_hard_breaks_without_breaking_code_tables_or_headings() {
        let md = "### Issue 1\n**Mô tả:** Dòng một\n**Giải quyết:** Dòng hai\n\n> Trích dẫn 1\n> Trích dẫn 2\n\n```rs\nlet a = 1;\nlet b = 2;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nTitle\n=====\n\n- item 1\n- item 2";
        let out = preprocess_markdown_for_text_view(md, |_| WikiLinkStatus::Resolved);
        assert!(out.contains("**Mô tả:** Dòng một  \n**Giải quyết:** Dòng hai"));
        assert!(out.contains("> Trích dẫn 1  \n> Trích dẫn 2"));
        assert!(out.contains("### Issue 1\n**Mô tả:**"));
        assert!(out.contains("```rs\nlet a = 1;\nlet b = 2;\n```"));
        assert!(out.contains("| A | B |\n|---|---|\n| 1 | 2 |"));
        assert!(out.contains("Title\n====="));
        assert!(out.contains("- item 1\n- item 2"));
    }
}
