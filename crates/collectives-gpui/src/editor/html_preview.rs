//! Standalone `.html` / `.htm` sandboxed Read preview (`TASK-135`, `TASK-139`, `TASK-165`)
//! with embedded CSS styling (`<style>` blocks, inline `style="..."` attributes, CSS custom
//! properties `var(--...)`, selector matching & specificity cascade), interactive `<details>`,
//! styled tables, linear gradients, shadows, flexbox/grid layouts, and inline `<svg>`.
//!
//! Security & mode invariants:
//! - Active ONLY when `is_html_preview_mode(file_kind, path, mode)` is `true`
//!   (standalone `.html`/`.htm` in `EditorMode::View`).
//! - Standalone HTML skips `EditorMode::EditRender` entirely.
//! - HTML inside Markdown documents is NEVER rendered by this module.
//! - Strips `<script>`, `<iframe>`, `<object>`, `<embed>`, inline `on*=` handlers, and
//!   `javascript:` URLs to uphold the `sandbox=""` no-script contract.

use crate::types::{DocumentFileKind, EditorMode, is_html_preview_mode};
use gpui_kit::{
    AnyElement, BoxShadow, FontWeight, Hsla, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, div, hsla, img, linear_color_stop, linear_gradient, px, rgb, rgba,
};
use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

static STRIP_BLOCK_RES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        "head", "style", "script", "noscript", "iframe", "object", "embed",
    ]
    .into_iter()
    .map(|tag| Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap())
    .collect()
});
static SELF_CLOSING_UNSAFE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(script|iframe|object|embed|meta|link)\b[^>]*/?>").unwrap()
});
static EVENT_ATTR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).unwrap());
static JAVASCRIPT_HREF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)(href|src)\s*=\s*["']\s*javascript:[^"']*["']"#).unwrap());
static CSS_COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)/\*.*?\*/").unwrap());
static VAR_FN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"var\(\s*(--[a-zA-Z0-9_-]+)\s*(?:,\s*([^)]+))?\)").unwrap());
static REPEAT_COLS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)repeat\(\s*(\d+)\s*,").unwrap());
static MINMAX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)minmax\(\s*([0-9.]+)px").unwrap());

/// Sanitize standalone HTML for safe script-free rendering (`sandbox=""` parity).
/// Strips `<head>`, `<style>`, `<script>`, `<iframe>`, `<object>`, `<embed>`, inline `on*=`
/// handlers, and `javascript:` URLs so unsafe content never executes and CSS never leaks as text.
pub fn sanitize_html_for_sandbox(raw_html: &str) -> String {
    let mut current = raw_html.to_string();
    for re in STRIP_BLOCK_RES.iter() {
        current = re.replace_all(&current, "").into_owned();
    }
    let step2 = SELF_CLOSING_UNSAFE_RE.replace_all(&current, "");
    let step3 = EVENT_ATTR_RE.replace_all(&step2, "");
    let step4 = JAVASCRIPT_HREF_RE.replace_all(&step3, "");
    step4.into_owned()
}

/// Sanitize an HTML fragment while preserving `<style>` blocks for our embedded CSS renderer.
fn sanitize_html_preserving_styles(raw_html: &str) -> String {
    let mut current = raw_html.to_string();
    for tag in ["script", "noscript", "iframe", "object", "embed"] {
        let re = Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap();
        current = re.replace_all(&current, "").into_owned();
    }
    let step2 = SELF_CLOSING_UNSAFE_RE.replace_all(&current, "");
    let step3 = EVENT_ATTR_RE.replace_all(&step2, "");
    let step4 = JAVASCRIPT_HREF_RE.replace_all(&step3, "");
    step4.into_owned()
}

// ============================================================================
// CSS Parser & Selector Matcher
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct CssDeclaration {
    property: String,
    value: String,
    important: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Specificity(u16, u16, u16); // (id, class/attr/pseudo, element)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    AdjacentSibling,
}

#[derive(Debug, Clone, Default)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    universal: bool,
    pseudo_root: bool,
    pseudo_first_child: bool,
    pseudo_last_child: bool,
    attr_name: Option<String>,
}

impl SimpleSelector {
    fn specificity(&self) -> Specificity {
        let ids = u16::from(self.id.is_some());
        let classes = self.classes.len() as u16
            + u16::from(self.pseudo_root)
            + u16::from(self.pseudo_first_child)
            + u16::from(self.pseudo_last_child)
            + u16::from(self.attr_name.is_some());
        let tags = u16::from(self.tag.is_some());
        Specificity(ids, classes, tags)
    }
}

#[derive(Debug, Clone)]
struct CompoundSelector {
    /// Rightmost is the last element; each preceding entry pairs with the combinator to its right.
    parts: Vec<(SimpleSelector, Option<Combinator>)>,
    specificity: Specificity,
}

#[derive(Debug, Clone)]
struct CssRule {
    selector: CompoundSelector,
    declarations: Vec<CssDeclaration>,
    order: usize,
}

fn parse_css_stylesheet(css: &str) -> Vec<CssRule> {
    let cleaned = CSS_COMMENT_RE.replace_all(css, "");
    let mut rules = Vec::new();
    let mut order = 0usize;
    parse_css_block(&cleaned, &mut rules, &mut order);
    rules
}

fn parse_css_block(input: &str, rules: &mut Vec<CssRule>, order: &mut usize) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let header_start = i;
        while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'}' {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'}' {
            break;
        }
        let header = input[header_start..i].trim();
        i += 1; // skip '{'
        let body_start = i;
        let mut depth = 1usize;
        while i < bytes.len() && depth > 0 {
            if bytes[i] == b'{' {
                depth += 1;
            } else if bytes[i] == b'}' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            i += 1;
        }
        let body = &input[body_start..i.min(bytes.len())];
        if i < bytes.len() {
            i += 1; // skip '}'
        }

        if header.starts_with('@') {
            // Skip @keyframes/@font-face/@media (could recurse into @media screen/all if desired)
            if header.to_ascii_lowercase().starts_with("@media")
                && !header.to_ascii_lowercase().contains("print")
            {
                parse_css_block(body, rules, order);
            }
            continue;
        }

        let declarations = parse_css_declarations(body);
        if declarations.is_empty() {
            continue;
        }
        for sel_raw in split_top_level(header, ',') {
            let sel_trimmed = sel_raw.trim();
            if sel_trimmed.is_empty() {
                continue;
            }
            if let Some(selector) = parse_compound_selector(sel_trimmed) {
                rules.push(CssRule {
                    selector,
                    declarations: declarations.clone(),
                    order: *order,
                });
                *order += 1;
            }
        }
    }
}

fn split_top_level(s: &str, delim: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            c if c == delim && paren == 0 && bracket == 0 => {
                out.push(&s[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn parse_css_declarations(raw: &str) -> Vec<CssDeclaration> {
    let mut out = Vec::new();
    for part in split_top_level(raw, ';') {
        let trimmed = part.trim();
        let Some((prop, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let property = prop.trim().to_ascii_lowercase();
        if property.is_empty() {
            continue;
        }
        let mut value = val_raw.trim().to_string();
        let important = if let Some(stripped) = value.strip_suffix("!important") {
            value = stripped.trim().to_string();
            true
        } else {
            false
        };
        out.push(CssDeclaration {
            property,
            value,
            important,
        });
    }
    out
}

fn parse_compound_selector(raw: &str) -> Option<CompoundSelector> {
    let mut tokens: Vec<(String, Option<Combinator>)> = Vec::new();
    let mut current = String::new();
    let mut pending_comb: Option<Combinator> = None;
    let mut bracket = false;

    for ch in raw.chars() {
        if ch == '[' {
            bracket = true;
            current.push(ch);
            continue;
        }
        if ch == ']' {
            bracket = false;
            current.push(ch);
            continue;
        }
        if bracket {
            current.push(ch);
            continue;
        }
        match ch {
            '>' => {
                if !current.is_empty() {
                    tokens.push((std::mem::take(&mut current), pending_comb.take()));
                }
                pending_comb = Some(Combinator::Child);
            }
            '+' => {
                if !current.is_empty() {
                    tokens.push((std::mem::take(&mut current), pending_comb.take()));
                }
                pending_comb = Some(Combinator::AdjacentSibling);
            }
            '~' => {
                if !current.is_empty() {
                    tokens.push((std::mem::take(&mut current), pending_comb.take()));
                }
                pending_comb = Some(Combinator::AdjacentSibling);
            }
            c if c.is_ascii_whitespace() => {
                if !current.is_empty() {
                    tokens.push((std::mem::take(&mut current), pending_comb.take()));
                }
                if pending_comb.is_none() {
                    pending_comb = Some(Combinator::Descendant);
                }
            }
            _ => {
                current.push(ch);
            }
        }
    }
    if !current.is_empty() {
        tokens.push((current, pending_comb));
    }
    if tokens.is_empty() {
        return None;
    }

    let mut parts = Vec::with_capacity(tokens.len());
    let mut total = Specificity::default();
    for (idx, (tok, _)) in tokens.iter().enumerate() {
        let simple = parse_simple_selector(tok)?;
        let sp = simple.specificity();
        total.0 = total.0.saturating_add(sp.0);
        total.1 = total.1.saturating_add(sp.1);
        total.2 = total.2.saturating_add(sp.2);
        let comb_to_next = tokens.get(idx + 1).and_then(|(_, c)| *c);
        parts.push((simple, comb_to_next));
    }

    Some(CompoundSelector {
        parts,
        specificity: total,
    })
}

fn parse_simple_selector(tok: &str) -> Option<SimpleSelector> {
    if tok.is_empty() {
        return None;
    }
    let mut sel = SimpleSelector::default();
    let chars: Vec<char> = tok.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                sel.universal = true;
                i += 1;
            }
            '.' => {
                i += 1;
                let start = i;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | ':' | '[') {
                    i += 1;
                }
                let cls: String = chars[start..i].iter().collect();
                if !cls.is_empty() {
                    sel.classes.push(cls);
                }
            }
            '#' => {
                i += 1;
                let start = i;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | ':' | '[') {
                    i += 1;
                }
                let id: String = chars[start..i].iter().collect();
                if !id.is_empty() {
                    sel.id = Some(id);
                }
            }
            ':' => {
                i += 1;
                if i < chars.len() && chars[i] == ':' {
                    return None; // pseudo-element
                }
                let start = i;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | ':' | '[') {
                    i += 1;
                }
                let pseudo: String = chars[start..i].iter().collect();
                match pseudo.to_ascii_lowercase().as_str() {
                    "root" => sel.pseudo_root = true,
                    "first-child" => sel.pseudo_first_child = true,
                    "last-child" => sel.pseudo_last_child = true,
                    "hover" | "focus" | "active" => return None,
                    _ => {}
                }
            }
            '[' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i] != ']' {
                    i += 1;
                }
                let attr: String = chars[start..i].iter().collect();
                let name = attr
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if !name.is_empty() {
                    sel.attr_name = Some(name);
                }
                if i < chars.len() {
                    i += 1;
                }
            }
            _ => {
                let start = i;
                while i < chars.len() && !matches!(chars[i], '.' | '#' | ':' | '[') {
                    i += 1;
                }
                let tag: String = chars[start..i].iter().collect();
                if !tag.is_empty() {
                    sel.tag = Some(tag.to_ascii_lowercase());
                }
            }
        }
    }
    Some(sel)
}

#[derive(Debug, Clone)]
struct ElementContext {
    tag: String,
    id: Option<String>,
    classes: Vec<String>,
    attrs: HashMap<String, String>,
    is_first_child: bool,
    is_last_child: bool,
}

impl ElementContext {
    fn matches_simple(&self, sel: &SimpleSelector) -> bool {
        if sel.pseudo_root && self.tag != "html" {
            return false;
        }
        if let Some(tag) = &sel.tag
            && self.tag != *tag
        {
            return false;
        }
        if let Some(id) = &sel.id
            && self.id.as_deref() != Some(id.as_str())
        {
            return false;
        }
        for cls in &sel.classes {
            if !self.classes.iter().any(|c| c == cls) {
                return false;
            }
        }
        if sel.pseudo_first_child && !self.is_first_child {
            return false;
        }
        if sel.pseudo_last_child && !self.is_last_child {
            return false;
        }
        if let Some(attr) = &sel.attr_name
            && !self.attrs.contains_key(attr)
        {
            return false;
        }
        true
    }
}

fn matches_compound(
    selector: &CompoundSelector,
    ancestors: &[ElementContext],
    prev_sibling: Option<&ElementContext>,
) -> bool {
    let Some(last_el) = ancestors.last() else {
        return false;
    };
    let mut part_idx = selector.parts.len() as isize - 1;
    let mut anc_idx = ancestors.len() as isize - 1;

    if !last_el.matches_simple(&selector.parts[part_idx as usize].0) {
        return false;
    }
    part_idx -= 1;

    while part_idx >= 0 {
        let (ref simple, comb_to_next) = selector.parts[part_idx as usize];
        match comb_to_next.unwrap_or(Combinator::Descendant) {
            Combinator::Child => {
                anc_idx -= 1;
                if anc_idx < 0 || !ancestors[anc_idx as usize].matches_simple(simple) {
                    return false;
                }
            }
            Combinator::AdjacentSibling => {
                let Some(prev) = prev_sibling else {
                    return false;
                };
                if !prev.matches_simple(simple) {
                    return false;
                }
            }
            Combinator::Descendant => {
                let mut found = false;
                let mut scan = anc_idx - 1;
                while scan >= 0 {
                    if ancestors[scan as usize].matches_simple(simple) {
                        anc_idx = scan;
                        found = true;
                        break;
                    }
                    scan -= 1;
                }
                if !found {
                    return false;
                }
            }
        }
        part_idx -= 1;
    }
    true
}

// ============================================================================
// Computed Style & Value Parsers
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DisplayMode {
    None,
    #[default]
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    Table,
    TableSection,
    TableRow,
    TableCell,
}

#[derive(Debug, Clone)]
struct GradientSpec {
    angle_deg: f32,
    from: Hsla,
    to: Hsla,
}

#[derive(Debug, Clone, Default)]
struct ComputedStyle {
    display: DisplayMode,
    color: Option<Hsla>,
    background_color: Option<Hsla>,
    background_gradient: Option<GradientSpec>,
    font_size: Option<f32>,
    font_weight: Option<FontWeight>,
    font_italic: bool,
    font_mono: bool,
    text_uppercase: bool,
    text_align: Option<String>,
    line_height_ratio: Option<f32>,
    letter_spacing_px: Option<f32>,
    margin_top: Option<f32>,
    margin_right: Option<f32>,
    margin_bottom: Option<f32>,
    margin_left: Option<f32>,
    margin_auto_x: bool,
    padding_top: Option<f32>,
    padding_right: Option<f32>,
    padding_bottom: Option<f32>,
    padding_left: Option<f32>,
    width_px: Option<f32>,
    width_pct: Option<f32>,
    height_px: Option<f32>,
    max_width_px: Option<f32>,
    min_width_px: Option<f32>,
    border_width: Option<f32>,
    border_bottom_width: Option<f32>,
    border_left_width: Option<f32>,
    border_color: Option<Hsla>,
    border_left_color: Option<Hsla>,
    border_radius: Option<f32>,
    border_radius_tl_bl: Option<(f32, f32)>,
    box_shadow: Vec<BoxShadow>,
    flex_wrap: bool,
    flex_row: bool,
    justify_content: Option<String>,
    align_items: Option<String>,
    gap_x: Option<f32>,
    gap_y: Option<f32>,
    grid_cols: Option<u16>,
    grid_auto_minmax_px: Option<f32>,
    opacity: Option<f32>,
    overflow_hidden: bool,
    vars: HashMap<String, String>,
}

fn default_display_for_tag(tag: &str) -> DisplayMode {
    match tag {
        "head" | "style" | "script" | "meta" | "link" | "title" => DisplayMode::None,
        "span" | "a" | "strong" | "b" | "em" | "i" | "code" | "kbd" | "small" | "mark" | "abbr"
        | "cite" | "sub" | "sup" | "br" => DisplayMode::Inline,
        "table" => DisplayMode::Table,
        "thead" | "tbody" | "tfoot" => DisplayMode::TableSection,
        "tr" => DisplayMode::TableRow,
        "th" | "td" => DisplayMode::TableCell,
        _ => DisplayMode::Block,
    }
}

fn resolve_css_vars(raw: &str, vars: &HashMap<String, String>) -> String {
    let mut out = raw.to_string();
    for _ in 0..6 {
        let next = VAR_FN_RE
            .replace_all(&out, |caps: &regex::Captures| {
                let name = &caps[1];
                if let Some(v) = vars.get(name) {
                    v.clone()
                } else if let Some(fb) = caps.get(2) {
                    fb.as_str().trim().to_string()
                } else {
                    String::new()
                }
            })
            .into_owned();
        if next == out {
            break;
        }
        out = next;
    }
    out
}

fn parse_length_px(raw: &str, base_font: f32) -> Option<f32> {
    let t = raw.trim().to_ascii_lowercase();
    if t == "0" {
        return Some(0.0);
    }
    if let Some(n) = t.strip_suffix("px") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    }
    if let Some(n) = t.strip_suffix("rem") {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| v * 16.0)
            .filter(|v| v.is_finite());
    }
    if let Some(n) = t.strip_suffix("em") {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| v * base_font)
            .filter(|v| v.is_finite());
    }
    None
}

fn parse_box_edges(
    raw: &str,
    base_font: f32,
) -> (Option<f32>, Option<f32>, Option<f32>, Option<f32>, bool) {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    let parse_one = |s: &str| {
        if s.eq_ignore_ascii_case("auto") {
            (None, true)
        } else {
            (parse_length_px(s, base_font), false)
        }
    };
    match parts.as_slice() {
        [a] => {
            let (v, auto) = parse_one(a);
            (v, v, v, v, auto)
        }
        [v, h] => {
            let (vp, _) = parse_one(v);
            let (hp, h_auto) = parse_one(h);
            (vp, hp, vp, hp, h_auto)
        }
        [t, h, b] => {
            let (tp, _) = parse_one(t);
            let (hp, h_auto) = parse_one(h);
            let (bp, _) = parse_one(b);
            (tp, hp, bp, hp, h_auto)
        }
        [t, r, b, l, ..] => {
            let (tp, _) = parse_one(t);
            let (rp, r_auto) = parse_one(r);
            let (bp, _) = parse_one(b);
            let (lp, l_auto) = parse_one(l);
            (tp, rp, bp, lp, r_auto && l_auto)
        }
        _ => (None, None, None, None, false),
    }
}

fn parse_css_color(raw: &str) -> Option<Hsla> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "transparent" {
        return Some(hsla(0.0, 0.0, 0.0, 0.0));
    }
    if s == "white" {
        return Some(rgb(0xffffff).into());
    }
    if s == "black" {
        return Some(rgb(0x000000).into());
    }
    if let Some(hex) = s.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let val = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                Some(rgb(val).into())
            }
            6 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                Some(rgb(val).into())
            }
            8 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                Some(rgba(val).into())
            }
            _ => None,
        };
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|r| r.strip_suffix(')'))
    {
        let nums: Vec<&str> = inner
            .split([',', '/'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if nums.len() >= 3 {
            let r = nums[0].parse::<f32>().ok()?.clamp(0.0, 255.0) as u32;
            let g = nums[1].parse::<f32>().ok()?.clamp(0.0, 255.0) as u32;
            let b = nums[2].parse::<f32>().ok()?.clamp(0.0, 255.0) as u32;
            let a = nums
                .get(3)
                .and_then(|x| x.parse::<f32>().ok())
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let a_u8 = (a * 255.0).round() as u32;
            return Some(rgba((r << 24) | (g << 16) | (b << 8) | a_u8).into());
        }
    }
    None
}

fn parse_linear_gradient(raw: &str) -> Option<GradientSpec> {
    let lower = raw.trim().to_ascii_lowercase();
    let start_idx = lower.find("linear-gradient(")?;
    let inner_start = start_idx + "linear-gradient(".len();
    let mut depth = 1usize;
    let mut end_idx = inner_start;
    for (offset, ch) in raw[inner_start..].char_indices() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                end_idx = inner_start + offset;
                break;
            }
        }
    }
    let inner = &raw[inner_start..end_idx];
    let args = split_top_level(inner, ',');
    if args.len() < 2 {
        return None;
    }
    let mut angle_deg = 180.0_f32;
    let mut stop_start = 0usize;
    let first = args[0].trim().to_ascii_lowercase();
    if let Some(deg) = first.strip_suffix("deg") {
        if let Ok(a) = deg.trim().parse::<f32>() {
            angle_deg = a;
            stop_start = 1;
        }
    } else if first.starts_with("to ") {
        angle_deg = match first.as_str() {
            "to right" => 90.0,
            "to left" => 270.0,
            "to top" => 0.0,
            "to bottom" => 180.0,
            "to bottom right" => 135.0,
            _ => 180.0,
        };
        stop_start = 1;
    }
    let mut colors = Vec::new();
    for arg in &args[stop_start..] {
        let color_tok = arg.split_whitespace().next().unwrap_or("");
        // Preserve rgb(...)/rgba(...) which may contain spaces inside parentheses
        let candidate = if arg.trim().to_ascii_lowercase().starts_with("rgb") {
            arg.trim()
                .find(')')
                .map(|p| &arg.trim()[..=p])
                .unwrap_or(color_tok)
        } else {
            color_tok
        };
        if let Some(c) = parse_css_color(candidate) {
            colors.push(c);
        }
    }
    let from = *colors.first()?;
    let to = *colors.last()?;
    Some(GradientSpec {
        angle_deg,
        from,
        to,
    })
}

fn parse_box_shadow(raw: &str) -> Vec<BoxShadow> {
    if raw.trim().eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in split_top_level(raw, ',') {
        let trimmed = part.trim();
        let mut color = rgba(0x00000024).into();
        let mut lengths = Vec::new();
        for tok in trimmed.split_whitespace() {
            if let Some(c) = parse_css_color(tok) {
                color = c;
            } else if let Some(len) = parse_length_px(tok, 14.0) {
                lengths.push(len);
            }
        }
        // Extract rgba(...) color if it had internal spaces
        if let Some(pos) = trimmed.to_ascii_lowercase().find("rgb")
            && let Some(end) = trimmed[pos..].find(')')
            && let Some(c) = parse_css_color(&trimmed[pos..=pos + end])
        {
            color = c;
        }
        if lengths.len() >= 2 {
            let ox = lengths[0];
            let oy = lengths[1];
            let blur = lengths.get(2).copied().unwrap_or(0.0);
            let spread = lengths.get(3).copied().unwrap_or(0.0);
            out.push(
                BoxShadow::new(px(ox), px(oy), color)
                    .blur_radius(px(blur))
                    .spread_radius(px(spread)),
            );
        }
    }
    out
}

fn compute_style(
    tag: &str,
    ancestors: &[ElementContext],
    prev_sibling: Option<&ElementContext>,
    parent_style: &ComputedStyle,
    rules: &[CssRule],
    inline_style: Option<&str>,
) -> ComputedStyle {
    let mut style = ComputedStyle {
        display: default_display_for_tag(tag),
        color: parent_style.color,
        font_size: parent_style.font_size,
        font_weight: parent_style.font_weight,
        font_italic: parent_style.font_italic,
        font_mono: parent_style.font_mono,
        text_uppercase: parent_style.text_uppercase,
        text_align: parent_style.text_align.clone(),
        line_height_ratio: parent_style.line_height_ratio,
        letter_spacing_px: parent_style.letter_spacing_px,
        vars: parent_style.vars.clone(),
        ..Default::default()
    };

    // Apply semantic tag defaults before author CSS
    match tag {
        "h1" => {
            style.font_size = Some(26.0);
            style.font_weight = Some(FontWeight::BOLD);
        }
        "h2" => {
            style.font_size = Some(19.0);
            style.font_weight = Some(FontWeight::BOLD);
        }
        "h3" => {
            style.font_size = Some(16.0);
            style.font_weight = Some(FontWeight::SEMIBOLD);
        }
        "strong" | "b" | "th" => style.font_weight = Some(FontWeight::BOLD),
        "em" | "i" => style.font_italic = true,
        "code" | "kbd" | "pre" => style.font_mono = true,
        _ => {}
    }

    // Collect matching stylesheet declarations sorted by (important, specificity, source order)
    let mut matched: Vec<(bool, Specificity, usize, &CssDeclaration)> = Vec::new();
    for rule in rules {
        if matches_compound(&rule.selector, ancestors, prev_sibling) {
            for decl in &rule.declarations {
                matched.push((decl.important, rule.selector.specificity, rule.order, decl));
            }
        }
    }
    matched.sort_by_key(|(imp, sp, ord, _)| (*imp, *sp, *ord));

    let inline_decls = inline_style.map(parse_css_declarations).unwrap_or_default();

    // Pass 1: resolve custom properties (`--*`) so `var()` works in the same rule
    for (_, _, _, decl) in &matched {
        if decl.property.starts_with("--") {
            style.vars.insert(decl.property.clone(), decl.value.clone());
        }
    }
    for decl in &inline_decls {
        if decl.property.starts_with("--") {
            style.vars.insert(decl.property.clone(), decl.value.clone());
        }
    }

    // Pass 2: apply all non-custom declarations
    let mut apply = |decl: &CssDeclaration| {
        if decl.property.starts_with("--") {
            return;
        }
        let val = resolve_css_vars(&decl.value, &style.vars);
        let base_font = style.font_size.unwrap_or(14.0);
        match decl.property.as_str() {
            "display" => {
                style.display = match val.trim().to_ascii_lowercase().as_str() {
                    "none" => DisplayMode::None,
                    "block" => DisplayMode::Block,
                    "inline" => DisplayMode::Inline,
                    "inline-block" => DisplayMode::InlineBlock,
                    "flex" => DisplayMode::Flex,
                    "inline-flex" => DisplayMode::InlineFlex,
                    "grid" => DisplayMode::Grid,
                    "table" => DisplayMode::Table,
                    _ => style.display,
                };
            }
            "color" => {
                if let Some(c) = parse_css_color(&val) {
                    style.color = Some(c);
                }
            }
            "background" | "background-color" => {
                if let Some(g) = parse_linear_gradient(&val) {
                    style.background_gradient = Some(g);
                } else if let Some(c) = parse_css_color(&val) {
                    style.background_color = Some(c);
                    style.background_gradient = None;
                }
            }
            "font-size" => {
                if let Some(px_val) = parse_length_px(&val, base_font) {
                    style.font_size = Some(px_val.clamp(9.0, 64.0));
                }
            }
            "font-weight" => {
                style.font_weight = match val.trim().to_ascii_lowercase().as_str() {
                    "normal" | "400" => Some(FontWeight::NORMAL),
                    "500" => Some(FontWeight::MEDIUM),
                    "600" | "semibold" => Some(FontWeight::SEMIBOLD),
                    "bold" | "700" | "800" | "900" => Some(FontWeight::BOLD),
                    "300" | "light" => Some(FontWeight::LIGHT),
                    _ => style.font_weight,
                };
            }
            "font-style" => {
                style.font_italic = val.trim().eq_ignore_ascii_case("italic");
            }
            "font-family" => {
                let lower = val.to_ascii_lowercase();
                if lower.contains("mono") || lower.contains("consolas") || lower.contains("courier")
                {
                    style.font_mono = true;
                }
            }
            "text-transform" => {
                style.text_uppercase = val.trim().eq_ignore_ascii_case("uppercase");
            }
            "text-align" => {
                style.text_align = Some(val.trim().to_ascii_lowercase());
            }
            "line-height" => {
                if let Ok(ratio) = val.trim().parse::<f32>() {
                    style.line_height_ratio = Some(ratio.clamp(1.0, 3.0));
                } else if let Some(lpx) = parse_length_px(&val, base_font) {
                    style.line_height_ratio = Some((lpx / base_font.max(1.0)).clamp(1.0, 3.0));
                }
            }
            "letter-spacing" => {
                style.letter_spacing_px = parse_length_px(&val, base_font);
            }
            "margin" => {
                let (t, r, b, l, auto_x) = parse_box_edges(&val, base_font);
                style.margin_top = t;
                style.margin_right = r;
                style.margin_bottom = b;
                style.margin_left = l;
                style.margin_auto_x = auto_x;
            }
            "margin-top" => style.margin_top = parse_length_px(&val, base_font),
            "margin-right" => style.margin_right = parse_length_px(&val, base_font),
            "margin-bottom" => style.margin_bottom = parse_length_px(&val, base_font),
            "margin-left" => style.margin_left = parse_length_px(&val, base_font),
            "padding" => {
                let (t, r, b, l, _) = parse_box_edges(&val, base_font);
                style.padding_top = t;
                style.padding_right = r;
                style.padding_bottom = b;
                style.padding_left = l;
            }
            "padding-top" => style.padding_top = parse_length_px(&val, base_font),
            "padding-right" => style.padding_right = parse_length_px(&val, base_font),
            "padding-bottom" => style.padding_bottom = parse_length_px(&val, base_font),
            "padding-left" => style.padding_left = parse_length_px(&val, base_font),
            "width" => {
                if let Some(pct) = val.trim().strip_suffix('%') {
                    style.width_pct = pct
                        .trim()
                        .parse::<f32>()
                        .ok()
                        .map(|p| (p / 100.0).clamp(0.0, 1.0));
                } else {
                    style.width_px = parse_length_px(&val, base_font);
                }
            }
            "height" => {
                if let Some(h) = parse_length_px(&val, base_font) {
                    style.height_px = Some(h);
                }
            }
            "max-width" => style.max_width_px = parse_length_px(&val, base_font),
            "min-width" => style.min_width_px = parse_length_px(&val, base_font),
            "border" => {
                if val.trim().eq_ignore_ascii_case("none") || val.trim() == "0" {
                    style.border_width = Some(0.0);
                } else {
                    for tok in val.split_whitespace() {
                        if let Some(w) = parse_length_px(tok, base_font) {
                            style.border_width = Some(w);
                        } else if let Some(c) = parse_css_color(tok) {
                            style.border_color = Some(c);
                        }
                    }
                    if let Some(pos) = val.to_ascii_lowercase().find("rgb")
                        && let Some(end) = val[pos..].find(')')
                        && let Some(c) = parse_css_color(&val[pos..=pos + end])
                    {
                        style.border_color = Some(c);
                    }
                }
            }
            "border-bottom" => {
                if val.trim() == "0" || val.trim().eq_ignore_ascii_case("none") {
                    style.border_bottom_width = Some(0.0);
                } else {
                    for tok in val.split_whitespace() {
                        if let Some(w) = parse_length_px(tok, base_font) {
                            style.border_bottom_width = Some(w);
                        } else if let Some(c) = parse_css_color(tok) {
                            style.border_color = Some(c);
                        }
                    }
                }
            }
            "border-bottom-width" => style.border_bottom_width = parse_length_px(&val, base_font),
            "border-left" => {
                for tok in val.split_whitespace() {
                    if let Some(w) = parse_length_px(tok, base_font) {
                        style.border_left_width = Some(w);
                    } else if let Some(c) = parse_css_color(tok) {
                        style.border_left_color = Some(c);
                    }
                }
            }
            "border-radius" => {
                let parts: Vec<&str> = val.split_whitespace().collect();
                if parts.len() == 4 {
                    let tl = parse_length_px(parts[0], base_font).unwrap_or(0.0);
                    let tr = parse_length_px(parts[1], base_font).unwrap_or(0.0);
                    let br = parse_length_px(parts[2], base_font).unwrap_or(0.0);
                    let bl = parse_length_px(parts[3], base_font).unwrap_or(0.0);
                    if (tl - 0.0).abs() < 0.01 && (bl - 0.0).abs() < 0.01 && tr > 0.0 {
                        style.border_radius_tl_bl = Some((tr, br));
                    } else {
                        style.border_radius = Some(tl.max(tr));
                    }
                } else if let Some(r) = parse_length_px(&val, base_font) {
                    style.border_radius = Some(r.min(999.0));
                }
            }
            "box-shadow" => style.box_shadow = parse_box_shadow(&val),
            "flex-direction" => {
                style.flex_row = val.trim().eq_ignore_ascii_case("row");
            }
            "flex-wrap" => {
                style.flex_wrap = val.trim().to_ascii_lowercase().starts_with("wrap");
            }
            "justify-content" => style.justify_content = Some(val.trim().to_ascii_lowercase()),
            "align-items" => style.align_items = Some(val.trim().to_ascii_lowercase()),
            "gap" => {
                let parts: Vec<&str> = val.split_whitespace().collect();
                if let Some(g) = parts.first().and_then(|s| parse_length_px(s, base_font)) {
                    style.gap_y = Some(g);
                    style.gap_x = parts
                        .get(1)
                        .and_then(|s| parse_length_px(s, base_font))
                        .or(Some(g));
                }
            }
            "grid-template-columns" => {
                if let Some(caps) = REPEAT_COLS_RE.captures(&val)
                    && let Ok(n) = caps[1].parse::<u16>()
                {
                    style.grid_cols = Some(n.max(1));
                } else if let Some(caps) = MINMAX_RE.captures(&val)
                    && let Ok(min_px) = caps[1].parse::<f32>()
                {
                    style.grid_auto_minmax_px = Some(min_px.max(60.0));
                }
            }
            "opacity" => {
                if let Ok(o) = val.trim().parse::<f32>() {
                    style.opacity = Some(o.clamp(0.0, 1.0));
                }
            }
            "overflow" => {
                let lower = val.to_ascii_lowercase();
                if lower.contains("hidden") {
                    style.overflow_hidden = true;
                }
            }
            _ => {}
        }
    };

    for (_, _, _, decl) in matched {
        apply(decl);
    }
    for decl in &inline_decls {
        apply(decl);
    }
    style
}

// ============================================================================
// Parsed Styled HTML Document Tree
// ============================================================================

#[derive(Debug, Clone)]
enum StyledNode {
    Text {
        text: String,
        style: ComputedStyle,
    },
    Svg {
        svg_bytes: Arc<Vec<u8>>,
        height_px: f32,
        style: ComputedStyle,
    },
    Element {
        node_id: usize,
        tag: String,
        style: ComputedStyle,
        children: Vec<StyledNode>,
    },
}

/// Cached parsed & CSS-cascaded HTML document ready for fast GPUI rendering.
#[derive(Debug, Clone)]
pub struct ParsedHtmlDocument {
    root_style: ComputedStyle,
    body_style: ComputedStyle,
    children: Vec<StyledNode>,
    initially_open_details: HashSet<usize>,
}

impl ParsedHtmlDocument {
    pub fn parse(raw_html: &str) -> Self {
        let safe_html = sanitize_html_preserving_styles(raw_html);
        let dom = parse_document(RcDom::default(), ParseOpts::default())
            .from_utf8()
            .one(safe_html.as_bytes());

        let mut css_chunks = Vec::new();
        collect_style_blocks(&dom.document, &mut css_chunks);
        let combined_css = css_chunks.join("\n");
        let rules = parse_css_stylesheet(&combined_css);

        let mut next_id = 1usize;
        let mut initially_open = HashSet::new();
        let mut root_style = ComputedStyle {
            color: Some(rgb(0x152033).into()),
            font_size: Some(14.0),
            line_height_ratio: Some(1.5),
            ..Default::default()
        };
        let mut body_style = root_style.clone();
        let mut body_children = Vec::new();

        walk_for_root_and_body(
            &dom.document,
            &rules,
            &mut Vec::new(),
            &mut root_style,
            &mut body_style,
            &mut body_children,
            &mut next_id,
            &mut initially_open,
        );

        Self {
            root_style,
            body_style,
            children: body_children,
            initially_open_details: initially_open,
        }
    }

    pub fn initially_open_details(&self) -> &HashSet<usize> {
        &self.initially_open_details
    }
}

fn collect_style_blocks(handle: &Handle, out: &mut Vec<String>) {
    if let NodeData::Element { ref name, .. } = handle.data
        && name.local.as_ref().eq_ignore_ascii_case("style")
    {
        let mut css = String::new();
        for child in handle.children.borrow().iter() {
            if let NodeData::Text { ref contents } = child.data {
                css.push_str(&contents.borrow());
            }
        }
        out.push(css);
        return;
    }
    for child in handle.children.borrow().iter() {
        collect_style_blocks(child, out);
    }
}

fn element_context(
    tag: &str,
    attrs_ref: &std::cell::RefCell<Vec<html5ever::Attribute>>,
    is_first_child: bool,
    is_last_child: bool,
) -> (ElementContext, Option<String>, bool) {
    let mut id = None;
    let mut classes = Vec::new();
    let mut inline_style = None;
    let mut attrs = HashMap::new();
    let mut open_attr = false;
    for attr in attrs_ref.borrow().iter() {
        let name = attr.name.local.as_ref().to_ascii_lowercase();
        let val = attr.value.to_string();
        match name.as_str() {
            "id" => id = Some(val.clone()),
            "class" => {
                classes = val.split_whitespace().map(str::to_string).collect();
            }
            "style" => inline_style = Some(val.clone()),
            "open" => open_attr = true,
            _ => {}
        }
        attrs.insert(name, val);
    }
    (
        ElementContext {
            tag: tag.to_string(),
            id,
            classes,
            attrs,
            is_first_child,
            is_last_child,
        },
        inline_style,
        open_attr,
    )
}

#[allow(clippy::too_many_arguments)]
fn walk_for_root_and_body(
    handle: &Handle,
    rules: &[CssRule],
    ancestors: &mut Vec<ElementContext>,
    root_style: &mut ComputedStyle,
    body_style: &mut ComputedStyle,
    body_children: &mut Vec<StyledNode>,
    next_id: &mut usize,
    initially_open: &mut HashSet<usize>,
) {
    if let NodeData::Element {
        ref name,
        ref attrs,
        ..
    } = handle.data
    {
        let tag = name.local.as_ref().to_ascii_lowercase();
        if tag == "html" {
            let (ctx, inline, _) = element_context(&tag, attrs, true, true);
            ancestors.push(ctx);
            *root_style =
                compute_style(&tag, ancestors, None, root_style, rules, inline.as_deref());
            for child in handle.children.borrow().iter() {
                walk_for_root_and_body(
                    child,
                    rules,
                    ancestors,
                    root_style,
                    body_style,
                    body_children,
                    next_id,
                    initially_open,
                );
            }
            ancestors.pop();
            return;
        }
        if tag == "body" {
            let (ctx, inline, _) = element_context(&tag, attrs, true, true);
            ancestors.push(ctx);
            *body_style =
                compute_style(&tag, ancestors, None, root_style, rules, inline.as_deref());
            let raw_children: Vec<Handle> = handle.children.borrow().iter().cloned().collect();
            *body_children = build_styled_children(
                &raw_children,
                ancestors,
                body_style,
                rules,
                next_id,
                initially_open,
            );
            ancestors.pop();
            return;
        }
    }
    for child in handle.children.borrow().iter() {
        walk_for_root_and_body(
            child,
            rules,
            ancestors,
            root_style,
            body_style,
            body_children,
            next_id,
            initially_open,
        );
    }
}

fn serialize_svg_node(handle: &Handle, out: &mut String) {
    match handle.data {
        NodeData::Element {
            ref name,
            ref attrs,
            ..
        } => {
            let tag = name.local.as_ref();
            out.push('<');
            out.push_str(tag);
            let mut has_xmlns = false;
            for attr in attrs.borrow().iter() {
                let aname = attr.name.local.as_ref();
                if aname == "xmlns" {
                    has_xmlns = true;
                }
                out.push(' ');
                out.push_str(aname);
                out.push_str("=\"");
                out.push_str(&attr.value.to_string().replace('"', "&quot;"));
                out.push('"');
            }
            if tag.eq_ignore_ascii_case("svg") && !has_xmlns {
                out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
            }
            let children = handle.children.borrow();
            if children.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                for child in children.iter() {
                    serialize_svg_node(child, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
        NodeData::Text { ref contents } => {
            out.push_str(&contents.borrow());
        }
        _ => {}
    }
}

fn build_styled_children(
    handles: &[Handle],
    ancestors: &mut Vec<ElementContext>,
    parent_style: &ComputedStyle,
    rules: &[CssRule],
    next_id: &mut usize,
    initially_open: &mut HashSet<usize>,
) -> Vec<StyledNode> {
    let element_indices: Vec<usize> = handles
        .iter()
        .enumerate()
        .filter(|(_, h)| matches!(h.data, NodeData::Element { .. }))
        .map(|(i, _)| i)
        .collect();
    let first_el = element_indices.first().copied();
    let last_el = element_indices.last().copied();

    let mut out = Vec::new();
    let mut prev_el_ctx: Option<ElementContext> = None;

    for (idx, handle) in handles.iter().enumerate() {
        match handle.data {
            NodeData::Text { ref contents } => {
                let raw = contents.borrow();
                let collapsed = collapse_html_whitespace(&raw);
                if !collapsed.is_empty() {
                    out.push(StyledNode::Text {
                        text: collapsed,
                        style: parent_style.clone(),
                    });
                }
            }
            NodeData::Element {
                ref name,
                ref attrs,
                ..
            } => {
                let tag = name.local.as_ref().to_ascii_lowercase();
                let (ctx, inline, open_attr) =
                    element_context(&tag, attrs, Some(idx) == first_el, Some(idx) == last_el);
                ancestors.push(ctx.clone());
                let style = compute_style(
                    &tag,
                    ancestors,
                    prev_el_ctx.as_ref(),
                    parent_style,
                    rules,
                    inline.as_deref(),
                );
                if style.display == DisplayMode::None {
                    ancestors.pop();
                    prev_el_ctx = Some(ctx);
                    continue;
                }
                if tag == "svg" {
                    let mut svg_src = String::new();
                    serialize_svg_node(handle, &mut svg_src);
                    let height_px = ctx
                        .attrs
                        .get("height")
                        .and_then(|h| parse_length_px(h, 14.0))
                        .or(style.height_px)
                        .unwrap_or(160.0);
                    out.push(StyledNode::Svg {
                        svg_bytes: Arc::new(svg_src.into_bytes()),
                        height_px,
                        style,
                    });
                    ancestors.pop();
                    prev_el_ctx = Some(ctx);
                    continue;
                }
                let node_id = *next_id;
                *next_id += 1;
                if tag == "details" && open_attr {
                    initially_open.insert(node_id);
                }
                let raw_children: Vec<Handle> = handle.children.borrow().iter().cloned().collect();
                let children = build_styled_children(
                    &raw_children,
                    ancestors,
                    &style,
                    rules,
                    next_id,
                    initially_open,
                );
                ancestors.pop();
                prev_el_ctx = Some(ctx);
                out.push(StyledNode::Element {
                    node_id,
                    tag,
                    style,
                    children,
                });
            }
            _ => {}
        }
    }
    out
}

fn collapse_html_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    if out == " " { String::new() } else { out }
}

// ============================================================================
// GPUI Renderer for ParsedHtmlDocument
// ============================================================================

fn apply_box_style(
    mut el: gpui_kit::Stateful<gpui_kit::Div>,
    style: &ComputedStyle,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    if let Some(grad) = &style.background_gradient {
        el = el.bg(linear_gradient(
            grad.angle_deg,
            linear_color_stop(grad.from, 0.0),
            linear_color_stop(grad.to, 1.0),
        ));
    } else if let Some(bg) = style.background_color {
        el = el.bg(bg);
    }
    if let Some(c) = style.color {
        el = el.text_color(c);
    }
    if let Some(fs) = style.font_size {
        el = el.text_size(px(fs));
    }
    if let Some(fw) = style.font_weight {
        el = el.font_weight(fw);
    }
    if let Some(t) = style.padding_top {
        el = el.pt(px(t));
    }
    if let Some(r) = style.padding_right {
        el = el.pr(px(r));
    }
    if let Some(b) = style.padding_bottom {
        el = el.pb(px(b));
    }
    if let Some(l) = style.padding_left {
        el = el.pl(px(l));
    }
    if let Some(t) = style.margin_top {
        el = el.mt(px(t));
    }
    if let Some(b) = style.margin_bottom {
        el = el.mb(px(b));
    }
    if !style.margin_auto_x {
        if let Some(l) = style.margin_left {
            el = el.ml(px(l));
        }
        if let Some(r) = style.margin_right {
            el = el.mr(px(r));
        }
    }
    if let Some(w) = style.width_px {
        el = el.w(px(w));
    } else if let Some(pct) = style.width_pct {
        el = el.w(gpui_kit::relative(pct));
    }
    if let Some(h) = style.height_px {
        el = el.h(px(h));
    }
    if let Some(mw) = style.max_width_px {
        el = el.max_w(px(mw));
    }
    if let Some(bw) = style.border_width
        && bw > 0.0
    {
        el = el.border(px(bw));
        if let Some(bc) = style.border_color {
            el = el.border_color(bc);
        }
    }
    if let Some(bw) = style.border_bottom_width
        && bw > 0.0
    {
        el = el.border_b(px(bw));
        if let Some(bc) = style.border_color {
            el = el.border_color(bc);
        }
    }
    if let Some(bw) = style.border_left_width
        && bw > 0.0
    {
        el = el.border_l(px(bw));
        el = el.border_color(
            style
                .border_left_color
                .or(style.border_color)
                .unwrap_or(rgb(0x2563eb).into()),
        );
    }
    if let Some((tr, br)) = style.border_radius_tl_bl {
        el = el.rounded_tr(px(tr)).rounded_br(px(br));
    } else if let Some(r) = style.border_radius {
        el = el.rounded(px(r));
    }
    if !style.box_shadow.is_empty() {
        el = el.shadow(style.box_shadow.clone());
    }
    if let Some(op) = style.opacity {
        el = el.opacity(op);
    }
    if style.overflow_hidden {
        el = el.overflow_hidden();
    }
    el
}

fn render_inline_text(text: &str, style: &ComputedStyle) -> AnyElement {
    let display_text = if style.text_uppercase {
        text.to_uppercase()
    } else {
        text.to_string()
    };
    let mut el = div().child(SharedString::from(display_text));
    if let Some(c) = style.color {
        el = el.text_color(c);
    }
    if let Some(fs) = style.font_size {
        el = el.text_size(px(fs));
    }
    if let Some(fw) = style.font_weight {
        el = el.font_weight(fw);
    }
    if style.font_italic {
        el = el.italic();
    }
    if style.font_mono {
        el = el.font_family("Consolas");
    }
    el.into_any_element()
}

fn is_inline_node(node: &StyledNode) -> bool {
    match node {
        StyledNode::Text { .. } => true,
        StyledNode::Svg { .. } => false,
        StyledNode::Element { style, tag, .. } => {
            matches!(
                style.display,
                DisplayMode::Inline | DisplayMode::InlineBlock | DisplayMode::InlineFlex
            ) || matches!(
                tag.as_str(),
                "span" | "strong" | "b" | "em" | "i" | "code" | "kbd" | "a" | "small"
            )
        }
    }
}

fn render_styled_node(
    node: &StyledNode,
    open_details: &HashSet<usize>,
    on_toggle_details: &Option<Arc<dyn Fn(usize)>>,
) -> AnyElement {
    match node {
        StyledNode::Text { text, style } => render_inline_text(text, style),
        StyledNode::Svg {
            svg_bytes,
            height_px,
            style,
        } => {
            let source = Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                svg_bytes.as_ref().clone(),
            ));
            let mut wrap = div().id("html-svg-wrap").w_full().flex().justify_center();
            wrap = apply_box_style(wrap, style);
            wrap.child(
                img(source)
                    .w_full()
                    .h(px(*height_px))
                    .object_fit(gpui_kit::ObjectFit::Contain),
            )
            .into_any_element()
        }
        StyledNode::Element {
            node_id,
            tag,
            style,
            children,
            ..
        } => {
            if tag == "details" {
                let is_open = open_details.contains(node_id);
                let id = *node_id;
                let mut summary_node = None;
                let mut body_nodes = Vec::new();
                for ch in children {
                    if summary_node.is_none()
                        && let StyledNode::Element { tag: ct, .. } = ch
                        && ct == "summary"
                    {
                        summary_node = Some(ch);
                        continue;
                    }
                    body_nodes.push(ch);
                }
                let mut card = div()
                    .id(SharedString::from(format!("html-details-{id}")))
                    .w_full()
                    .flex()
                    .flex_col();
                card = apply_box_style(card, style);
                if let Some(sum) = summary_node {
                    let toggle_cb = on_toggle_details.clone();
                    let mut sum_row = div()
                        .id(SharedString::from(format!("html-summary-{id}")))
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .cursor_pointer()
                        .child(
                            div()
                                .text_size(px(10.0))
                                .child(if is_open { "▾" } else { "▸" }),
                        )
                        .child(render_styled_node(sum, open_details, on_toggle_details));
                    if let Some(cb) = toggle_cb {
                        sum_row = sum_row.on_click(move |_, _, _| cb(id));
                    }
                    card = card.child(sum_row);
                }
                if is_open {
                    for b in body_nodes {
                        card = card.child(render_styled_node(b, open_details, on_toggle_details));
                    }
                }
                return card.into_any_element();
            }

            if tag == "table" {
                let mut tbl = div()
                    .id(SharedString::from(format!("html-table-{node_id}")))
                    .w_full()
                    .flex()
                    .flex_col();
                tbl = apply_box_style(tbl, style);
                for ch in children {
                    tbl = tbl.child(render_styled_node(ch, open_details, on_toggle_details));
                }
                return tbl.into_any_element();
            }

            if tag == "tr" {
                let mut row = div()
                    .id(SharedString::from(format!("html-tr-{node_id}")))
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_stretch();
                row = apply_box_style(row, style);
                for ch in children {
                    row = row.child(div().flex_1().min_w_0().child(render_styled_node(
                        ch,
                        open_details,
                        on_toggle_details,
                    )));
                }
                return row.into_any_element();
            }

            let mut container = div().id(SharedString::from(format!("html-el-{node_id}")));
            container = apply_box_style(container, style);

            let is_inline_box = matches!(
                style.display,
                DisplayMode::Inline | DisplayMode::InlineBlock | DisplayMode::InlineFlex
            );
            let is_flex = matches!(style.display, DisplayMode::Flex | DisplayMode::InlineFlex);
            let is_grid = style.display == DisplayMode::Grid;

            if !is_inline_box && style.width_px.is_none() && style.width_pct.is_none() {
                container = container.w_full();
            }

            if is_flex {
                container = container.flex();
                if style.flex_row
                    || matches!(style.display, DisplayMode::InlineFlex)
                    || tag == "header"
                    || style.flex_wrap
                {
                    container = container.flex_row();
                } else {
                    container = container.flex_col();
                }
                if style.flex_wrap {
                    container = container.flex_wrap();
                }
                if let Some(jc) = &style.justify_content {
                    container = match jc.as_str() {
                        "space-between" => container.justify_between(),
                        "center" => container.justify_center(),
                        "flex-end" | "end" => container.justify_end(),
                        _ => container,
                    };
                }
                if let Some(ai) = &style.align_items {
                    container = match ai.as_str() {
                        "center" => container.items_center(),
                        "flex-end" | "end" => container.items_end(),
                        "stretch" => container.items_stretch(),
                        _ => container,
                    };
                }
                if let Some(g) = style.gap_x.or(style.gap_y) {
                    container = container.gap(px(g));
                }
            } else if is_grid {
                let cols = style.grid_cols.or_else(|| {
                    style.grid_auto_minmax_px.map(|min_px| {
                        let est = (860.0 / min_px).floor() as u16;
                        est.clamp(1, 6)
                    })
                });
                let gap_val = style.gap_x.or(style.gap_y).unwrap_or(0.0);
                if let Some(n) = cols
                    && n > 1
                {
                    container = container.flex().flex_col().gap(px(gap_val));
                    let mut chunk = Vec::new();
                    for ch in children {
                        chunk.push(ch);
                        if chunk.len() == n as usize {
                            let mut row = div().w_full().flex().flex_row().gap(px(gap_val));
                            for item in chunk.drain(..) {
                                row = row.child(div().flex_1().min_w_0().child(
                                    render_styled_node(item, open_details, on_toggle_details),
                                ));
                            }
                            container = container.child(row);
                        }
                    }
                    if !chunk.is_empty() {
                        let mut row = div().w_full().flex().flex_row().gap(px(gap_val));
                        for item in chunk {
                            row = row.child(div().flex_1().min_w_0().child(render_styled_node(
                                item,
                                open_details,
                                on_toggle_details,
                            )));
                        }
                        container = container.child(row);
                    }
                    return container.into_any_element();
                } else {
                    container = container.flex().flex_col().gap(px(gap_val));
                }
            } else if tag == "footer" || style.text_align.as_deref() == Some("center") {
                container = container.flex().flex_col().items_center();
            } else if style.text_align.as_deref() == Some("right") {
                container = container.flex().flex_col().items_end();
            } else {
                container = container.flex().flex_col();
            }

            if !is_flex && !is_grid {
                let mut inline_run: Vec<&StyledNode> = Vec::new();
                let flush_inline =
                    |run: &mut Vec<&StyledNode>, target: &mut gpui_kit::Stateful<gpui_kit::Div>| {
                        if run.is_empty() {
                            return;
                        }
                        if run.len() == 1 {
                            target.extend(Some(render_styled_node(
                                run[0],
                                open_details,
                                on_toggle_details,
                            )));
                        } else {
                            let mut row = div().flex().flex_wrap().items_baseline().gap(px(0.0));
                            for item in run.iter() {
                                row = row.child(render_styled_node(
                                    item,
                                    open_details,
                                    on_toggle_details,
                                ));
                            }
                            target.extend(Some(row.into_any_element()));
                        }
                        run.clear();
                    };
                for ch in children {
                    if is_inline_node(ch) {
                        inline_run.push(ch);
                    } else {
                        flush_inline(&mut inline_run, &mut container);
                        container = container.child(render_styled_node(
                            ch,
                            open_details,
                            on_toggle_details,
                        ));
                    }
                }
                flush_inline(&mut inline_run, &mut container);
            } else {
                for ch in children {
                    container =
                        container.child(render_styled_node(ch, open_details, on_toggle_details));
                }
            }

            if style.margin_auto_x && style.max_width_px.is_some() {
                return div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(container)
                    .into_any_element();
            }

            container.into_any_element()
        }
    }
}

/// Render a standalone HTML document preview with full embedded CSS styling on a scrollable canvas.
/// Returns `None` if the file/mode is not an eligible standalone HTML preview.
pub fn render_standalone_html_preview(
    file_kind: Option<DocumentFileKind>,
    path: Option<&str>,
    mode: EditorMode,
    content: &str,
    render_version: u64,
) -> Option<AnyElement> {
    if !is_html_preview_mode(file_kind, path, mode) {
        return None;
    }
    let parsed = ParsedHtmlDocument::parse(content);
    let bg = parsed
        .body_style
        .background_color
        .or(parsed.root_style.background_color)
        .unwrap_or_else(|| rgb(0xffffff).into());
    let fg = parsed
        .body_style
        .color
        .or(parsed.root_style.color)
        .unwrap_or_else(|| rgb(0x152033).into());
    let pad_t = parsed.body_style.padding_top.unwrap_or(24.0);
    let pad_r = parsed.body_style.padding_right.unwrap_or(24.0);
    let pad_b = parsed.body_style.padding_bottom.unwrap_or(88.0).max(88.0);
    let pad_l = parsed.body_style.padding_left.unwrap_or(24.0);

    let open_details = parsed.initially_open_details().clone();
    let mut inner = div().w_full().flex().flex_col();
    for node in &parsed.children {
        inner = inner.child(render_styled_node(node, &open_details, &None));
    }

    Some(
        div()
            .id(("html-preview-surface", render_version as usize))
            .size_full()
            .min_h_0()
            .bg(bg)
            .text_color(fg)
            .pt(px(pad_t))
            .pr(px(pad_r))
            .pb(px(pad_b))
            .pl(px(pad_l))
            .overflow_y_scroll()
            .child(inner)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_scripts_iframes_and_inline_handlers() {
        let dirty = r#"<!doctype html><html><body><h1 onclick="alert(1)">Hello</h1><script>evil()</script><a href="javascript:alert(2)">x</a><iframe src="https://x"></iframe></body></html>"#;
        let clean = sanitize_html_for_sandbox(dirty);
        assert!(clean.contains("<h1>Hello</h1>"));
        assert!(!clean.contains("script"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("javascript:"));
        assert!(!clean.contains("iframe"));
    }

    #[test]
    fn rejects_markdown_and_source_modes() {
        assert!(!is_html_preview_mode(
            Some(DocumentFileKind::Markdown),
            Some("note.md"),
            EditorMode::View
        ));
        assert!(!is_html_preview_mode(
            Some(DocumentFileKind::TextSource),
            Some("page.html"),
            EditorMode::EditSource
        ));
        assert!(is_html_preview_mode(
            Some(DocumentFileKind::TextSource),
            Some("page.htm"),
            EditorMode::View
        ));
    }

    #[test]
    fn parses_embedded_css_variables_gradients_and_specificity() {
        let html = r#"
        <!doctype html>
        <html>
          <head>
            <style>
              :root { --accent: #2563eb; --pad: 18px; }
              .card { background: #ffffff; padding: var(--pad); color: #111111; }
              #hero { background: linear-gradient(135deg, #0f172a 0%, #0ea5e9 100%); color: #f8fafc; }
              .card .title { color: var(--accent); font-weight: 700; }
            </style>
          </head>
          <body>
            <div id="hero" class="card">
              <h1 class="title">Helios</h1>
            </div>
            <script>window.pwned = true;</script>
          </body>
        </html>
        "#;
        let doc = ParsedHtmlDocument::parse(html);
        assert_eq!(doc.children.len(), 1);
        let StyledNode::Element {
            tag,
            style,
            children,
            ..
        } = &doc.children[0]
        else {
            panic!("expected div element");
        };
        assert_eq!(tag, "div");
        assert!(
            style.background_gradient.is_some(),
            "expected linear-gradient on #hero"
        );
        assert_eq!(style.padding_top, Some(18.0));
        let StyledNode::Element {
            style: h1_style, ..
        } = &children[0]
        else {
            panic!("expected h1 child");
        };
        assert_eq!(h1_style.color, Some(rgb(0x2563eb).into()));
        assert_eq!(h1_style.font_weight, Some(FontWeight::BOLD));
    }
}
