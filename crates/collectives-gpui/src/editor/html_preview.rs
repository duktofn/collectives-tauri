//! Standalone `.html` / `.htm` sandboxed Read preview (`TASK-135`, `TASK-139`, `TASK-165`)
//! with full HTML5 (`html5ever`) + embedded CSS (`<style>` & inline `style="..."`) rendering.
//!
//! Security & mode invariants:
//! - Active ONLY when `is_html_preview_mode(file_kind, path, mode)` is `true`
//!   (standalone `.html`/`.htm` in `EditorMode::View`).
//! - Standalone HTML skips `EditorMode::EditRender` entirely.
//! - HTML inside Markdown documents is NEVER rendered by this module.
//! - Strips `<script>`, `<noscript>`, `<iframe>`, `<object>`, `<embed>`, inline `on*=`
//!   handlers, and `javascript:` URLs to uphold the `sandbox=""` no-script contract.

use crate::types::{DocumentFileKind, EditorMode, is_html_preview_mode};
use gpui_kit::{
    AbsoluteLength, AlignContent, AlignItems, AlignSelf, AnyElement, App, Background, Bounds,
    BoxShadow, CursorStyle, DefiniteLength, Display, Element, ElementId, Fill, FlexDirection,
    FlexWrap, FontStyle, FontWeight, GlobalElementId, GridTemplate, GridTemplateMinSize,
    HighlightStyle, Hsla, Image, ImageFormat, InspectorElementId, InteractiveElement as _,
    IntoElement, JustifyContent, LayoutId, Length, ObjectFit, Overflow, ParentElement as _, Pixels,
    Point, ScrollHandle, SharedString, StatefulInteractiveElement as _, StrikethroughStyle,
    Styled as _, StyledImage as _, StyledText, TextAlign, TextLayout, UnderlineStyle, WhiteSpace,
    Window, div, hsla, img, linear_color_stop, linear_gradient, px, relative, rgb,
};
use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use regex::Regex;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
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

/// Sanitize standalone HTML for safe script-free rendering (`sandbox=""` parity).
/// Strips `<head>`, `<style>`, `<script>`, `<iframe>`, `<object>`, `<embed>`, event handlers,
/// and `javascript:` links.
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

// ============================================================================
// CSS Types, Parser, Selector Matcher & Cascade
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
struct CssDeclaration {
    property: String,
    value: String,
    important: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Specificity(u16, u16, u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AttrOp {
    Exists,
    Equals(String),
    Includes(String),
    Prefix(String),
    Suffix(String),
    Substring(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AttrSelector {
    name: String,
    op: AttrOp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PseudoClass {
    Root,
    FirstChild,
    LastChild,
    OnlyChild,
    Empty,
    NthChild(i32, i32), // a*n + b (1-based)
    Not(Box<CompoundSelector>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CompoundSelector {
    tag: Option<String>, // None or "*" means universal
    id: Option<String>,
    classes: Vec<String>,
    attrs: Vec<AttrSelector>,
    pseudos: Vec<PseudoClass>,
}

impl CompoundSelector {
    fn specificity(&self) -> Specificity {
        let mut a = 0u16;
        let mut b = 0u16;
        let mut c = 0u16;
        if self.id.is_some() {
            a += 1;
        }
        b += self.classes.len() as u16;
        b += self.attrs.len() as u16;
        for p in &self.pseudos {
            match p {
                PseudoClass::Not(inner) => {
                    let s = inner.specificity();
                    a += s.0;
                    b += s.1;
                    c += s.2;
                }
                _ => b += 1,
            }
        }
        if let Some(tag) = &self.tag
            && tag != "*"
        {
            c += 1;
        }
        Specificity(a, b, c)
    }
}

#[derive(Debug, Clone)]
struct ComplexSelector {
    /// Stored left-to-right; each entry after index 0 has the combinator linking it from the previous compound.
    parts: Vec<(Option<Combinator>, CompoundSelector)>,
    specificity: Specificity,
}

#[derive(Debug, Clone)]
struct CssRule {
    selector: ComplexSelector,
    declarations: Vec<CssDeclaration>,
    order: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CssDisplay {
    Block,
    Flex,
    InlineFlex,
    Grid,
    Inline,
    InlineBlock,
    Table,
    TableRow,
    TableCell,
    ListItem,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CssLength {
    Px(f32),
    Percent(f32),
    Auto,
}

impl CssLength {
    fn to_gpui_length(self) -> Length {
        match self {
            CssLength::Px(v) => px(v).into(),
            CssLength::Percent(p) => relative(p / 100.0).into(),
            CssLength::Auto => Length::Auto,
        }
    }

    fn to_px(self) -> Option<f32> {
        match self {
            CssLength::Px(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CssBackground {
    Solid(Hsla),
    LinearGradient {
        angle_deg: f32,
        from: Hsla,
        from_stop: f32,
        to: Hsla,
        to_stop: f32,
    },
}

impl CssBackground {
    fn to_gpui_background(self) -> Background {
        match self {
            CssBackground::Solid(c) => Background::from(c),
            CssBackground::LinearGradient {
                angle_deg,
                from,
                from_stop,
                to,
                to_stop,
            } => linear_gradient(
                angle_deg,
                linear_color_stop(from, from_stop),
                linear_color_stop(to, to_stop),
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum GridColsSpec {
    Fixed(u16),
    AutoFitMinPx(f32),
    AutoFillMinPx(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CssTextTransform {
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CssTextDecoration {
    None,
    Underline,
    LineThrough,
}

#[derive(Debug, Clone)]
pub struct ComputedCss {
    display: CssDisplay,
    flex_direction: FlexDirection,
    flex_wrap: FlexWrap,
    justify_content: Option<JustifyContent>,
    align_items: Option<AlignItems>,
    align_content: Option<AlignContent>,
    align_self: Option<AlignSelf>,
    flex_grow: Option<f32>,
    flex_shrink: Option<f32>,
    grid_cols: Option<GridColsSpec>,
    gap_x: Option<f32>,
    gap_y: Option<f32>,

    width: Option<CssLength>,
    min_width: Option<CssLength>,
    max_width: Option<CssLength>,
    height: Option<CssLength>,
    min_height: Option<CssLength>,
    max_height: Option<CssLength>,

    margin: [Option<CssLength>; 4], // top, right, bottom, left
    padding: [Option<f32>; 4],      // top, right, bottom, left
    border_width: [f32; 4],         // top, right, bottom, left
    border_color: Option<Hsla>,
    border_radius: [f32; 4], // tl, tr, br, bl

    background: Option<CssBackground>,
    box_shadow: Vec<BoxShadow>,
    overflow_x: Option<Overflow>,
    overflow_y: Option<Overflow>,
    opacity: Option<f32>,
    visibility_hidden: bool,
    cursor_pointer: bool,

    // Inherited typography properties
    color: Hsla,
    font_size: f32,
    font_weight: FontWeight,
    font_style: FontStyle,
    is_monospace: bool,
    line_height: Option<f32>, // multiplier or resolved px factor
    text_align: TextAlign,
    text_transform: CssTextTransform,
    text_decoration: CssTextDecoration,
    white_space: WhiteSpace,
    preserve_newlines: bool,
}

impl Default for ComputedCss {
    fn default() -> Self {
        Self {
            display: CssDisplay::Block,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            justify_content: None,
            align_items: None,
            align_content: None,
            align_self: None,
            flex_grow: None,
            flex_shrink: None,
            grid_cols: None,
            gap_x: None,
            gap_y: None,
            width: None,
            min_width: None,
            max_width: None,
            height: None,
            min_height: None,
            max_height: None,
            margin: [None; 4],
            padding: [None; 4],
            border_width: [0.0; 4],
            border_color: None,
            border_radius: [0.0; 4],
            background: None,
            box_shadow: Vec::new(),
            overflow_x: None,
            overflow_y: None,
            opacity: None,
            visibility_hidden: false,
            cursor_pointer: false,
            color: rgb(0x152033).into(),
            font_size: 15.0,
            font_weight: FontWeight::NORMAL,
            font_style: FontStyle::Normal,
            is_monospace: false,
            line_height: Some(1.55),
            text_align: TextAlign::Left,
            text_transform: CssTextTransform::None,
            text_decoration: CssTextDecoration::None,
            white_space: WhiteSpace::Normal,
            preserve_newlines: false,
        }
    }
}

impl ComputedCss {
    fn inherit_from(parent: &ComputedCss) -> Self {
        Self {
            color: parent.color,
            font_size: parent.font_size,
            font_weight: parent.font_weight,
            font_style: parent.font_style,
            is_monospace: parent.is_monospace,
            line_height: parent.line_height,
            text_align: parent.text_align,
            text_transform: parent.text_transform,
            text_decoration: parent.text_decoration,
            white_space: parent.white_space,
            preserve_newlines: parent.preserve_newlines,
            visibility_hidden: parent.visibility_hidden,
            ..Self::default()
        }
    }

    fn has_inline_box_chrome(&self) -> bool {
        matches!(
            self.display,
            CssDisplay::InlineBlock | CssDisplay::InlineFlex | CssDisplay::Flex | CssDisplay::Block
        ) || self.background.is_some()
            || self.border_width.iter().any(|&w| w > 0.0)
            || self.padding.iter().any(|p| p.is_some_and(|v| v > 0.0))
            || self.border_radius.iter().any(|&r| r > 0.0)
    }

    fn is_block_like(&self) -> bool {
        matches!(
            self.display,
            CssDisplay::Block
                | CssDisplay::Flex
                | CssDisplay::Grid
                | CssDisplay::Table
                | CssDisplay::TableRow
                | CssDisplay::TableCell
                | CssDisplay::ListItem
        )
    }
}

// ============================================================================
// DOM Arena
// ============================================================================

#[derive(Debug, Clone)]
enum DomNodeKind {
    Element {
        tag: String,
        id: Option<String>,
        classes: Vec<String>,
        attrs: HashMap<String, String>,
        details_index: Option<usize>,
        svg_image: Option<(Arc<Image>, Option<f32>, Option<f32>)>,
    },
    Text(String),
}

#[derive(Debug, Clone)]
struct DomNode {
    parent: Option<usize>,
    children: Vec<usize>,
    kind: DomNodeKind,
    style: ComputedCss,
    vars: HashMap<String, String>,
}

/// Parsed, sanitized, and CSS-cascaded standalone HTML document ready for cached GPUI rendering.
#[derive(Debug, Clone)]
pub struct HtmlPreviewDocument {
    nodes: Vec<DomNode>,
    body_idx: Option<usize>,
    html_idx: Option<usize>,
    rule_count: usize,
    details_defaults: Vec<bool>,
}

impl HtmlPreviewDocument {
    /// Parse raw HTML5 and all embedded `<style>` + inline `style="..."` CSS into a styled DOM tree.
    pub fn parse(raw_html: &str) -> Self {
        let dom = parse_document(RcDom::default(), ParseOpts::default())
            .from_utf8()
            .read_from(&mut raw_html.as_bytes())
            .unwrap_or_default();

        let mut styles_raw = Vec::<String>::new();
        let mut nodes = Vec::<DomNode>::new();
        let mut details_defaults = Vec::<bool>::new();
        let mut html_idx = None;
        let mut body_idx = None;

        build_arena(
            &dom.document,
            None,
            &mut nodes,
            &mut styles_raw,
            &mut details_defaults,
            &mut html_idx,
            &mut body_idx,
        );

        let full_css = styles_raw.join("\n");
        let rules = parse_stylesheet(&full_css);
        let rule_count = rules.len();

        let mut doc = Self {
            nodes,
            body_idx,
            html_idx,
            rule_count,
            details_defaults,
        };
        doc.compute_styles(&rules);
        doc
    }

    pub fn rule_count(&self) -> usize {
        self.rule_count
    }

    pub fn details_defaults(&self) -> &[bool] {
        &self.details_defaults
    }

    /// Inspect computed CSS for the first element matching a tag/class/id (used by tests).
    #[cfg(test)]
    fn find_element_by_class(&self, class_name: &str) -> Option<&DomNode> {
        self.nodes.iter().find(|n| match &n.kind {
            DomNodeKind::Element { classes, .. } => classes.iter().any(|c| c == class_name),
            _ => false,
        })
    }

    #[cfg(test)]
    fn find_element_by_id(&self, target_id: &str) -> Option<&DomNode> {
        self.nodes.iter().find(|n| match &n.kind {
            DomNodeKind::Element { id, .. } => id.as_deref() == Some(target_id),
            _ => false,
        })
    }

    #[cfg(test)]
    fn find_element_by_tag(&self, tag_name: &str) -> Option<&DomNode> {
        self.nodes.iter().find(|n| match &n.kind {
            DomNodeKind::Element { tag, .. } => tag == tag_name,
            _ => false,
        })
    }

    #[cfg(test)]
    fn collect_all_text(&self) -> String {
        let mut out = String::new();
        if let Some(root) = self.body_idx.or(self.html_idx) {
            self.collect_text_rec(root, &mut out);
        }
        out
    }

    #[cfg(test)]
    fn collect_text_rec(&self, idx: usize, out: &mut String) {
        let node = &self.nodes[idx];
        match &node.kind {
            DomNodeKind::Text(t) => out.push_str(t),
            DomNodeKind::Element { .. } => {
                for &child in &node.children {
                    self.collect_text_rec(child, out);
                }
            }
        }
    }

    fn compute_styles(&mut self, rules: &[CssRule]) {
        let roots: Vec<usize> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| n.parent.is_none().then_some(i))
            .collect();
        for root in roots {
            self.cascade_subtree(root, None, rules);
        }
    }

    fn cascade_subtree(&mut self, idx: usize, parent_idx: Option<usize>, rules: &[CssRule]) {
        let (parent_style, parent_vars) = if let Some(p) = parent_idx {
            (self.nodes[p].style.clone(), self.nodes[p].vars.clone())
        } else {
            (ComputedCss::default(), HashMap::new())
        };

        let mut vars = parent_vars;
        let mut style = ComputedCss::inherit_from(&parent_style);

        let is_element = matches!(self.nodes[idx].kind, DomNodeKind::Element { .. });
        if is_element {
            let (tag, inline_style_attr) = match &self.nodes[idx].kind {
                DomNodeKind::Element { tag, attrs, .. } => {
                    (tag.clone(), attrs.get("style").cloned())
                }
                DomNodeKind::Text(_) => unreachable!(),
            };

            // 1. User-Agent defaults for semantic HTML5 elements
            apply_ua_defaults(&tag, &mut style);

            // 2. Match stylesheet rules sorted by (important, specificity, order)
            let mut matched: Vec<(bool, Specificity, usize, CssDeclaration)> = Vec::new();
            for rule in rules {
                if self.matches_complex_selector(idx, &rule.selector) {
                    for decl in &rule.declarations {
                        matched.push((
                            decl.important,
                            rule.selector.specificity,
                            rule.order,
                            decl.clone(),
                        ));
                    }
                }
            }

            // Inline style declarations have highest specificity (u16::MAX)
            let mut inline_decls = Vec::new();
            if let Some(raw_inline) = inline_style_attr {
                for decl in parse_declarations(&raw_inline) {
                    inline_decls.push((
                        decl.important,
                        Specificity(u16::MAX, u16::MAX, u16::MAX),
                        usize::MAX,
                        decl,
                    ));
                }
            }
            matched.extend(inline_decls);
            matched.sort_by_key(|(imp, spec, order, _)| (*imp, *spec, *order));

            // Pass A: collect CSS custom properties (`--foo`)
            for (_, _, _, decl) in &matched {
                if decl.property.starts_with("--") {
                    vars.insert(decl.property.clone(), decl.value.trim().to_string());
                }
            }

            // Pass B: resolve `var(...)` and apply regular CSS properties
            let parent_font_size = parent_style.font_size;
            for (_, _, _, decl) in &matched {
                if decl.property.starts_with("--") {
                    continue;
                }
                let resolved = resolve_css_vars(&decl.value, &vars, 0);
                apply_css_declaration(
                    &decl.property,
                    &resolved,
                    &mut style,
                    parent_font_size,
                    parent_style.color,
                );
            }
        }

        self.nodes[idx].style = style;
        self.nodes[idx].vars = vars;

        let children = self.nodes[idx].children.clone();
        for child in children {
            self.cascade_subtree(child, Some(idx), rules);
        }
    }

    fn matches_complex_selector(&self, idx: usize, sel: &ComplexSelector) -> bool {
        if sel.parts.is_empty() {
            return false;
        }
        self.matches_complex_at(idx, &sel.parts, sel.parts.len() - 1)
    }

    fn matches_complex_at(
        &self,
        idx: usize,
        parts: &[(Option<Combinator>, CompoundSelector)],
        part_idx: usize,
    ) -> bool {
        let (combinator, compound) = &parts[part_idx];
        if !self.matches_compound(idx, compound) {
            return false;
        }
        if part_idx == 0 {
            return true;
        }
        let Some(comb) = combinator else {
            return false;
        };
        match comb {
            Combinator::Child => {
                if let Some(p) = self.nodes[idx].parent {
                    self.matches_complex_at(p, parts, part_idx - 1)
                } else {
                    false
                }
            }
            Combinator::Descendant => {
                let mut cur = self.nodes[idx].parent;
                while let Some(p) = cur {
                    if self.matches_complex_at(p, parts, part_idx - 1) {
                        return true;
                    }
                    cur = self.nodes[p].parent;
                }
                false
            }
            Combinator::AdjacentSibling => {
                if let Some(prev) = self.previous_element_sibling(idx) {
                    self.matches_complex_at(prev, parts, part_idx - 1)
                } else {
                    false
                }
            }
            Combinator::GeneralSibling => {
                let mut cur = self.previous_element_sibling(idx);
                while let Some(prev) = cur {
                    if self.matches_complex_at(prev, parts, part_idx - 1) {
                        return true;
                    }
                    cur = self.previous_element_sibling(prev);
                }
                false
            }
        }
    }

    fn previous_element_sibling(&self, idx: usize) -> Option<usize> {
        let parent = self.nodes[idx].parent?;
        let siblings = &self.nodes[parent].children;
        let pos = siblings.iter().position(|&c| c == idx)?;
        siblings[..pos]
            .iter()
            .rev()
            .copied()
            .find(|&c| matches!(self.nodes[c].kind, DomNodeKind::Element { .. }))
    }

    fn element_sibling_position(&self, idx: usize) -> (usize, usize) {
        let Some(parent) = self.nodes[idx].parent else {
            return (1, 1);
        };
        let elem_siblings: Vec<usize> = self.nodes[parent]
            .children
            .iter()
            .copied()
            .filter(|&c| matches!(self.nodes[c].kind, DomNodeKind::Element { .. }))
            .collect();
        let total = elem_siblings.len();
        let pos = elem_siblings
            .iter()
            .position(|&c| c == idx)
            .map(|p| p + 1)
            .unwrap_or(1);
        (pos, total)
    }

    fn matches_compound(&self, idx: usize, compound: &CompoundSelector) -> bool {
        let DomNodeKind::Element {
            tag,
            id,
            classes,
            attrs,
            ..
        } = &self.nodes[idx].kind
        else {
            return false;
        };

        if let Some(req_tag) = &compound.tag
            && req_tag != "*"
            && !req_tag.eq_ignore_ascii_case(tag)
        {
            return false;
        }
        if let Some(req_id) = &compound.id
            && id.as_deref() != Some(req_id.as_str())
        {
            return false;
        }
        for req_cls in &compound.classes {
            if !classes.iter().any(|c| c == req_cls) {
                return false;
            }
        }
        for attr in &compound.attrs {
            let val = attrs.get(&attr.name);
            let ok = match (&attr.op, val) {
                (AttrOp::Exists, Some(_)) => true,
                (AttrOp::Equals(expected), Some(actual)) => actual == expected,
                (AttrOp::Includes(word), Some(actual)) => {
                    actual.split_whitespace().any(|w| w == word)
                }
                (AttrOp::Prefix(prefix), Some(actual)) => actual.starts_with(prefix),
                (AttrOp::Suffix(suffix), Some(actual)) => actual.ends_with(suffix),
                (AttrOp::Substring(sub), Some(actual)) => actual.contains(sub),
                _ => false,
            };
            if !ok {
                return false;
            }
        }
        for pseudo in &compound.pseudos {
            let ok = match pseudo {
                PseudoClass::Root => tag == "html",
                PseudoClass::FirstChild => self.element_sibling_position(idx).0 == 1,
                PseudoClass::LastChild => {
                    let (pos, total) = self.element_sibling_position(idx);
                    pos == total
                }
                PseudoClass::OnlyChild => self.element_sibling_position(idx).1 == 1,
                PseudoClass::Empty => self.nodes[idx].children.is_empty(),
                PseudoClass::NthChild(a, b) => {
                    let pos = self.element_sibling_position(idx).0 as i32;
                    if *a == 0 {
                        pos == *b
                    } else {
                        let diff = pos - *b;
                        diff % *a == 0 && diff / *a >= 0
                    }
                }
                PseudoClass::Not(inner) => !self.matches_compound(idx, inner),
            };
            if !ok {
                return false;
            }
        }
        true
    }

    // ========================================================================
    // GPUI Rendering & Interactive Text Selection (`TASK-179`)
    // ========================================================================

    /// Extract ordered visible text segments across blocks, inline runs, list items,
    /// `<details>`, and table cells for deterministic selection & clipboard copy.
    pub fn extract_selectable_segments(
        &self,
        details_overrides: &HashMap<usize, bool>,
    ) -> Vec<HtmlTextSegment> {
        let mut collector = HtmlSegmentCollector::new(None);
        if let Some(root_idx) = self.body_idx.or(self.html_idx) {
            self.collect_segments_children(root_idx, details_overrides, &mut collector);
        }
        collector.segments
    }

    fn collect_segments_children(
        &self,
        parent_idx: usize,
        details_overrides: &HashMap<usize, bool>,
        collector: &mut HtmlSegmentCollector,
    ) {
        let parent = &self.nodes[parent_idx];
        let children = &parent.children;
        if children.is_empty() {
            return;
        }
        let is_flex_or_grid = matches!(
            parent.style.display,
            CssDisplay::Flex | CssDisplay::InlineFlex | CssDisplay::Grid
        );

        if !is_flex_or_grid && self.all_children_inline(children) {
            self.collect_segments_inline_sequence(children, &parent.style, collector);
            return;
        }

        let mut inline_buf: Vec<usize> = Vec::new();
        for &child_idx in children {
            let child = &self.nodes[child_idx];
            if is_flex_or_grid {
                if let DomNodeKind::Text(t) = &child.kind {
                    if !t.trim().is_empty() {
                        let txt = transform_text(t.trim(), parent.style.text_transform);
                        collector.push_segment(txt);
                    }
                } else {
                    self.collect_segments_element(child_idx, details_overrides, collector);
                }
                continue;
            }
            let is_inline_child = match &child.kind {
                DomNodeKind::Text(_) => true,
                DomNodeKind::Element { tag, .. } => {
                    !child.style.is_block_like() && tag != "svg" && tag != "hr" && tag != "table"
                }
            };
            if is_inline_child {
                inline_buf.push(child_idx);
            } else {
                if !inline_buf.is_empty() {
                    self.collect_segments_inline_sequence(&inline_buf, &parent.style, collector);
                    inline_buf.clear();
                }
                self.collect_segments_element(child_idx, details_overrides, collector);
            }
        }
        if !inline_buf.is_empty() {
            self.collect_segments_inline_sequence(&inline_buf, &parent.style, collector);
        }
    }

    fn collect_segments_inline_sequence(
        &self,
        nodes: &[usize],
        parent_style: &ComputedCss,
        collector: &mut HtmlSegmentCollector,
    ) {
        let has_box_inline = nodes.iter().any(|&i| self.contains_inline_box_chrome(i));
        let has_clickable_link = nodes.iter().any(|&i| self.contains_clickable_link(i));

        if !has_box_inline && !has_clickable_link {
            let mut text = String::new();
            let mut runs = Vec::new();
            for &i in nodes {
                self.collect_styled_text_runs(i, parent_style, &mut text, &mut runs);
            }
            if !parent_style.preserve_newlines {
                let trimmed = collapse_inline_whitespace(&text);
                if trimmed.is_empty() {
                    return;
                }
                if trimmed.len() == text.len() {
                    collector.push_segment(text);
                    return;
                }
                let mut clean_text = String::new();
                let mut clean_runs = Vec::new();
                for &i in nodes {
                    self.collect_collapsed_runs(
                        i,
                        parent_style,
                        &mut clean_text,
                        &mut clean_runs,
                        true,
                    );
                }
                while clean_text.ends_with(' ') {
                    clean_text.pop();
                }
                if !clean_text.is_empty() {
                    collector.push_segment(clean_text);
                }
            } else if !text.is_empty() {
                collector.push_segment(text);
            }
            return;
        }

        for &i in nodes {
            let node = &self.nodes[i];
            match &node.kind {
                DomNodeKind::Text(t) => {
                    let collapsed = if parent_style.preserve_newlines {
                        t.clone()
                    } else {
                        collapse_preserve_edge_space(t)
                    };
                    if collapsed.trim().is_empty() {
                        continue;
                    }
                    let transformed = transform_text(&collapsed, parent_style.text_transform);
                    collector.push_inline_segment(transformed);
                }
                DomNodeKind::Element { tag, .. } => {
                    if node.style.display == CssDisplay::None {
                        continue;
                    }
                    if tag == "br" {
                        collector.mark_block_break();
                        continue;
                    }
                    let mut text = String::new();
                    let mut runs = Vec::new();
                    for &child in &node.children {
                        self.collect_collapsed_runs(
                            child,
                            &node.style,
                            &mut text,
                            &mut runs,
                            false,
                        );
                    }
                    let clean = text.trim().to_string();
                    if !clean.is_empty() {
                        collector.push_inline_segment(clean);
                    }
                }
            }
        }
    }

    fn collect_segments_element(
        &self,
        idx: usize,
        details_overrides: &HashMap<usize, bool>,
        collector: &mut HtmlSegmentCollector,
    ) {
        let node = &self.nodes[idx];
        if node.style.display == CssDisplay::None {
            return;
        }
        let DomNodeKind::Element {
            tag, details_index, ..
        } = &node.kind
        else {
            return;
        };
        if tag == "svg" || tag == "hr" {
            return;
        }
        if tag == "table" || node.style.display == CssDisplay::Table {
            let mut rows = Vec::new();
            for &c in &node.children {
                if let DomNodeKind::Element { tag: rt, .. } = &self.nodes[c].kind {
                    if rt == "tr" {
                        rows.push(c);
                    } else if matches!(rt.as_str(), "thead" | "tbody" | "tfoot") {
                        for &rc in &self.nodes[c].children {
                            if matches!(&self.nodes[rc].kind, DomNodeKind::Element { tag: t, .. } if t == "tr")
                            {
                                rows.push(rc);
                            }
                        }
                    }
                }
            }
            for row_idx in rows {
                collector.mark_block_break();
                let cells: Vec<usize> = self.nodes[row_idx]
                    .children
                    .iter()
                    .copied()
                    .filter(|&c| {
                        matches!(&self.nodes[c].kind, DomNodeKind::Element { tag: t, .. } if t == "th" || t == "td")
                    })
                    .collect();
                for (ci, cell_idx) in cells.into_iter().enumerate() {
                    if ci > 0 {
                        collector.mark_cell_tab();
                    }
                    self.collect_segments_children(cell_idx, details_overrides, collector);
                }
            }
            collector.mark_block_break();
            return;
        }
        if tag == "details" {
            collector.mark_block_break();
            let d_idx = details_index.unwrap_or(0);
            let default_open = self.details_defaults.get(d_idx).copied().unwrap_or(false);
            let is_open = details_overrides
                .get(&d_idx)
                .copied()
                .unwrap_or(default_open);
            let mut summary_idx = None;
            let mut body_children = Vec::new();
            for &c in &node.children {
                if summary_idx.is_none()
                    && matches!(&self.nodes[c].kind, DomNodeKind::Element { tag: t, .. } if t == "summary")
                {
                    summary_idx = Some(c);
                } else {
                    body_children.push(c);
                }
            }
            if let Some(s_idx) = summary_idx {
                self.collect_segments_children(s_idx, details_overrides, collector);
            } else {
                collector.push_segment("Details".to_string());
            }
            if is_open {
                collector.mark_block_break();
                for c in body_children {
                    match &self.nodes[c].kind {
                        DomNodeKind::Text(t) if !t.trim().is_empty() => {
                            collector.push_segment(t.trim().to_string());
                        }
                        DomNodeKind::Element { .. } => {
                            self.collect_segments_element(c, details_overrides, collector);
                        }
                        _ => {}
                    }
                }
            }
            collector.mark_block_break();
            return;
        }

        if node.style.is_block_like() {
            collector.mark_block_break();
        }
        self.collect_segments_children(idx, details_overrides, collector);
        if node.style.is_block_like() {
            collector.mark_block_break();
        }
    }

    /// Render the styled HTML document into a native scrollable GPUI element tree.
    pub fn render_to_gpui(
        &self,
        render_version: u64,
        viewport_width: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
    ) -> AnyElement {
        self.render_to_gpui_with_scroll(
            render_version,
            viewport_width,
            details_overrides,
            on_toggle_details,
            None,
        )
    }

    /// Render the styled HTML document into a native scrollable GPUI element tree tracked by `scroll_handle`.
    pub fn render_to_gpui_with_scroll(
        &self,
        render_version: u64,
        viewport_width: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        scroll_handle: Option<&ScrollHandle>,
    ) -> AnyElement {
        self.render_to_gpui_with_selection(
            render_version,
            viewport_width,
            details_overrides,
            on_toggle_details,
            scroll_handle,
            None,
            hsla(0.05, 0.65, 0.55, 0.30),
        )
    }

    /// Render the styled HTML document with full interactive text selection highlighting and hit-testing.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_gpui_with_selection(
        &self,
        render_version: u64,
        viewport_width: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        scroll_handle: Option<&ScrollHandle>,
        mut selection_state: Option<&mut HtmlSelectionState>,
        selection_color: Hsla,
    ) -> AnyElement {
        let body_idx = self.body_idx.or(self.html_idx);
        let body_style = body_idx
            .map(|i| self.nodes[i].style.clone())
            .unwrap_or_default();

        let page_bg = body_style
            .background
            .map(CssBackground::to_gpui_background)
            .unwrap_or_else(|| Background::from(Hsla::from(rgb(0xffffff))));

        let pad_top = body_style.padding[0].unwrap_or(24.0);
        let pad_right = body_style.padding[1].unwrap_or(28.0);
        let pad_bottom = body_style.padding[2].unwrap_or(64.0).max(64.0);
        let pad_left = body_style.padding[3].unwrap_or(28.0);

        let effective_content_w = (viewport_width - pad_left - pad_right).max(320.0);

        let mut surface = div()
            .id(("html-preview-surface", render_version as usize))
            .size_full()
            .min_h_0()
            .bg(page_bg)
            .text_color(body_style.color)
            .text_size(px(body_style.font_size))
            .cursor_text()
            .overflow_y_scroll();
        if let Some(handle) = scroll_handle {
            surface = surface.track_scroll(handle);
        }

        let mut inner = div()
            .w_full()
            .min_h_full()
            .pt(px(pad_top))
            .pr(px(pad_right))
            .pb(px(pad_bottom))
            .pl(px(pad_left))
            .flex()
            .flex_col();

        let render_sel_ctx = selection_state.as_deref_mut().map(|state| {
            state.painted_runs.borrow_mut().clear();
            HtmlRenderSelectionCtx {
                ordered_range: state.ordered_range(),
                painted_runs: state.painted_runs.clone(),
                suppress_next_click: state.suppress_next_click.clone(),
                selection_color,
            }
        });
        let mut collector = HtmlSegmentCollector::new(render_sel_ctx);

        if let Some(root_idx) = body_idx {
            let children = self.render_children(
                root_idx,
                effective_content_w,
                details_overrides,
                &on_toggle_details,
                render_version,
                &mut collector,
            );
            inner = inner.children(children);
        }

        if let Some(state) = selection_state {
            state.segments = collector.segments;
        }

        surface = surface.child(inner);
        surface.into_any_element()
    }

    fn render_children(
        &self,
        parent_idx: usize,
        avail_w: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: &Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        render_version: u64,
        collector: &mut HtmlSegmentCollector,
    ) -> Vec<AnyElement> {
        let parent = &self.nodes[parent_idx];
        let children = &parent.children;
        if children.is_empty() {
            return Vec::new();
        }

        let is_flex_or_grid = matches!(
            parent.style.display,
            CssDisplay::Flex | CssDisplay::InlineFlex | CssDisplay::Grid
        );

        // If parent is a normal block container whose children are purely inline text/spans,
        // coalesce them into crisp wrapping StyledText or inline flow!
        if !is_flex_or_grid && self.all_children_inline(children) {
            if let Some(el) = self.render_inline_sequence(
                children,
                &parent.style,
                render_version,
                parent_idx,
                avail_w,
                collector,
            ) {
                return vec![el];
            }
            return Vec::new();
        }

        let mut out = Vec::new();
        let mut inline_buf: Vec<usize> = Vec::new();

        for &child_idx in children {
            let child = &self.nodes[child_idx];
            if is_flex_or_grid {
                // In flex/grid containers, ignore whitespace-only text nodes
                if let DomNodeKind::Text(t) = &child.kind {
                    if t.trim().is_empty() {
                        continue;
                    }
                    let txt = transform_text(t.trim(), parent.style.text_transform);
                    out.push(collector.build_text_element(txt, Vec::new(), false));
                } else if let Some(el) = self.render_element(
                    child_idx,
                    avail_w,
                    details_overrides,
                    on_toggle_details,
                    render_version,
                    collector,
                ) {
                    out.push(el);
                }
                continue;
            }

            let is_inline_child = match &child.kind {
                DomNodeKind::Text(_) => true,
                DomNodeKind::Element { tag, .. } => {
                    !child.style.is_block_like() && tag != "svg" && tag != "hr" && tag != "table"
                }
            };

            if is_inline_child {
                inline_buf.push(child_idx);
            } else {
                if !inline_buf.is_empty() {
                    if let Some(el) = self.render_inline_sequence(
                        &inline_buf,
                        &parent.style,
                        render_version,
                        parent_idx * 1000 + out.len(),
                        avail_w,
                        collector,
                    ) {
                        out.push(el);
                    }
                    inline_buf.clear();
                }
                if let Some(el) = self.render_element(
                    child_idx,
                    avail_w,
                    details_overrides,
                    on_toggle_details,
                    render_version,
                    collector,
                ) {
                    out.push(el);
                }
            }
        }

        if !inline_buf.is_empty()
            && let Some(el) = self.render_inline_sequence(
                &inline_buf,
                &parent.style,
                render_version,
                parent_idx * 1000 + out.len(),
                avail_w,
                collector,
            )
        {
            out.push(el);
        }

        out
    }

    fn all_children_inline(&self, children: &[usize]) -> bool {
        children.iter().all(|&c| match &self.nodes[c].kind {
            DomNodeKind::Text(_) => true,
            DomNodeKind::Element { tag, .. } => {
                !self.nodes[c].style.is_block_like()
                    && tag != "svg"
                    && tag != "hr"
                    && tag != "table"
            }
        })
    }

    fn render_inline_sequence(
        &self,
        nodes: &[usize],
        parent_style: &ComputedCss,
        render_version: u64,
        key_seed: usize,
        _avail_w: f32,
        collector: &mut HtmlSegmentCollector,
    ) -> Option<AnyElement> {
        let has_box_inline = nodes.iter().any(|&i| self.contains_inline_box_chrome(i));
        let has_clickable_link = nodes.iter().any(|&i| self.contains_clickable_link(i));

        if !has_box_inline && !has_clickable_link {
            let mut text = String::new();
            let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
            for &i in nodes {
                self.collect_styled_text_runs(i, parent_style, &mut text, &mut runs);
            }
            if !parent_style.preserve_newlines {
                let trimmed = collapse_inline_whitespace(&text);
                if trimmed.is_empty() {
                    return None;
                }
                // Rebuild runs cleanly on collapsed text if whitespace changed
                if trimmed.len() == text.len() {
                    let el = collector.build_text_element(text, runs, false);
                    return Some(wrap_text_align(el, parent_style));
                }
                let mut clean_text = String::new();
                let mut clean_runs = Vec::new();
                for &i in nodes {
                    self.collect_collapsed_runs(
                        i,
                        parent_style,
                        &mut clean_text,
                        &mut clean_runs,
                        true,
                    );
                }
                while clean_text.ends_with(' ') {
                    clean_text.pop();
                }
                let max_len = clean_text.len();
                for (r, _) in &mut clean_runs {
                    r.start = r.start.min(max_len);
                    r.end = r.end.min(max_len);
                }
                clean_runs.retain(|(r, _)| r.start < r.end);
                if clean_text.is_empty() {
                    return None;
                }
                let el = collector.build_text_element(clean_text, clean_runs, false);
                return Some(wrap_text_align(el, parent_style));
            } else {
                if text.is_empty() {
                    return None;
                }
                let el = collector.build_text_element(text, runs, false);
                return Some(wrap_text_align(el, parent_style));
            }
        }

        // Mixed inline flow containing styled chips (`<kbd>`, `.pill`, `.badge`, clickable `<a>`)
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_y(px(2.0))
            .w_full();
        match parent_style.text_align {
            TextAlign::Center => row = row.justify_center(),
            TextAlign::Right => row = row.justify_end(),
            TextAlign::Left => {}
        }

        let mut items = Vec::new();
        for (offset, &i) in nodes.iter().enumerate() {
            self.push_inline_flow_items(
                i,
                parent_style,
                render_version,
                key_seed * 131 + offset,
                &mut items,
                collector,
            );
        }
        if items.is_empty() {
            return None;
        }
        Some(row.children(items).into_any_element())
    }

    fn contains_inline_box_chrome(&self, idx: usize) -> bool {
        match &self.nodes[idx].kind {
            DomNodeKind::Text(_) => false,
            DomNodeKind::Element { tag, .. } => {
                if self.nodes[idx].style.display == CssDisplay::None {
                    return false;
                }
                if tag == "kbd" || tag == "img" || self.nodes[idx].style.has_inline_box_chrome() {
                    return true;
                }
                self.nodes[idx]
                    .children
                    .iter()
                    .any(|&c| self.contains_inline_box_chrome(c))
            }
        }
    }

    fn contains_clickable_link(&self, idx: usize) -> bool {
        match &self.nodes[idx].kind {
            DomNodeKind::Text(_) => false,
            DomNodeKind::Element { tag, attrs, .. } => {
                if tag == "a" && attrs.get("href").is_some_and(|h| is_safe_link_href(h)) {
                    return true;
                }
                self.nodes[idx]
                    .children
                    .iter()
                    .any(|&c| self.contains_clickable_link(c))
            }
        }
    }

    fn push_inline_flow_items(
        &self,
        idx: usize,
        parent_style: &ComputedCss,
        render_version: u64,
        key_seed: usize,
        out: &mut Vec<AnyElement>,
        collector: &mut HtmlSegmentCollector,
    ) {
        let node = &self.nodes[idx];
        match &node.kind {
            DomNodeKind::Text(t) => {
                let collapsed = if parent_style.preserve_newlines {
                    t.clone()
                } else {
                    collapse_preserve_edge_space(t)
                };
                if collapsed.trim().is_empty() {
                    return;
                }
                let transformed = transform_text(&collapsed, parent_style.text_transform);
                let text_el = collector.build_text_element(transformed, Vec::new(), true);
                out.push(
                    div()
                        .text_color(parent_style.color)
                        .text_size(px(parent_style.font_size))
                        .font_weight(parent_style.font_weight)
                        .child(text_el)
                        .into_any_element(),
                );
            }
            DomNodeKind::Element { tag, attrs, .. } => {
                if node.style.display == CssDisplay::None {
                    return;
                }
                if tag == "br" {
                    collector.mark_block_break();
                    out.push(div().w_full().h(px(0.0)).into_any_element());
                    return;
                }
                let href = (tag == "a")
                    .then(|| attrs.get("href").cloned())
                    .flatten()
                    .filter(|h| is_safe_link_href(h));

                let mut text = String::new();
                let mut runs = Vec::new();
                for &child in &node.children {
                    self.collect_collapsed_runs(child, &node.style, &mut text, &mut runs, false);
                }
                let clean = text.trim().to_string();
                if clean.is_empty() && !node.style.has_inline_box_chrome() {
                    return;
                }

                let mut chip = div()
                    .id((
                        "html-inline",
                        (render_version as usize) ^ (key_seed * 37 + idx),
                    ))
                    .flex()
                    .items_center()
                    .flex_shrink_0();
                apply_box_style(&mut chip, &node.style, false);
                apply_text_style(&mut chip, &node.style);
                if let Some(url) = href {
                    let suppress = collector.suppress_click_flag();
                    chip = chip.cursor_pointer().on_click(move |_ev, _win, cx| {
                        if suppress.as_ref().is_some_and(|f| f.get()) {
                            return;
                        }
                        cx.stop_propagation();
                        let _ = open::that(&url);
                    });
                }
                if !clean.is_empty() {
                    let text_el = collector.build_text_element(clean, Vec::new(), true);
                    chip = chip.child(text_el);
                }
                out.push(chip.into_any_element());
            }
        }
    }

    fn collect_styled_text_runs(
        &self,
        idx: usize,
        inherited: &ComputedCss,
        out: &mut String,
        runs: &mut Vec<(Range<usize>, HighlightStyle)>,
    ) {
        let node = &self.nodes[idx];
        match &node.kind {
            DomNodeKind::Text(t) => {
                let s = transform_text(t, inherited.text_transform);
                let start = out.len();
                out.push_str(&s);
                let end = out.len();
                if start < end
                    && let Some(hl) = diff_highlight_style(inherited, &self.nodes[idx].style)
                {
                    runs.push((start..end, hl));
                }
            }
            DomNodeKind::Element { tag, .. } => {
                if node.style.display == CssDisplay::None {
                    return;
                }
                if tag == "br" {
                    out.push('\n');
                    return;
                }
                let start = out.len();
                for &c in &node.children {
                    self.collect_styled_text_runs(c, &node.style, out, runs);
                }
                let end = out.len();
                if start < end
                    && let Some(hl) = highlight_style_for_inline(&node.style, inherited)
                {
                    runs.push((start..end, hl));
                }
            }
        }
    }

    fn collect_collapsed_runs(
        &self,
        idx: usize,
        inherited: &ComputedCss,
        out: &mut String,
        runs: &mut Vec<(Range<usize>, HighlightStyle)>,
        trim_leading: bool,
    ) {
        let node = &self.nodes[idx];
        match &node.kind {
            DomNodeKind::Text(t) => {
                let mut collapsed = String::with_capacity(t.len());
                let mut prev_ws = out.is_empty() && trim_leading || out.ends_with(' ');
                for ch in t.chars() {
                    if ch.is_whitespace() {
                        if !prev_ws {
                            collapsed.push(' ');
                            prev_ws = true;
                        }
                    } else {
                        collapsed.push(ch);
                        prev_ws = false;
                    }
                }
                let transformed = transform_text(&collapsed, inherited.text_transform);
                out.push_str(&transformed);
            }
            DomNodeKind::Element { tag, .. } => {
                if node.style.display == CssDisplay::None {
                    return;
                }
                if tag == "br" {
                    out.push('\n');
                    return;
                }
                let start = out.len();
                for &c in &node.children {
                    self.collect_collapsed_runs(c, &node.style, out, runs, trim_leading);
                }
                let end = out.len();
                if start < end
                    && let Some(hl) = highlight_style_for_inline(&node.style, inherited)
                {
                    runs.push((start..end, hl));
                }
            }
        }
    }

    #[inline(never)]
    fn render_element(
        &self,
        idx: usize,
        avail_w: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: &Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        render_version: u64,
        collector: &mut HtmlSegmentCollector,
    ) -> Option<AnyElement> {
        let node = &self.nodes[idx];
        if node.style.display == CssDisplay::None {
            return None;
        }
        let DomNodeKind::Element {
            tag,
            attrs,
            details_index,
            svg_image,
            ..
        } = &node.kind
        else {
            return None;
        };

        // 1. Inline `<svg>` rendered natively via GPUI `ImageFormat::Svg`
        if tag == "svg" {
            if let Some((image_arc, w_opt, h_opt)) = svg_image {
                let mut image_el = img(image_arc.clone()).object_fit(ObjectFit::Contain);
                if let Some(w) = w_opt {
                    image_el = image_el.w(px(*w));
                } else {
                    image_el = image_el.w_full();
                }
                if let Some(h) = h_opt {
                    image_el = image_el.h(px(*h));
                }
                return Some(image_el.into_any_element());
            }
            return None;
        }

        // 2. Horizontal rule `<hr>`
        if tag == "hr" {
            let mut hr = div().w_full().h(px(1.0));
            apply_box_style(&mut hr, &node.style, false);
            if node.style.border_width.iter().all(|&w| w == 0.0) && node.style.background.is_none()
            {
                hr = hr.bg(rgb(0xd8e1ee));
            }
            return Some(hr.into_any_element());
        }

        // 3. Semantic `<table>`
        if tag == "table" || node.style.display == CssDisplay::Table {
            return Some(self.render_table(
                idx,
                avail_w,
                details_overrides,
                on_toggle_details,
                render_version,
                collector,
            ));
        }

        // 4. Interactive `<details>` / `<summary>`
        if tag == "details" {
            let d_idx = details_index.unwrap_or(0);
            let default_open = self.details_defaults.get(d_idx).copied().unwrap_or(false);
            let is_open = details_overrides
                .get(&d_idx)
                .copied()
                .unwrap_or(default_open);
            return Some(self.render_details(
                idx,
                d_idx,
                is_open,
                avail_w,
                details_overrides,
                on_toggle_details,
                render_version,
                collector,
            ));
        }

        // 5. Ordered / unordered list items `<li>`
        if tag == "li" {
            collector.mark_block_break();
            let marker = self.list_marker_for(idx);
            let mut item = div().flex().items_start().gap(px(8.0)).w_full();
            apply_box_style(&mut item, &node.style, false);
            apply_text_style(&mut item, &node.style);
            let children = self.render_children(
                idx,
                (avail_w - 24.0).max(120.0),
                details_overrides,
                on_toggle_details,
                render_version,
                collector,
            );
            collector.mark_block_break();
            item = item
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(node.style.color)
                        .child(SharedString::from(marker)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .children(children),
                );
            return Some(item.into_any_element());
        }

        // 6. Standard container element (`div`, `main`, `header`, `section`, `article`, `h1..h6`, `p`, `blockquote`, `pre`, `footer`, etc.)
        if node.style.is_block_like() {
            collector.mark_block_break();
        }
        let child_avail_w = compute_inner_width(&node.style, avail_w);
        let mut el = div().id(("html-el", (render_version as usize) ^ (idx * 97 + 13)));

        let is_grid = node.style.display == CssDisplay::Grid;
        let is_flex = matches!(
            node.style.display,
            CssDisplay::Flex | CssDisplay::InlineFlex
        );
        let center_auto = matches!(node.style.margin[1], Some(CssLength::Auto))
            && matches!(node.style.margin[3], Some(CssLength::Auto));

        if is_grid {
            let child_elem_count = node
                .children
                .iter()
                .filter(|&&c| match &self.nodes[c].kind {
                    DomNodeKind::Text(t) => !t.trim().is_empty(),
                    DomNodeKind::Element { .. } => self.nodes[c].style.display != CssDisplay::None,
                })
                .count();
            let cols = resolve_grid_cols(
                node.style.grid_cols,
                child_avail_w,
                node.style.gap_x,
                child_elem_count,
            );
            el = el.grid();
            el.style().grid_cols = Some(GridTemplate {
                repeat: cols,
                min_size: GridTemplateMinSize::Zero,
            });
            if let Some(gx) = node.style.gap_x {
                el.style().gap.width = Some(px(gx).into());
            }
            if let Some(gy) = node.style.gap_y {
                el.style().gap.height = Some(px(gy).into());
            }
        } else if is_flex {
            el = el.flex();
            el.style().flex_direction = Some(node.style.flex_direction);
            el.style().flex_wrap = Some(node.style.flex_wrap);
            if let Some(jc) = node.style.justify_content {
                el.style().justify_content = Some(jc);
            }
            if let Some(ai) = node.style.align_items {
                el.style().align_items = Some(ai);
            }
            if let Some(ac) = node.style.align_content {
                el.style().align_content = Some(ac);
            }
            if let Some(gx) = node.style.gap_x {
                el.style().gap.width = Some(px(gx).into());
            }
            if let Some(gy) = node.style.gap_y {
                el.style().gap.height = Some(px(gy).into());
            }
        } else if node.style.display == CssDisplay::InlineBlock {
            el = el.flex().items_center().flex_shrink_0();
        } else {
            el = el.flex().flex_col();
        }

        // Apply full-width default to block-level containers unless explicit width is set
        if node.style.is_block_like() && node.style.width.is_none() {
            el = el.w_full();
        }
        el = el.min_w_0();

        apply_box_style(&mut el, &node.style, center_auto);
        apply_text_style(&mut el, &node.style);

        // Clickable block-level `<a href="...">`
        if tag == "a"
            && let Some(href) = attrs.get("href").filter(|h| is_safe_link_href(h)).cloned()
        {
            let suppress = collector.suppress_click_flag();
            el = el.cursor_pointer().on_click(move |_ev, _win, cx| {
                if suppress.as_ref().is_some_and(|f| f.get()) {
                    return;
                }
                cx.stop_propagation();
                let _ = open::that(&href);
            });
        }

        let children = self.render_children(
            idx,
            child_avail_w,
            details_overrides,
            on_toggle_details,
            render_version,
            collector,
        );
        if node.style.is_block_like() {
            collector.mark_block_break();
        }
        el = el.children(children);

        if center_auto {
            // `margin: 0 auto` centering wrapper
            let mut wrapper = div().w_full().flex().justify_center();
            if let Some(mt) = node.style.margin[0].and_then(CssLength::to_px) {
                wrapper = wrapper.mt(px(mt));
            }
            if let Some(mb) = node.style.margin[2].and_then(CssLength::to_px) {
                wrapper = wrapper.mb(px(mb));
            }
            Some(wrapper.child(el).into_any_element())
        } else {
            Some(el.into_any_element())
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_details(
        &self,
        idx: usize,
        details_index: usize,
        is_open: bool,
        avail_w: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: &Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        render_version: u64,
        collector: &mut HtmlSegmentCollector,
    ) -> AnyElement {
        collector.mark_block_break();
        let node = &self.nodes[idx];
        let mut container = div().w_full().flex().flex_col();
        apply_box_style(&mut container, &node.style, false);
        apply_text_style(&mut container, &node.style);

        let mut summary_idx = None;
        let mut body_children = Vec::new();
        for &c in &node.children {
            if summary_idx.is_none()
                && matches!(&self.nodes[c].kind, DomNodeKind::Element { tag, .. } if tag == "summary")
            {
                summary_idx = Some(c);
            } else {
                body_children.push(c);
            }
        }

        let disclosure = if is_open { "▾" } else { "▸" };
        let summary_style = summary_idx
            .map(|s| self.nodes[s].style.clone())
            .unwrap_or_else(|| node.style.clone());
        let summary_children = if let Some(s_idx) = summary_idx {
            self.render_children(
                s_idx,
                avail_w,
                details_overrides,
                on_toggle_details,
                render_version,
                collector,
            )
        } else {
            vec![collector.build_text_element("Details".to_string(), Vec::new(), false)]
        };

        let mut summary_row = div()
            .id((
                "html-details-summary",
                (render_version as usize) ^ (details_index * 53 + 7),
            ))
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer();
        apply_text_style(&mut summary_row, &summary_style);
        if let Some(cb) = on_toggle_details.clone() {
            let suppress = collector.suppress_click_flag();
            summary_row = summary_row.on_click(move |_ev, win, cx| {
                if suppress.as_ref().is_some_and(|f| f.get()) {
                    return;
                }
                cx.stop_propagation();
                cb(details_index, win, cx);
            });
        }
        summary_row = summary_row
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.0))
                    .child(SharedString::from(disclosure)),
            )
            .child(div().flex_1().min_w_0().children(summary_children));

        container = container.child(summary_row);

        if is_open {
            collector.mark_block_break();
            let mut body_box = div().w_full().flex().flex_col();
            for c in body_children {
                match &self.nodes[c].kind {
                    DomNodeKind::Text(t) if !t.trim().is_empty() => {
                        body_box = body_box.child(collector.build_text_element(
                            t.trim().to_string(),
                            Vec::new(),
                            false,
                        ));
                    }
                    DomNodeKind::Element { .. } => {
                        if let Some(el) = self.render_element(
                            c,
                            avail_w,
                            details_overrides,
                            on_toggle_details,
                            render_version,
                            collector,
                        ) {
                            body_box = body_box.child(el);
                        }
                    }
                    _ => {}
                }
            }
            container = container.child(body_box);
        }
        collector.mark_block_break();

        container.into_any_element()
    }

    #[inline(never)]
    fn render_table(
        &self,
        table_idx: usize,
        avail_w: f32,
        details_overrides: &HashMap<usize, bool>,
        on_toggle_details: &Option<Rc<dyn Fn(usize, &mut Window, &mut App)>>,
        render_version: u64,
        collector: &mut HtmlSegmentCollector,
    ) -> AnyElement {
        let table_node = &self.nodes[table_idx];
        let mut table_el = div().w_full().flex().flex_col();
        apply_box_style(&mut table_el, &table_node.style, false);
        apply_text_style(&mut table_el, &table_node.style);

        // Collect all <tr> nodes from direct children and thead/tbody/tfoot
        let mut rows = Vec::new();
        for &c in &table_node.children {
            if let DomNodeKind::Element { tag, .. } = &self.nodes[c].kind {
                if tag == "tr" {
                    rows.push(c);
                } else if matches!(tag.as_str(), "thead" | "tbody" | "tfoot") {
                    for &rc in &self.nodes[c].children {
                        if matches!(&self.nodes[rc].kind, DomNodeKind::Element { tag: rt, .. } if rt == "tr")
                        {
                            rows.push(rc);
                        }
                    }
                }
            }
        }

        let max_cols = rows
            .iter()
            .map(|&r| {
                self.nodes[r]
                    .children
                    .iter()
                    .filter(|&&c| {
                        matches!(&self.nodes[c].kind, DomNodeKind::Element { tag, .. } if tag == "th" || tag == "td")
                    })
                    .count()
            })
            .max()
            .unwrap_or(1)
            .max(1);
        let cell_w = (avail_w / max_cols as f32).max(60.0);

        for row_idx in rows {
            collector.mark_block_break();
            let row_node = &self.nodes[row_idx];
            let mut row_el = div().w_full().flex().items_stretch();
            apply_box_style(&mut row_el, &row_node.style, false);

            let cells: Vec<usize> = row_node
                .children
                .iter()
                .copied()
                .filter(|&c| {
                    matches!(&self.nodes[c].kind, DomNodeKind::Element { tag, .. } if tag == "th" || tag == "td")
                })
                .collect();

            for (ci, cell_idx) in cells.into_iter().enumerate() {
                if ci > 0 {
                    collector.mark_cell_tab();
                }
                let cell_node = &self.nodes[cell_idx];
                let mut cell_el = div().flex_1().min_w_0().flex().flex_col().justify_center();
                match cell_node.style.text_align {
                    TextAlign::Center => cell_el = cell_el.items_center(),
                    TextAlign::Right => cell_el = cell_el.items_end(),
                    TextAlign::Left => cell_el = cell_el.items_start(),
                }
                apply_box_style(&mut cell_el, &cell_node.style, false);
                apply_text_style(&mut cell_el, &cell_node.style);
                let children = self.render_children(
                    cell_idx,
                    cell_w,
                    details_overrides,
                    on_toggle_details,
                    render_version,
                    collector,
                );
                cell_el = cell_el.children(children);
                row_el = row_el.child(cell_el);
            }

            table_el = table_el.child(row_el);
        }
        collector.mark_block_break();

        table_el.into_any_element()
    }

    fn list_marker_for(&self, li_idx: usize) -> String {
        let Some(parent) = self.nodes[li_idx].parent else {
            return "•".into();
        };
        if let DomNodeKind::Element { tag, .. } = &self.nodes[parent].kind
            && tag == "ol"
        {
            let pos = self.nodes[parent]
                .children
                .iter()
                .filter(|&&c| matches!(&self.nodes[c].kind, DomNodeKind::Element { tag, .. } if tag == "li"))
                .position(|&c| c == li_idx)
                .map(|p| p + 1)
                .unwrap_or(1);
            return format!("{pos}.");
        }
        "•".into()
    }
}

/// Render a standalone HTML document preview with full embedded CSS support.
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
    let doc = HtmlPreviewDocument::parse(content);
    Some(doc.render_to_gpui(render_version, 960.0, &HashMap::new(), None))
}

// ============================================================================
// Interactive HTML Preview Text Selection (`TASK-179`)
// ============================================================================

/// Ordered position inside an HTML preview document's rendered text segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct HtmlTextPos {
    pub segment: usize,
    pub byte_offset: usize,
}

/// One visual text segment emitted during HTML preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlTextSegment {
    pub index: usize,
    pub text: String,
    pub separator_before: &'static str,
}

/// Painted text run recorded during GPUI `prepaint` for exact pointer hit-testing.
#[derive(Clone)]
struct HtmlPaintedRun {
    segment_index: usize,
    text: SharedString,
    layout: TextLayout,
    bounds: Bounds<Pixels>,
}

/// Interactive text selection state for standalone HTML Read preview.
#[derive(Clone)]
pub struct HtmlSelectionState {
    pub segments: Vec<HtmlTextSegment>,
    painted_runs: Rc<RefCell<Vec<HtmlPaintedRun>>>,
    pub anchor: Option<HtmlTextPos>,
    pub head: Option<HtmlTextPos>,
    pub is_dragging: bool,
    drag_start: Option<Point<Pixels>>,
    suppress_next_click: Rc<Cell<bool>>,
}

impl Default for HtmlSelectionState {
    fn default() -> Self {
        Self::new()
    }
}

impl HtmlSelectionState {
    pub fn new() -> Self {
        Self {
            segments: Vec::new(),
            painted_runs: Rc::new(RefCell::new(Vec::new())),
            anchor: None,
            head: None,
            is_dragging: false,
            drag_start: None,
            suppress_next_click: Rc::new(Cell::new(false)),
        }
    }

    /// Clear selection, painted runs, and segments (used when opening a new document).
    pub fn reset(&mut self) {
        self.segments.clear();
        self.painted_runs.borrow_mut().clear();
        self.anchor = None;
        self.head = None;
        self.is_dragging = false;
        self.drag_start = None;
        self.suppress_next_click.set(false);
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.head = None;
        self.is_dragging = false;
        self.drag_start = None;
    }

    pub fn ordered_range(&self) -> Option<(HtmlTextPos, HtmlTextPos)> {
        let (a, h) = (self.anchor?, self.head?);
        if a == h {
            None
        } else if a < h {
            Some((a, h))
        } else {
            Some((h, a))
        }
    }

    pub fn has_selection(&self) -> bool {
        self.ordered_range().is_some()
    }

    pub fn set_selection(&mut self, anchor: HtmlTextPos, head: HtmlTextPos) {
        self.anchor = Some(anchor);
        self.head = Some(head);
    }

    pub fn select_all(&mut self) {
        let Some(last) = self.segments.last() else {
            self.clear_selection();
            return;
        };
        self.anchor = Some(HtmlTextPos {
            segment: 0,
            byte_offset: 0,
        });
        self.head = Some(HtmlTextPos {
            segment: last.index,
            byte_offset: last.text.len(),
        });
        self.is_dragging = false;
    }

    /// Extract the selected text with clean block newlines, table tabs, and inline spacing.
    pub fn selected_text(&self) -> String {
        let Some((start, end)) = self.ordered_range() else {
            return String::new();
        };
        extract_html_selection_text(&self.segments, start, end)
    }

    pub fn begin_drag(&mut self, pos: Point<Pixels>, click_count: usize) {
        self.suppress_next_click.set(false);
        self.drag_start = Some(pos);
        let Some(hit) = self.hit_test(pos) else {
            self.clear_selection();
            return;
        };
        if click_count >= 3 {
            if let Some(seg) = self.segments.get(hit.segment) {
                self.anchor = Some(HtmlTextPos {
                    segment: hit.segment,
                    byte_offset: 0,
                });
                self.head = Some(HtmlTextPos {
                    segment: hit.segment,
                    byte_offset: seg.text.len(),
                });
                self.is_dragging = false;
                self.suppress_next_click.set(true);
            }
            return;
        }
        if click_count == 2 {
            if let Some(seg) = self.segments.get(hit.segment)
                && let Some(range) = html_word_range(&seg.text, hit.byte_offset)
            {
                self.anchor = Some(HtmlTextPos {
                    segment: hit.segment,
                    byte_offset: range.start,
                });
                self.head = Some(HtmlTextPos {
                    segment: hit.segment,
                    byte_offset: range.end,
                });
                self.is_dragging = false;
                self.suppress_next_click.set(true);
            }
            return;
        }
        self.anchor = Some(hit);
        self.head = Some(hit);
        self.is_dragging = true;
    }

    pub fn update_drag(&mut self, pos: Point<Pixels>) -> bool {
        if !self.is_dragging {
            return false;
        }
        if let Some(start_pt) = self.drag_start {
            let dx: f32 = (pos.x - start_pt.x).into();
            let dy: f32 = (pos.y - start_pt.y).into();
            if dx * dx + dy * dy >= 16.0 {
                self.suppress_next_click.set(true);
            }
        }
        let Some(hit) = self.hit_test(pos) else {
            return false;
        };
        if self.head != Some(hit) {
            self.head = Some(hit);
            return true;
        }
        false
    }

    pub fn end_drag(&mut self) {
        self.is_dragging = false;
        self.drag_start = None;
    }

    fn hit_test(&self, point: Point<Pixels>) -> Option<HtmlTextPos> {
        let runs = self.painted_runs.borrow();
        if runs.is_empty() {
            return None;
        }
        let run = runs
            .iter()
            .find(|r| r.bounds.contains(&point))
            .or_else(|| {
                runs.iter().min_by(|a, b| {
                    let a_out = point.y < a.bounds.top() || point.y >= a.bounds.bottom();
                    let b_out = point.y < b.bounds.top() || point.y >= b.bounds.bottom();
                    a_out.cmp(&b_out).then_with(|| {
                        let ad = html_dist_sq(point, a.bounds);
                        let bd = html_dist_sq(point, b.bounds);
                        ad.total_cmp(&bd)
                    })
                })
            })?;
        let idx = run
            .layout
            .index_for_position(point)
            .unwrap_or_else(|ix| ix)
            .min(run.text.len());
        let clamped = html_floor_char_boundary(&run.text, idx);
        Some(HtmlTextPos {
            segment: run.segment_index,
            byte_offset: clamped,
        })
    }
}

fn html_dist_sq(pt: Point<Pixels>, b: Bounds<Pixels>) -> f32 {
    let dx: f32 = (b.left() - pt.x).max(pt.x - b.right()).max(px(0.0)).into();
    let dy: f32 = (b.top() - pt.y).max(pt.y - b.bottom()).max(px(0.0)).into();
    dx * dx + dy * dy
}

fn html_floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn html_ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

/// Word boundary helper for double-click selection inside rendered HTML.
pub fn html_word_range(text: &str, offset: usize) -> Option<Range<usize>> {
    if text.is_empty() {
        return None;
    }
    let mut pos = html_floor_char_boundary(text, offset);
    if pos == text.len() {
        pos = text.char_indices().last()?.0;
    }
    let ch = text[pos..].chars().next()?;
    let classify = |c: char| -> u8 {
        if c == '_' || c.is_alphanumeric() {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        }
    };
    let kind = classify(ch);
    let mut start = pos;
    if kind != 0 {
        for (i, c) in text[..pos].char_indices().rev() {
            if classify(c) == kind {
                start = i;
            } else {
                break;
            }
        }
    }
    let mut end = pos + ch.len_utf8();
    if kind != 0 {
        for (rel, c) in text[end..].char_indices() {
            if classify(c) == kind {
                end = pos + ch.len_utf8() + rel + c.len_utf8();
            } else {
                break;
            }
        }
    }
    Some(start..end)
}

/// Extract clean copy text from an ordered range across `HtmlTextSegment`s.
pub fn extract_html_selection_text(
    segments: &[HtmlTextSegment],
    start: HtmlTextPos,
    end: HtmlTextPos,
) -> String {
    if segments.is_empty() || start >= end {
        return String::new();
    }
    let mut out = String::new();
    let last_idx = end.segment.min(segments.len() - 1);
    for (seg_idx, seg) in segments
        .iter()
        .enumerate()
        .take(last_idx + 1)
        .skip(start.segment)
    {
        let s = if seg_idx == start.segment {
            html_floor_char_boundary(&seg.text, start.byte_offset)
        } else {
            0
        };
        let e = if seg_idx == end.segment {
            html_ceil_char_boundary(&seg.text, end.byte_offset)
        } else {
            seg.text.len()
        };
        if s >= e {
            continue;
        }
        let slice = &seg.text[s..e];
        if !out.is_empty() {
            if !seg.separator_before.is_empty() {
                out.push_str(seg.separator_before);
            } else if !out.ends_with(char::is_whitespace) && !slice.starts_with(char::is_whitespace)
            {
                out.push(' ');
            }
        }
        out.push_str(slice);
    }
    out
}

/// Sweep-merge base CSS inline `HighlightStyle` runs with an optional selection highlight layer
/// so syntax/inline colors and font weights are preserved underneath the selection background.
fn merge_html_highlights(
    len: usize,
    mut layers: Vec<(Range<usize>, HighlightStyle)>,
    selection: Option<(Range<usize>, Hsla)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if let Some((sel_range, sel_bg)) = selection
        && sel_range.start < sel_range.end
    {
        layers.push((
            sel_range,
            HighlightStyle {
                background_color: Some(sel_bg),
                ..Default::default()
            },
        ));
    }
    if layers.is_empty() || len == 0 {
        return Vec::new();
    }
    let mut events = Vec::with_capacity(layers.len() * 2 + 2);
    for (ix, (range, _)) in layers.iter().enumerate() {
        let s = range.start.min(len);
        let e = range.end.min(len);
        if s < e {
            events.push((s, ix, true));
            events.push((e, ix, false));
        }
    }
    events.sort_unstable();
    let mut active: [BTreeSet<usize>; 7] = Default::default();
    let mut output = Vec::with_capacity(events.len() + 1);
    let mut pos = 0usize;
    let mut ev_ix = 0usize;
    while pos < len {
        while ev_ix < events.len() && events[ev_ix].0 == pos {
            let (_, ix, entering) = events[ev_ix];
            let st = &layers[ix].1;
            let flags = [
                st.color.is_some(),
                st.background_color.is_some(),
                st.font_weight.is_some(),
                st.font_style.is_some(),
                st.underline.is_some(),
                st.strikethrough.is_some(),
                st.fade_out.is_some(),
            ];
            for (field, is_set) in flags.into_iter().enumerate() {
                if is_set {
                    if entering {
                        active[field].insert(ix);
                    } else {
                        active[field].remove(&ix);
                    }
                }
            }
            ev_ix += 1;
        }
        let next = events.get(ev_ix).map_or(len, |e| e.0);
        if pos < next {
            let mut merged = HighlightStyle::default();
            if let Some(&ix) = active[0].last() {
                merged.color = layers[ix].1.color;
            }
            if let Some(&ix) = active[1].last() {
                merged.background_color = layers[ix].1.background_color;
            }
            if let Some(&ix) = active[2].last() {
                merged.font_weight = layers[ix].1.font_weight;
            }
            if let Some(&ix) = active[3].last() {
                merged.font_style = layers[ix].1.font_style;
            }
            if let Some(&ix) = active[4].last() {
                merged.underline = layers[ix].1.underline;
            }
            if let Some(&ix) = active[5].last() {
                merged.strikethrough = layers[ix].1.strikethrough;
            }
            if let Some(&ix) = active[6].last() {
                merged.fade_out = layers[ix].1.fade_out;
            }
            if merged != HighlightStyle::default() {
                output.push((pos..next, merged));
            }
        }
        pos = next;
    }
    output
}

struct HtmlRenderSelectionCtx {
    ordered_range: Option<(HtmlTextPos, HtmlTextPos)>,
    painted_runs: Rc<RefCell<Vec<HtmlPaintedRun>>>,
    suppress_next_click: Rc<Cell<bool>>,
    selection_color: Hsla,
}

impl HtmlRenderSelectionCtx {
    fn segment_range(&self, seg_idx: usize, text_len: usize) -> Option<Range<usize>> {
        let (start, end) = self.ordered_range?;
        if seg_idx < start.segment || seg_idx > end.segment || text_len == 0 {
            return None;
        }
        let s = if seg_idx == start.segment {
            start.byte_offset.min(text_len)
        } else {
            0
        };
        let e = if seg_idx == end.segment {
            end.byte_offset.min(text_len)
        } else {
            text_len
        };
        (s < e).then_some(s..e)
    }
}

struct HtmlSegmentCollector {
    segments: Vec<HtmlTextSegment>,
    pending_sep: &'static str,
    render_ctx: Option<HtmlRenderSelectionCtx>,
}

impl HtmlSegmentCollector {
    fn new(render_ctx: Option<HtmlRenderSelectionCtx>) -> Self {
        Self {
            segments: Vec::new(),
            pending_sep: "",
            render_ctx,
        }
    }

    fn suppress_click_flag(&self) -> Option<Rc<Cell<bool>>> {
        self.render_ctx
            .as_ref()
            .map(|ctx| ctx.suppress_next_click.clone())
    }

    fn mark_block_break(&mut self) {
        if !self.segments.is_empty() {
            self.pending_sep = "\n";
        }
    }

    fn mark_cell_tab(&mut self) {
        if !self.segments.is_empty() {
            self.pending_sep = "\t";
        }
    }

    fn push_segment(&mut self, text: String) -> usize {
        let index = self.segments.len();
        let sep = if index == 0 { "" } else { self.pending_sep };
        self.pending_sep = "\n";
        self.segments.push(HtmlTextSegment {
            index,
            text,
            separator_before: sep,
        });
        index
    }

    fn push_inline_segment(&mut self, text: String) -> usize {
        let index = self.segments.len();
        let sep = if index == 0 { "" } else { self.pending_sep };
        self.pending_sep = "";
        self.segments.push(HtmlTextSegment {
            index,
            text,
            separator_before: sep,
        });
        index
    }

    fn build_text_element(
        &mut self,
        text: String,
        runs: Vec<(Range<usize>, HighlightStyle)>,
        is_inline_sibling: bool,
    ) -> AnyElement {
        let seg_idx = if is_inline_sibling {
            self.push_inline_segment(text.clone())
        } else {
            self.push_segment(text.clone())
        };
        let shared = SharedString::from(text);
        if let Some(ctx) = &self.render_ctx {
            let sel = ctx
                .segment_range(seg_idx, shared.len())
                .map(|r| (r, ctx.selection_color));
            let merged = merge_html_highlights(shared.len(), runs, sel);
            let mut st = StyledText::new(shared.clone());
            if !merged.is_empty() {
                st = st.with_highlights(merged);
            }
            SelectableHtmlText {
                segment_index: seg_idx,
                text: shared,
                styled_text: st,
                painted_runs: ctx.painted_runs.clone(),
            }
            .into_any_element()
        } else {
            let mut st = StyledText::new(shared);
            if !runs.is_empty() {
                st = st.with_highlights(runs);
            }
            st.into_any_element()
        }
    }
}

/// Custom GPUI text element that renders `StyledText` and registers its shaped `TextLayout`
/// and exact screen `Bounds<Pixels>` for interactive click/drag HTML text selection.
struct SelectableHtmlText {
    segment_index: usize,
    text: SharedString,
    styled_text: StyledText,
    painted_runs: Rc<RefCell<Vec<HtmlPaintedRun>>>,
}

impl IntoElement for SelectableHtmlText {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for SelectableHtmlText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedInteger(
            "html-sel-text".into(),
            self.segment_index as u64,
        ))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled_text.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.styled_text
            .prepaint(id, inspector, bounds, &mut (), window, cx);
        self.painted_runs.borrow_mut().push(HtmlPaintedRun {
            segment_index: self.segment_index,
            text: self.text.clone(),
            layout: self.styled_text.layout().clone(),
            bounds,
        });
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.styled_text
            .paint(id, inspector, bounds, &mut (), &mut (), window, cx);
    }
}

// ============================================================================
// DOM Arena Construction & SVG Serialization
// ============================================================================

fn build_arena(
    handle: &Handle,
    parent: Option<usize>,
    nodes: &mut Vec<DomNode>,
    styles_raw: &mut Vec<String>,
    details_defaults: &mut Vec<bool>,
    html_idx: &mut Option<usize>,
    body_idx: &mut Option<usize>,
) {
    match &handle.data {
        NodeData::Document => {
            for child in handle.children.borrow().iter() {
                build_arena(
                    child,
                    parent,
                    nodes,
                    styles_raw,
                    details_defaults,
                    html_idx,
                    body_idx,
                );
            }
        }
        NodeData::Element { name, attrs, .. } => {
            let tag = name.local.to_string().to_ascii_lowercase();

            // Strict sandbox: NEVER descend into script/iframe/object/embed/noscript/template
            if matches!(
                tag.as_str(),
                "script" | "noscript" | "iframe" | "object" | "embed" | "template"
            ) {
                return;
            }

            // Collect embedded `<style>` blocks from anywhere in document
            if tag == "style" {
                let mut css = String::new();
                collect_raw_text(handle, &mut css);
                if !css.trim().is_empty() {
                    styles_raw.push(css);
                }
                return;
            }

            // Descend into `<head>` ONLY to harvest `<style>` blocks (never render `<title>`/`<meta>`/`<link>`)
            if tag == "head" {
                for child in handle.children.borrow().iter() {
                    collect_styles_only(child, styles_raw);
                }
                return;
            }

            let mut attr_map = HashMap::new();
            let mut id = None;
            let mut classes = Vec::new();
            for attr in attrs.borrow().iter() {
                let key = attr.name.local.to_string().to_ascii_lowercase();
                // Strip all inline event handlers (`on*=`)
                if key.starts_with("on") {
                    continue;
                }
                let val = attr.value.to_string();
                if (key == "href" || key == "src")
                    && val.trim().to_ascii_lowercase().starts_with("javascript:")
                {
                    continue;
                }
                if key == "id" && !val.trim().is_empty() {
                    id = Some(val.trim().to_string());
                } else if key == "class" {
                    classes = val.split_whitespace().map(|s| s.to_string()).collect();
                }
                attr_map.insert(key, val);
            }

            let details_index = if tag == "details" {
                let idx = details_defaults.len();
                details_defaults.push(attr_map.contains_key("open"));
                Some(idx)
            } else {
                None
            };

            let svg_image = if tag == "svg" {
                serialize_svg_element(handle)
            } else {
                None
            };

            let my_idx = nodes.len();
            if tag == "html" && html_idx.is_none() {
                *html_idx = Some(my_idx);
            } else if tag == "body" && body_idx.is_none() {
                *body_idx = Some(my_idx);
            }

            nodes.push(DomNode {
                parent,
                children: Vec::new(),
                kind: DomNodeKind::Element {
                    tag: tag.clone(),
                    id,
                    classes,
                    attrs: attr_map,
                    details_index,
                    svg_image,
                },
                style: ComputedCss::default(),
                vars: HashMap::new(),
            });

            if let Some(p) = parent {
                nodes[p].children.push(my_idx);
            }

            // Do not add SVG children into the HTML box tree — SVG is rendered as a single vector Image
            if tag == "svg" {
                return;
            }

            for child in handle.children.borrow().iter() {
                build_arena(
                    child,
                    Some(my_idx),
                    nodes,
                    styles_raw,
                    details_defaults,
                    html_idx,
                    body_idx,
                );
            }
        }
        NodeData::Text { contents } => {
            let text = contents.borrow().to_string();
            if text.is_empty() {
                return;
            }
            let Some(p) = parent else {
                return;
            };
            let my_idx = nodes.len();
            nodes.push(DomNode {
                parent: Some(p),
                children: Vec::new(),
                kind: DomNodeKind::Text(text),
                style: ComputedCss::default(),
                vars: HashMap::new(),
            });
            nodes[p].children.push(my_idx);
        }
        _ => {}
    }
}

fn collect_styles_only(handle: &Handle, styles_raw: &mut Vec<String>) {
    if let NodeData::Element { name, .. } = &handle.data {
        let tag = name.local.to_string().to_ascii_lowercase();
        if tag == "style" {
            let mut css = String::new();
            collect_raw_text(handle, &mut css);
            if !css.trim().is_empty() {
                styles_raw.push(css);
            }
            return;
        }
        for child in handle.children.borrow().iter() {
            collect_styles_only(child, styles_raw);
        }
    }
}

fn collect_raw_text(handle: &Handle, out: &mut String) {
    match &handle.data {
        NodeData::Text { contents } => out.push_str(&contents.borrow()),
        NodeData::Element { .. } => {
            for c in handle.children.borrow().iter() {
                collect_raw_text(c, out);
            }
        }
        _ => {}
    }
}

/// Serialize an inline `<svg>` DOM subtree into valid standalone SVG XML for GPUI's `resvg` renderer.
fn serialize_svg_element(handle: &Handle) -> Option<(Arc<Image>, Option<f32>, Option<f32>)> {
    let NodeData::Element { attrs, .. } = &handle.data else {
        return None;
    };
    let mut vb_w: Option<f32> = None;
    let mut vb_h: Option<f32> = None;
    let mut attr_w: Option<f32> = None;
    let mut attr_h: Option<f32> = None;
    let mut width_is_percent = false;

    for attr in attrs.borrow().iter() {
        let k = attr.name.local.to_string();
        let v = attr.value.to_string();
        if k.eq_ignore_ascii_case("viewbox") {
            let nums: Vec<f32> = v
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter_map(|s| s.trim().parse::<f32>().ok())
                .collect();
            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                vb_w = Some(nums[2]);
                vb_h = Some(nums[3]);
            }
        } else if k.eq_ignore_ascii_case("width") {
            if v.trim().ends_with('%') {
                width_is_percent = true;
            } else if let Some(px_v) = parse_plain_px(&v) {
                attr_w = Some(px_v);
            }
        } else if k.eq_ignore_ascii_case("height")
            && let Some(px_v) = parse_plain_px(&v)
        {
            attr_h = Some(px_v);
        }
    }

    let xml_w = attr_w.or(vb_w).unwrap_or(480.0);
    let xml_h = attr_h.or(vb_h).unwrap_or(160.0);

    let mut xml = String::new();
    serialize_svg_node(handle, true, Some((xml_w, xml_h)), &mut xml);
    let image = Arc::new(Image::from_bytes(ImageFormat::Svg, xml.into_bytes()));
    let display_w = if width_is_percent { None } else { attr_w };
    let display_h = attr_h.or(vb_h);
    Some((image, display_w, display_h))
}

fn serialize_svg_node(
    handle: &Handle,
    is_root: bool,
    forced_dims: Option<(f32, f32)>,
    out: &mut String,
) {
    match &handle.data {
        NodeData::Element { name, attrs, .. } => {
            let raw_tag = name.local.to_string();
            // Fix camelCase SVG tag names lowercased by HTML5 parser (`lineargradient` -> `linearGradient`)
            let tag = canonical_svg_tag(&raw_tag);
            if matches!(
                tag,
                "script" | "foreignObject" | "iframe" | "object" | "embed"
            ) {
                return;
            }
            out.push('<');
            out.push_str(tag);
            let mut has_xmlns = false;
            let mut has_w = false;
            let mut has_h = false;
            for attr in attrs.borrow().iter() {
                let raw_k = attr.name.local.to_string();
                if raw_k.to_ascii_lowercase().starts_with("on") {
                    continue;
                }
                let k = canonical_svg_attr(&raw_k);
                let mut v = attr.value.to_string();
                if k == "xmlns" {
                    has_xmlns = true;
                }
                if is_root && k == "width" {
                    has_w = true;
                    if v.trim().ends_with('%')
                        && let Some((fw, _)) = forced_dims
                    {
                        v = format!("{fw}");
                    }
                }
                if is_root && k == "height" {
                    has_h = true;
                    if v.trim().ends_with('%')
                        && let Some((_, fh)) = forced_dims
                    {
                        v = format!("{fh}");
                    }
                }
                out.push(' ');
                out.push_str(k);
                out.push_str("=\"");
                out.push_str(&escape_xml_attr(&v));
                out.push('"');
            }
            if is_root {
                if !has_xmlns {
                    out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
                }
                if !has_w && let Some((fw, _)) = forced_dims {
                    out.push_str(&format!(" width=\"{fw}\""));
                }
                if !has_h && let Some((_, fh)) = forced_dims {
                    out.push_str(&format!(" height=\"{fh}\""));
                }
            }
            let children = handle.children.borrow();
            if children.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                for c in children.iter() {
                    serialize_svg_node(c, false, None, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
        NodeData::Text { contents } => {
            out.push_str(&escape_xml_text(&contents.borrow()));
        }
        _ => {}
    }
}

fn canonical_svg_tag(tag: &str) -> &str {
    match tag {
        "lineargradient" => "linearGradient",
        "radialgradient" => "radialGradient",
        "clippath" => "clipPath",
        "textpath" => "textPath",
        "foreignobject" => "foreignObject",
        "fegaussianblur" => "feGaussianBlur",
        "feoffset" => "feOffset",
        "feblend" => "feBlend",
        "fecolormatrix" => "feColorMatrix",
        _ => tag,
    }
}

fn canonical_svg_attr(attr: &str) -> &str {
    match attr {
        "viewbox" => "viewBox",
        "preserveaspectratio" => "preserveAspectRatio",
        "gradientunits" => "gradientUnits",
        "gradienttransform" => "gradientTransform",
        "spreadmethod" => "spreadMethod",
        "patternunits" => "patternUnits",
        "clippathunits" => "clipPathUnits",
        _ => attr,
    }
}

fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ============================================================================
// CSS Stylesheet & Selector Parser
// ============================================================================

fn parse_stylesheet(raw_css: &str) -> Vec<CssRule> {
    let cleaned = CSS_COMMENT_RE.replace_all(raw_css, "");
    let mut rules = Vec::new();
    let mut order = 0usize;
    parse_css_block(&cleaned, &mut rules, &mut order);
    rules
}

fn parse_css_block(css: &str, rules: &mut Vec<CssRule>, order: &mut usize) {
    let bytes = css.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'@' {
            let start = i;
            // Find `{` or `;`
            while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b';' {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == b';' {
                i += 1;
                continue;
            }
            let prelude = css[start..i].trim();
            let block_start = i + 1;
            let block_end = find_matching_brace(css, i);
            let inner = &css[block_start..block_end];
            if prelude.to_ascii_lowercase().starts_with("@media") && evaluate_media_query(prelude) {
                parse_css_block(inner, rules, order);
            }
            i = (block_end + 1).min(bytes.len());
            continue;
        }

        let sel_start = i;
        while i < bytes.len() && bytes[i] != b'{' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let selector_list = css[sel_start..i].trim();
        let body_start = i + 1;
        let body_end = find_matching_brace(css, i);
        let decl_block = &css[body_start..body_end];
        let declarations = parse_declarations(decl_block);
        if !declarations.is_empty() {
            for sel_str in split_top_level(selector_list, ',') {
                if let Some(selector) = parse_complex_selector(sel_str) {
                    rules.push(CssRule {
                        selector,
                        declarations: declarations.clone(),
                        order: *order,
                    });
                    *order += 1;
                }
            }
        }
        i = (body_end + 1).min(bytes.len());
    }
}

fn find_matching_brace(s: &str, open_idx: usize) -> usize {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut in_quote: Option<u8> = None;
    let mut i = open_idx;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                in_quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => in_quote = Some(b),
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    bytes.len()
}

fn evaluate_media_query(prelude: &str) -> bool {
    let lower = prelude.to_ascii_lowercase();
    if lower.contains("print") && !lower.contains("screen") {
        return false;
    }
    if lower.contains("prefers-color-scheme: dark") || lower.contains("prefers-color-scheme:dark") {
        return false;
    }
    if let Some(pos) = lower.find("max-width:") {
        let rest = &lower[pos + "max-width:".len()..];
        let num_str: String = rest
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(max_w) = num_str.parse::<f32>()
            && max_w < 768.0
        {
            return false;
        }
    }
    true
}

fn parse_declarations(block: &str) -> Vec<CssDeclaration> {
    let mut out = Vec::new();
    for raw in split_top_level(block, ';') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((prop, val_raw)) = trimmed.split_once(':') else {
            continue;
        };
        let prop_trimmed = prop.trim();
        if prop_trimmed.is_empty() {
            continue;
        }
        let property = if prop_trimmed.starts_with("--") {
            prop_trimmed.to_string()
        } else {
            prop_trimmed.to_ascii_lowercase()
        };
        let val_trimmed = val_raw.trim();
        let (value, important) =
            if let Some(idx) = val_trimmed.to_ascii_lowercase().rfind("!important") {
                (val_trimmed[..idx].trim().to_string(), true)
            } else {
                (val_trimmed.to_string(), false)
            };
        if !value.is_empty() {
            out.push(CssDeclaration {
                property,
                value,
                important,
            });
        }
    }
    out
}

fn split_top_level(s: &str, delim: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => paren += 1,
            ')' => paren = (paren - 1).max(0),
            '[' => bracket += 1,
            ']' => bracket = (bracket - 1).max(0),
            c if c == delim && paren == 0 && bracket == 0 => {
                out.push(&s[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    if start <= s.len() {
        out.push(&s[start..]);
    }
    out
}

fn parse_complex_selector(raw: &str) -> Option<ComplexSelector> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let mut parts: Vec<(Option<Combinator>, CompoundSelector)> = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut pending_comb: Option<Combinator> = None;

    while i < bytes.len() {
        let mut saw_ws = false;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            saw_ws = true;
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if !parts.is_empty() {
            match bytes[i] {
                b'>' => {
                    pending_comb = Some(Combinator::Child);
                    i += 1;
                    continue;
                }
                b'+' => {
                    pending_comb = Some(Combinator::AdjacentSibling);
                    i += 1;
                    continue;
                }
                b'~' => {
                    pending_comb = Some(Combinator::GeneralSibling);
                    i += 1;
                    continue;
                }
                _ if saw_ws && pending_comb.is_none() => {
                    pending_comb = Some(Combinator::Descendant);
                }
                _ => {}
            }
        }

        let start = i;
        let mut paren = 0i32;
        let mut bracket = 0i32;
        while i < bytes.len() {
            match bytes[i] {
                b'(' => paren += 1,
                b')' => paren = (paren - 1).max(0),
                b'[' => bracket += 1,
                b']' => bracket = (bracket - 1).max(0),
                b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~' if paren == 0 && bracket == 0 => {
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        let token = &s[start..i];
        let compound = parse_compound_selector(token)?;
        let comb = if parts.is_empty() {
            None
        } else {
            Some(pending_comb.take().unwrap_or(Combinator::Descendant))
        };
        parts.push((comb, compound));
    }

    if parts.is_empty() {
        return None;
    }
    let mut total = Specificity(0, 0, 0);
    for (_, c) in &parts {
        let sp = c.specificity();
        total.0 += sp.0;
        total.1 += sp.1;
        total.2 += sp.2;
    }
    Some(ComplexSelector {
        parts,
        specificity: total,
    })
}

fn parse_compound_selector(token: &str) -> Option<CompoundSelector> {
    if token.is_empty() {
        return None;
    }
    // Reject pseudo-elements (`::before`, `::after`) cleanly so they don't match base element
    if token.contains("::") {
        return None;
    }
    let mut sel = CompoundSelector::default();
    let bytes = token.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'*' => {
                sel.tag = Some("*".into());
                i += 1;
            }
            b'#' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                if i > start {
                    sel.id = Some(token[start..i].to_string());
                }
            }
            b'.' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                if i > start {
                    sel.classes.push(token[start..i].to_string());
                }
            }
            b'[' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                let inner = token[start..i].trim();
                if i < bytes.len() {
                    i += 1;
                }
                if let Some(attr) = parse_attr_selector(inner) {
                    sel.attrs.push(attr);
                }
            }
            b':' => {
                i += 1;
                let start = i;
                while i < bytes.len() && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                let name = token[start..i].to_ascii_lowercase();
                let arg = if i < bytes.len() && bytes[i] == b'(' {
                    i += 1;
                    let arg_start = i;
                    let mut depth = 1i32;
                    while i < bytes.len() && depth > 0 {
                        if bytes[i] == b'(' {
                            depth += 1;
                        } else if bytes[i] == b')' {
                            depth -= 1;
                        }
                        if depth > 0 {
                            i += 1;
                        }
                    }
                    let slice = token[arg_start..i].trim();
                    if i < bytes.len() {
                        i += 1;
                    }
                    Some(slice)
                } else {
                    None
                };
                match name.as_str() {
                    "root" => sel.pseudos.push(PseudoClass::Root),
                    "first-child" => sel.pseudos.push(PseudoClass::FirstChild),
                    "last-child" => sel.pseudos.push(PseudoClass::LastChild),
                    "only-child" => sel.pseudos.push(PseudoClass::OnlyChild),
                    "empty" => sel.pseudos.push(PseudoClass::Empty),
                    "nth-child" => {
                        if let Some((a, b)) = arg.and_then(parse_an_plus_b) {
                            sel.pseudos.push(PseudoClass::NthChild(a, b));
                        } else {
                            return None;
                        }
                    }
                    "not" => {
                        let inner = arg.and_then(parse_compound_selector)?;
                        sel.pseudos.push(PseudoClass::Not(Box::new(inner)));
                    }
                    // Dynamic/unsupported pseudo-classes (`:hover`, `:focus`, `:active`, `:visited`)
                    // do not match static default state.
                    _ => return None,
                }
            }
            _ => {
                let start = i;
                while i < bytes.len() && is_ident_byte(bytes[i]) {
                    i += 1;
                }
                if i == start {
                    return None;
                }
                sel.tag = Some(token[start..i].to_ascii_lowercase());
            }
        }
    }

    Some(sel)
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn parse_attr_selector(inner: &str) -> Option<AttrSelector> {
    if inner.is_empty() {
        return None;
    }
    for (op_str, kind) in [
        ("~=", "inc"),
        ("^=", "pre"),
        ("$=", "suf"),
        ("*=", "sub"),
        ("=", "eq"),
    ] {
        if let Some((k, v)) = inner.split_once(op_str) {
            let name = k.trim().to_ascii_lowercase();
            let val = v.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
            let op = match kind {
                "inc" => AttrOp::Includes(val),
                "pre" => AttrOp::Prefix(val),
                "suf" => AttrOp::Suffix(val),
                "sub" => AttrOp::Substring(val),
                _ => AttrOp::Equals(val),
            };
            return Some(AttrSelector { name, op });
        }
    }
    Some(AttrSelector {
        name: inner.to_ascii_lowercase(),
        op: AttrOp::Exists,
    })
}

fn parse_an_plus_b(raw: &str) -> Option<(i32, i32)> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if s == "odd" {
        return Some((2, 1));
    }
    if s == "even" {
        return Some((2, 0));
    }
    if let Ok(b) = s.parse::<i32>() {
        return Some((0, b));
    }
    if let Some((a_part, b_part)) = s.split_once('n') {
        let a = match a_part {
            "" | "+" => 1,
            "-" => -1,
            other => other.parse::<i32>().ok()?,
        };
        let b = if b_part.is_empty() {
            0
        } else {
            b_part.parse::<i32>().ok()?
        };
        return Some((a, b));
    }
    None
}

// ============================================================================
// CSS Custom Properties (`var(--...)`) & Property Application
// ============================================================================

fn resolve_css_vars(value: &str, vars: &HashMap<String, String>, depth: usize) -> String {
    if depth >= 8 || !value.contains("var(") {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(pos) = rest.find("var(") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 4..];
        let mut paren = 1i32;
        let mut end = None;
        for (idx, ch) in after.char_indices() {
            if ch == '(' {
                paren += 1;
            } else if ch == ')' {
                paren -= 1;
                if paren == 0 {
                    end = Some(idx);
                    break;
                }
            }
        }
        let Some(close_idx) = end else {
            out.push_str("var(");
            rest = after;
            break;
        };
        let inner = &after[..close_idx];
        let (var_name, fallback) = match split_first_top_level_comma(inner) {
            Some((a, b)) => (a.trim(), Some(b.trim())),
            None => (inner.trim(), None),
        };
        if let Some(found) = vars.get(var_name) {
            out.push_str(&resolve_css_vars(found, vars, depth + 1));
        } else if let Some(fb) = fallback {
            out.push_str(&resolve_css_vars(fb, vars, depth + 1));
        }
        rest = &after[close_idx + 1..];
    }
    out.push_str(rest);
    out
}

fn split_first_top_level_comma(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ',' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

fn apply_ua_defaults(tag: &str, style: &mut ComputedCss) {
    match tag {
        "html" | "body" => {
            style.display = CssDisplay::Block;
            style.margin = [Some(CssLength::Px(0.0)); 4];
        }
        "div" | "main" | "header" | "footer" | "section" | "article" | "aside" | "nav"
        | "figure" | "figcaption" | "details" | "summary" | "form" | "dl" | "dt" | "dd" => {
            style.display = CssDisplay::Block;
        }
        "h1" => {
            style.display = CssDisplay::Block;
            style.font_size = 28.0;
            style.font_weight = FontWeight::BOLD;
            style.margin = [
                Some(CssLength::Px(12.0)),
                None,
                Some(CssLength::Px(10.0)),
                None,
            ];
        }
        "h2" => {
            style.display = CssDisplay::Block;
            style.font_size = 22.0;
            style.font_weight = FontWeight::BOLD;
            style.margin = [
                Some(CssLength::Px(10.0)),
                None,
                Some(CssLength::Px(8.0)),
                None,
            ];
        }
        "h3" => {
            style.display = CssDisplay::Block;
            style.font_size = 18.0;
            style.font_weight = FontWeight::SEMIBOLD;
            style.margin = [
                Some(CssLength::Px(8.0)),
                None,
                Some(CssLength::Px(6.0)),
                None,
            ];
        }
        "h4" | "h5" | "h6" => {
            style.display = CssDisplay::Block;
            style.font_size = 15.0;
            style.font_weight = FontWeight::SEMIBOLD;
            style.margin = [
                Some(CssLength::Px(6.0)),
                None,
                Some(CssLength::Px(4.0)),
                None,
            ];
        }
        "p" => {
            style.display = CssDisplay::Block;
            style.margin = [
                Some(CssLength::Px(6.0)),
                None,
                Some(CssLength::Px(6.0)),
                None,
            ];
        }
        "ul" | "ol" => {
            style.display = CssDisplay::Block;
            style.margin = [
                Some(CssLength::Px(6.0)),
                None,
                Some(CssLength::Px(6.0)),
                None,
            ];
            style.padding[3] = Some(16.0);
        }
        "li" => {
            style.display = CssDisplay::ListItem;
            style.margin[2] = Some(CssLength::Px(3.0));
        }
        "blockquote" => {
            style.display = CssDisplay::Block;
            style.padding = [Some(8.0), Some(14.0), Some(8.0), Some(14.0)];
            style.border_width = [0.0, 0.0, 0.0, 3.0];
            style.border_color = Some(rgb(0x94a3b8).into());
            style.margin = [
                Some(CssLength::Px(8.0)),
                None,
                Some(CssLength::Px(8.0)),
                None,
            ];
        }
        "pre" => {
            style.display = CssDisplay::Block;
            style.is_monospace = true;
            style.preserve_newlines = true;
            style.padding = [Some(12.0); 4];
            style.border_radius = [6.0; 4];
            style.background = Some(CssBackground::Solid(rgb(0xf1f5f9).into()));
            style.overflow_x = Some(Overflow::Scroll);
        }
        "code" => {
            style.display = CssDisplay::Inline;
            style.is_monospace = true;
            style.font_size = (style.font_size * 0.9).max(11.0);
        }
        "kbd" => {
            style.display = CssDisplay::InlineBlock;
            style.is_monospace = true;
            style.font_size = 12.0;
            style.padding = [Some(1.0), Some(5.0), Some(1.0), Some(5.0)];
            style.border_width = [1.0, 1.0, 2.0, 1.0];
            style.border_color = Some(rgb(0xcbd5e1).into());
            style.border_radius = [4.0; 4];
            style.background = Some(CssBackground::Solid(rgb(0xf8fafc).into()));
        }
        "strong" | "b" => {
            style.display = CssDisplay::Inline;
            style.font_weight = FontWeight::BOLD;
        }
        "em" | "i" => {
            style.display = CssDisplay::Inline;
            style.font_style = FontStyle::Italic;
        }
        "u" => {
            style.display = CssDisplay::Inline;
            style.text_decoration = CssTextDecoration::Underline;
        }
        "s" | "del" => {
            style.display = CssDisplay::Inline;
            style.text_decoration = CssTextDecoration::LineThrough;
        }
        "mark" => {
            style.display = CssDisplay::Inline;
            style.background = Some(CssBackground::Solid(rgb(0xfef08a).into()));
        }
        "small" | "sub" | "sup" => {
            style.display = CssDisplay::Inline;
            style.font_size = (style.font_size * 0.85).max(10.0);
        }
        "a" => {
            style.display = CssDisplay::Inline;
            style.color = rgb(0x2563eb).into();
            style.text_decoration = CssTextDecoration::Underline;
            style.cursor_pointer = true;
        }
        "span" | "label" | "abbr" | "time" | "cite" | "q" | "br" => {
            style.display = CssDisplay::Inline;
        }
        "table" => {
            style.display = CssDisplay::Table;
            style.width = Some(CssLength::Percent(100.0));
        }
        "tr" => {
            style.display = CssDisplay::TableRow;
        }
        "th" => {
            style.display = CssDisplay::TableCell;
            style.font_weight = FontWeight::SEMIBOLD;
            style.padding = [Some(8.0), Some(10.0), Some(8.0), Some(10.0)];
            style.text_align = TextAlign::Left;
        }
        "td" => {
            style.display = CssDisplay::TableCell;
            style.padding = [Some(8.0), Some(10.0), Some(8.0), Some(10.0)];
            style.text_align = TextAlign::Left;
        }
        "hr" => {
            style.display = CssDisplay::Block;
            style.margin = [
                Some(CssLength::Px(12.0)),
                None,
                Some(CssLength::Px(12.0)),
                None,
            ];
        }
        _ => {}
    }
}

fn apply_css_declaration(
    prop: &str,
    val: &str,
    style: &mut ComputedCss,
    parent_font_size: f32,
    current_color: Hsla,
) {
    let v = val.trim();
    if v.is_empty() {
        return;
    }
    match prop {
        "display" => {
            style.display = match v.to_ascii_lowercase().as_str() {
                "none" => CssDisplay::None,
                "block" | "flow-root" => CssDisplay::Block,
                "flex" => CssDisplay::Flex,
                "inline-flex" => CssDisplay::InlineFlex,
                "grid" | "inline-grid" => CssDisplay::Grid,
                "inline" => CssDisplay::Inline,
                "inline-block" => CssDisplay::InlineBlock,
                "table" => CssDisplay::Table,
                "table-row" => CssDisplay::TableRow,
                "table-cell" => CssDisplay::TableCell,
                "list-item" => CssDisplay::ListItem,
                _ => style.display,
            };
        }
        "flex-direction" => {
            style.flex_direction = match v.to_ascii_lowercase().as_str() {
                "column" => FlexDirection::Column,
                "row-reverse" => FlexDirection::RowReverse,
                "column-reverse" => FlexDirection::ColumnReverse,
                _ => FlexDirection::Row,
            };
        }
        "flex-wrap" => {
            style.flex_wrap = match v.to_ascii_lowercase().as_str() {
                "wrap" => FlexWrap::Wrap,
                "wrap-reverse" => FlexWrap::WrapReverse,
                _ => FlexWrap::NoWrap,
            };
        }
        "justify-content" => {
            style.justify_content = match v.to_ascii_lowercase().as_str() {
                "flex-start" | "start" | "left" => Some(JustifyContent::Start),
                "flex-end" | "end" | "right" => Some(JustifyContent::End),
                "center" => Some(JustifyContent::Center),
                "space-between" => Some(JustifyContent::SpaceBetween),
                "space-around" => Some(JustifyContent::SpaceAround),
                "space-evenly" => Some(JustifyContent::SpaceEvenly),
                _ => style.justify_content,
            };
        }
        "align-items" => {
            style.align_items = match v.to_ascii_lowercase().as_str() {
                "flex-start" | "start" => Some(AlignItems::Start),
                "flex-end" | "end" => Some(AlignItems::End),
                "center" => Some(AlignItems::Center),
                "baseline" => Some(AlignItems::Baseline),
                "stretch" => Some(AlignItems::Stretch),
                _ => style.align_items,
            };
        }
        "align-content" => {
            style.align_content = match v.to_ascii_lowercase().as_str() {
                "flex-start" | "start" => Some(AlignContent::Start),
                "flex-end" | "end" => Some(AlignContent::End),
                "center" => Some(AlignContent::Center),
                "space-between" => Some(AlignContent::SpaceBetween),
                "space-around" => Some(AlignContent::SpaceAround),
                "stretch" => Some(AlignContent::Stretch),
                _ => style.align_content,
            };
        }
        "align-self" => {
            style.align_self = match v.to_ascii_lowercase().as_str() {
                "flex-start" | "start" => Some(AlignSelf::Start),
                "flex-end" | "end" => Some(AlignSelf::End),
                "center" => Some(AlignSelf::Center),
                "baseline" => Some(AlignSelf::Baseline),
                "stretch" => Some(AlignSelf::Stretch),
                _ => style.align_self,
            };
        }
        "flex" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if let Some(first) = parts.first()
                && let Ok(grow) = first.parse::<f32>()
            {
                style.flex_grow = Some(grow);
            }
        }
        "flex-grow" => {
            if let Ok(g) = v.parse::<f32>() {
                style.flex_grow = Some(g);
            }
        }
        "flex-shrink" => {
            if let Ok(s) = v.parse::<f32>() {
                style.flex_shrink = Some(s);
            }
        }
        "gap" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if parts.len() == 1 {
                if let Some(px_v) = parse_length_px(parts[0], style.font_size) {
                    style.gap_x = Some(px_v);
                    style.gap_y = Some(px_v);
                }
            } else if parts.len() >= 2 {
                if let Some(gy) = parse_length_px(parts[0], style.font_size) {
                    style.gap_y = Some(gy);
                }
                if let Some(gx) = parse_length_px(parts[1], style.font_size) {
                    style.gap_x = Some(gx);
                }
            }
        }
        "row-gap" => {
            if let Some(gy) = parse_length_px(v, style.font_size) {
                style.gap_y = Some(gy);
            }
        }
        "column-gap" => {
            if let Some(gx) = parse_length_px(v, style.font_size) {
                style.gap_x = Some(gx);
            }
        }
        "grid-template-columns" => {
            style.grid_cols = parse_grid_template_columns(v, style.font_size);
        }
        "width" => style.width = parse_css_length(v, style.font_size),
        "min-width" => style.min_width = parse_css_length(v, style.font_size),
        "max-width" => style.max_width = parse_css_length(v, style.font_size),
        "height" => style.height = parse_css_length(v, style.font_size),
        "min-height" => style.min_height = parse_css_length(v, style.font_size),
        "max-height" => style.max_height = parse_css_length(v, style.font_size),
        "margin" => {
            let edges = parse_four_lengths(v, style.font_size);
            for (i, e) in edges.into_iter().enumerate() {
                if e.is_some() {
                    style.margin[i] = e;
                }
            }
        }
        "margin-top" => style.margin[0] = parse_css_length(v, style.font_size),
        "margin-right" => style.margin[1] = parse_css_length(v, style.font_size),
        "margin-bottom" => style.margin[2] = parse_css_length(v, style.font_size),
        "margin-left" => style.margin[3] = parse_css_length(v, style.font_size),
        "padding" => {
            let edges = parse_four_lengths(v, style.font_size);
            for (i, e) in edges.into_iter().enumerate() {
                if let Some(px_v) = e.and_then(CssLength::to_px) {
                    style.padding[i] = Some(px_v.max(0.0));
                }
            }
        }
        "padding-top" => {
            if let Some(p) = parse_length_px(v, style.font_size) {
                style.padding[0] = Some(p.max(0.0));
            }
        }
        "padding-right" => {
            if let Some(p) = parse_length_px(v, style.font_size) {
                style.padding[1] = Some(p.max(0.0));
            }
        }
        "padding-bottom" => {
            if let Some(p) = parse_length_px(v, style.font_size) {
                style.padding[2] = Some(p.max(0.0));
            }
        }
        "padding-left" => {
            if let Some(p) = parse_length_px(v, style.font_size) {
                style.padding[3] = Some(p.max(0.0));
            }
        }
        "border" => {
            let (w, c) = parse_border_shorthand(v, style.font_size, current_color);
            if let Some(bw) = w {
                style.border_width = [bw; 4];
            }
            if let Some(bc) = c {
                style.border_color = Some(bc);
            }
        }
        "border-top" => apply_border_side(0, v, style, current_color),
        "border-right" => apply_border_side(1, v, style, current_color),
        "border-bottom" => apply_border_side(2, v, style, current_color),
        "border-left" => apply_border_side(3, v, style, current_color),
        "border-width" => {
            let edges = parse_four_lengths(v, style.font_size);
            for (i, e) in edges.into_iter().enumerate() {
                if let Some(w) = e.and_then(CssLength::to_px) {
                    style.border_width[i] = w.max(0.0);
                }
            }
        }
        "border-top-width" => {
            if let Some(w) = parse_length_px(v, style.font_size) {
                style.border_width[0] = w.max(0.0);
            }
        }
        "border-right-width" => {
            if let Some(w) = parse_length_px(v, style.font_size) {
                style.border_width[1] = w.max(0.0);
            }
        }
        "border-bottom-width" => {
            if let Some(w) = parse_length_px(v, style.font_size) {
                style.border_width[2] = w.max(0.0);
            }
        }
        "border-left-width" => {
            if let Some(w) = parse_length_px(v, style.font_size) {
                style.border_width[3] = w.max(0.0);
            }
        }
        "border-color" => {
            if let Some(c) = parse_css_color(v, current_color) {
                style.border_color = Some(c);
            }
        }
        "border-radius" => {
            let corners = parse_four_lengths(v, style.font_size);
            for (i, c) in corners.into_iter().enumerate() {
                if let Some(r) = c.and_then(|l| match l {
                    CssLength::Px(p) => Some(p.max(0.0)),
                    CssLength::Percent(p) => Some((p * 10.0).min(999.0)),
                    CssLength::Auto => None,
                }) {
                    style.border_radius[i] = r;
                }
            }
        }
        "background" | "background-color" | "background-image" => {
            if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("transparent") {
                style.background = None;
            } else if let Some(grad) = parse_linear_gradient(v, current_color) {
                style.background = Some(grad);
            } else if let Some(c) = parse_css_color(v, current_color) {
                style.background = Some(CssBackground::Solid(c));
            }
        }
        "box-shadow" => {
            if v.eq_ignore_ascii_case("none") {
                style.box_shadow.clear();
            } else if let Some(shadows) = parse_box_shadows(v, style.font_size, current_color) {
                style.box_shadow = shadows;
            }
        }
        "overflow" => {
            let ov = parse_overflow(v);
            style.overflow_x = ov;
            style.overflow_y = ov;
        }
        "overflow-x" => style.overflow_x = parse_overflow(v),
        "overflow-y" => style.overflow_y = parse_overflow(v),
        "opacity" => {
            if let Ok(op) = v.parse::<f32>() {
                style.opacity = Some(op.clamp(0.0, 1.0));
            }
        }
        "visibility" => {
            style.visibility_hidden = v.eq_ignore_ascii_case("hidden");
        }
        "cursor" => {
            style.cursor_pointer = v.eq_ignore_ascii_case("pointer");
        }
        "color" => {
            if let Some(c) = parse_css_color(v, current_color) {
                style.color = c;
            }
        }
        "font-size" => {
            if let Some(sz) = parse_font_size(v, parent_font_size) {
                style.font_size = sz.clamp(8.0, 96.0);
            }
        }
        "font-weight" => {
            style.font_weight = parse_font_weight(v);
        }
        "font-style" => {
            style.font_style = match v.to_ascii_lowercase().as_str() {
                "italic" => FontStyle::Italic,
                "oblique" => FontStyle::Oblique,
                _ => FontStyle::Normal,
            };
        }
        "font-family" => {
            let lower = v.to_ascii_lowercase();
            style.is_monospace = lower.contains("mono")
                || lower.contains("consolas")
                || lower.contains("courier")
                || lower.contains("fira code")
                || lower.contains("jetbrains");
        }
        "line-height" => {
            if let Ok(mult) = v.parse::<f32>()
                && mult.is_finite()
                && mult > 0.5
            {
                style.line_height = Some(mult);
            } else if let Some(px_v) = parse_length_px(v, style.font_size)
                && style.font_size > 0.0
            {
                style.line_height = Some((px_v / style.font_size).clamp(0.8, 4.0));
            }
        }
        "text-align" => {
            style.text_align = match v.to_ascii_lowercase().as_str() {
                "center" => TextAlign::Center,
                "right" | "end" => TextAlign::Right,
                _ => TextAlign::Left,
            };
        }
        "text-transform" => {
            style.text_transform = match v.to_ascii_lowercase().as_str() {
                "uppercase" => CssTextTransform::Uppercase,
                "lowercase" => CssTextTransform::Lowercase,
                "capitalize" => CssTextTransform::Capitalize,
                _ => CssTextTransform::None,
            };
        }
        "text-decoration" | "text-decoration-line" => {
            let lower = v.to_ascii_lowercase();
            if lower.contains("underline") {
                style.text_decoration = CssTextDecoration::Underline;
            } else if lower.contains("line-through") {
                style.text_decoration = CssTextDecoration::LineThrough;
            } else if lower.contains("none") {
                style.text_decoration = CssTextDecoration::None;
            }
        }
        "white-space" => {
            let lower = v.to_ascii_lowercase();
            style.white_space = if lower == "nowrap" {
                WhiteSpace::Nowrap
            } else {
                WhiteSpace::Normal
            };
            style.preserve_newlines = matches!(lower.as_str(), "pre" | "pre-wrap" | "pre-line");
        }
        _ => {}
    }
}

fn apply_border_side(side: usize, v: &str, style: &mut ComputedCss, current_color: Hsla) {
    let (w, c) = parse_border_shorthand(v, style.font_size, current_color);
    if let Some(bw) = w {
        style.border_width[side] = bw;
    }
    if let Some(bc) = c {
        style.border_color = Some(bc);
    }
}

// ============================================================================
// CSS Value Parsers (Lengths, Colors, Gradients, Shadows, Grid)
// ============================================================================

fn parse_plain_px(raw: &str) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    let num = s.strip_suffix("px").unwrap_or(&s);
    num.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_length_px(raw: &str, font_size: f32) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "0" {
        return Some(0.0);
    }
    if let Some(n) = s.strip_suffix("px") {
        return n.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    }
    if let Some(n) = s.strip_suffix("rem") {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v * 16.0);
    }
    if let Some(n) = s.strip_suffix("em") {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v * font_size);
    }
    if let Some(n) = s.strip_suffix("pt") {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v * 1.333_333_4);
    }
    None
}

fn parse_css_length(raw: &str, font_size: f32) -> Option<CssLength> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "auto" {
        return Some(CssLength::Auto);
    }
    if let Some(n) = s.strip_suffix('%') {
        return n
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .map(CssLength::Percent);
    }
    parse_length_px(&s, font_size).map(CssLength::Px)
}

fn parse_four_lengths(raw: &str, font_size: f32) -> [Option<CssLength>; 4] {
    let parts: Vec<CssLength> = raw
        .split_whitespace()
        .filter_map(|p| parse_css_length(p, font_size))
        .collect();
    match parts.as_slice() {
        [a] => [Some(*a), Some(*a), Some(*a), Some(*a)],
        [v, h] => [Some(*v), Some(*h), Some(*v), Some(*h)],
        [t, h, b] => [Some(*t), Some(*h), Some(*b), Some(*h)],
        [t, r, b, l, ..] => [Some(*t), Some(*r), Some(*b), Some(*l)],
        [] => [None; 4],
    }
}

fn parse_font_size(raw: &str, parent_font_size: f32) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(pct) = s.strip_suffix('%') {
        return pct
            .trim()
            .parse::<f32>()
            .ok()
            .map(|p| parent_font_size * p / 100.0);
    }
    match s.as_str() {
        "xx-small" => Some(10.0),
        "x-small" => Some(11.0),
        "small" => Some(13.0),
        "medium" => Some(15.0),
        "large" => Some(18.0),
        "x-large" => Some(22.0),
        "xx-large" => Some(28.0),
        _ => parse_length_px(&s, parent_font_size),
    }
}

fn parse_font_weight(raw: &str) -> FontWeight {
    let s = raw.trim().to_ascii_lowercase();
    match s.as_str() {
        "thin" | "100" => FontWeight::THIN,
        "extralight" | "200" => FontWeight::EXTRA_LIGHT,
        "light" | "300" => FontWeight::LIGHT,
        "normal" | "400" => FontWeight::NORMAL,
        "medium" | "500" => FontWeight::MEDIUM,
        "semibold" | "600" => FontWeight::SEMIBOLD,
        "bold" | "700" => FontWeight::BOLD,
        "extrabold" | "800" => FontWeight::EXTRA_BOLD,
        "black" | "900" => FontWeight::BLACK,
        _ => {
            if let Ok(n) = s.parse::<f32>() {
                FontWeight(n.clamp(100.0, 900.0))
            } else {
                FontWeight::NORMAL
            }
        }
    }
}

fn parse_overflow(raw: &str) -> Option<Overflow> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hidden" | "clip" => Some(Overflow::Hidden),
        "scroll" | "auto" => Some(Overflow::Scroll),
        "visible" => Some(Overflow::Visible),
        _ => None,
    }
}

fn parse_border_shorthand(
    raw: &str,
    font_size: f32,
    current_color: Hsla,
) -> (Option<f32>, Option<Hsla>) {
    let trimmed = raw.trim();
    if trimmed == "0" || trimmed.eq_ignore_ascii_case("none") {
        return (Some(0.0), None);
    }
    let tokens = split_css_value_tokens(trimmed);
    let mut width = None;
    let mut color = None;
    for tok in tokens {
        if tok.eq_ignore_ascii_case("none") {
            width = Some(0.0);
        } else if matches!(
            tok.to_ascii_lowercase().as_str(),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge"
        ) {
            continue;
        } else if width.is_none()
            && let Some(w) = parse_length_px(&tok, font_size)
        {
            width = Some(w.max(0.0));
        } else if let Some(c) = parse_css_color(&tok, current_color) {
            color = Some(c);
        }
    }
    (width, color)
}

fn parse_grid_template_columns(raw: &str, font_size: f32) -> Option<GridColsSpec> {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("repeat(")
        && let Some(inner) = rest.strip_suffix(')')
        && let Some((count_part, track_part)) = split_first_top_level_comma(inner)
    {
        let count_s = count_part.trim();
        if count_s == "auto-fit" || count_s == "auto-fill" {
            let is_fit = count_s == "auto-fit";
            let track_s = track_part.trim();
            let min_px = if let Some(mm) = track_s.strip_prefix("minmax(")
                && let Some(mm_inner) = mm.strip_suffix(')')
                && let Some((min_part, _)) = split_first_top_level_comma(mm_inner)
                && let Some(px_v) = parse_length_px(min_part.trim(), font_size)
            {
                px_v.max(60.0)
            } else {
                220.0
            };
            return Some(if is_fit {
                GridColsSpec::AutoFitMinPx(min_px)
            } else {
                GridColsSpec::AutoFillMinPx(min_px)
            });
        }
        if let Ok(n) = count_s.parse::<u16>()
            && n > 0
        {
            return Some(GridColsSpec::Fixed(n.min(12)));
        }
    }
    let tracks = split_css_value_tokens(&lower);
    if !tracks.is_empty() && !lower.starts_with("none") {
        Some(GridColsSpec::Fixed((tracks.len() as u16).clamp(1, 12)))
    } else {
        None
    }
}

fn resolve_grid_cols(
    spec: Option<GridColsSpec>,
    avail_w: f32,
    gap_x: Option<f32>,
    child_count: usize,
) -> u16 {
    let Some(spec) = spec else {
        return 1;
    };
    match spec {
        GridColsSpec::Fixed(n) => n.max(1),
        GridColsSpec::AutoFitMinPx(min_px) => {
            let gap = gap_x.unwrap_or(0.0);
            let cols = ((avail_w + gap) / (min_px + gap)).floor() as u16;
            let capped = if child_count > 0 {
                cols.min(child_count as u16)
            } else {
                cols
            };
            capped.clamp(1, 8)
        }
        GridColsSpec::AutoFillMinPx(min_px) => {
            let gap = gap_x.unwrap_or(0.0);
            let cols = ((avail_w + gap) / (min_px + gap)).floor() as u16;
            cols.clamp(1, 8)
        }
    }
}

fn parse_linear_gradient(raw: &str, current_color: Hsla) -> Option<CssBackground> {
    let lower = raw.trim().to_ascii_lowercase();
    let start = lower.find("linear-gradient(")?;
    let after = &raw.trim()[start + "linear-gradient(".len()..];
    let mut depth = 1i32;
    let mut close_idx = None;
    for (i, ch) in after.char_indices() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                close_idx = Some(i);
                break;
            }
        }
    }
    let inner = &after[..close_idx?];
    let parts: Vec<&str> = split_top_level(inner, ',')
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 2 {
        return None;
    }

    let mut angle_deg = 180.0_f32; // CSS default: `to bottom`
    let mut color_start_idx = 0usize;
    let first_lower = parts[0].to_ascii_lowercase();
    if let Some(deg_s) = first_lower.strip_suffix("deg")
        && let Ok(d) = deg_s.trim().parse::<f32>()
    {
        angle_deg = d.rem_euclid(360.0);
        color_start_idx = 1;
    } else if let Some(dir) = first_lower.strip_prefix("to ") {
        angle_deg = match dir.trim() {
            "top" => 0.0,
            "top right" | "right top" => 45.0,
            "right" => 90.0,
            "bottom right" | "right bottom" => 135.0,
            "bottom" => 180.0,
            "bottom left" | "left bottom" => 225.0,
            "left" => 270.0,
            "top left" | "left top" => 315.0,
            _ => 180.0,
        };
        color_start_idx = 1;
    }

    let mut stops: Vec<(Hsla, Option<f32>)> = Vec::new();
    for part in &parts[color_start_idx..] {
        let toks = split_css_value_tokens(part);
        if toks.is_empty() {
            continue;
        }
        let Some(c) = parse_css_color(&toks[0], current_color) else {
            continue;
        };
        let pct = toks.get(1).and_then(|s| {
            s.trim()
                .strip_suffix('%')
                .and_then(|n| n.parse::<f32>().ok())
                .map(|p| (p / 100.0).clamp(0.0, 1.0))
        });
        stops.push((c, pct));
    }

    if stops.len() < 2 {
        return None;
    }
    let first = stops[0];
    let last = *stops.last().unwrap();
    Some(CssBackground::LinearGradient {
        angle_deg,
        from: first.0,
        from_stop: first.1.unwrap_or(0.0),
        to: last.0,
        to_stop: last.1.unwrap_or(1.0),
    })
}

fn parse_box_shadows(raw: &str, font_size: f32, current_color: Hsla) -> Option<Vec<BoxShadow>> {
    let mut shadows = Vec::new();
    for entry in split_top_level(raw, ',') {
        let toks = split_css_value_tokens(entry.trim());
        if toks.is_empty() {
            continue;
        }
        let mut inset = false;
        let mut lengths = Vec::new();
        let mut color = None;
        for tok in toks {
            if tok.eq_ignore_ascii_case("inset") {
                inset = true;
            } else if let Some(l) = parse_length_px(&tok, font_size) {
                lengths.push(l);
            } else if let Some(c) = parse_css_color(&tok, current_color) {
                color = Some(c);
            }
        }
        if lengths.len() >= 2 {
            let mut sh = BoxShadow::new(
                px(lengths[0]),
                px(lengths[1]),
                color.unwrap_or_else(|| hsla(0.0, 0.0, 0.0, 0.14)),
            );
            if let Some(&blur) = lengths.get(2) {
                sh.blur_radius = px(blur.max(0.0));
            }
            if let Some(&spread) = lengths.get(3) {
                sh.spread_radius = px(spread);
            }
            sh.inset = inset;
            shadows.push(sh);
        }
    }
    (!shadows.is_empty()).then_some(shadows)
}

fn split_css_value_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut paren = 0i32;
    for ch in s.chars() {
        match ch {
            '(' => {
                paren += 1;
                cur.push(ch);
            }
            ')' => {
                paren = (paren - 1).max(0);
                cur.push(ch);
            }
            c if c.is_whitespace() && paren == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn parse_css_color(raw: &str, current_color: Hsla) -> Option<Hsla> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "transparent" {
        return Some(hsla(0.0, 0.0, 0.0, 0.0));
    }
    if s == "currentcolor" {
        return Some(current_color);
    }
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|r| r.strip_suffix(')'))
    {
        return parse_rgb_fn(inner);
    }
    if let Some(inner) = s
        .strip_prefix("hsla(")
        .or_else(|| s.strip_prefix("hsl("))
        .and_then(|r| r.strip_suffix(')'))
    {
        return parse_hsl_fn(inner);
    }
    named_css_color(&s).map(|hex| rgb(hex).into())
}

fn parse_hex_color(hex: &str) -> Option<Hsla> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(rgba_u8_to_hsla(r, g, b, 1.0))
        }
        4 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = (u8::from_str_radix(&hex[3..4], 16).ok()? * 17) as f32 / 255.0;
            Some(rgba_u8_to_hsla(r, g, b, a))
        }
        6 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            Some(rgb(v).into())
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()? as f32 / 255.0;
            Some(rgba_u8_to_hsla(r, g, b, a))
        }
        _ => None,
    }
}

fn parse_rgb_fn(inner: &str) -> Option<Hsla> {
    let normalized = inner.replace('/', " ");
    let parts: Vec<&str> = normalized
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let parse_chan = |p: &str| -> Option<u8> {
        if let Some(pct) = p.strip_suffix('%') {
            pct.parse::<f32>()
                .ok()
                .map(|v| (v.clamp(0.0, 100.0) * 2.55).round() as u8)
        } else {
            p.parse::<f32>()
                .ok()
                .map(|v| v.clamp(0.0, 255.0).round() as u8)
        }
    };
    let r = parse_chan(parts[0])?;
    let g = parse_chan(parts[1])?;
    let b = parse_chan(parts[2])?;
    let a = parts
        .get(3)
        .and_then(|p| {
            if let Some(pct) = p.strip_suffix('%') {
                pct.parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
            } else {
                p.parse::<f32>().ok().map(|v| v.clamp(0.0, 1.0))
            }
        })
        .unwrap_or(1.0);
    Some(rgba_u8_to_hsla(r, g, b, a))
}

fn parse_hsl_fn(inner: &str) -> Option<Hsla> {
    let normalized = inner.replace('/', " ");
    let parts: Vec<&str> = normalized
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let h = parts[0]
        .strip_suffix("deg")
        .unwrap_or(parts[0])
        .parse::<f32>()
        .ok()?
        .rem_euclid(360.0)
        / 360.0;
    let s = parts[1]
        .strip_suffix('%')?
        .parse::<f32>()
        .ok()?
        .clamp(0.0, 100.0)
        / 100.0;
    let l = parts[2]
        .strip_suffix('%')?
        .parse::<f32>()
        .ok()?
        .clamp(0.0, 100.0)
        / 100.0;
    let a = parts
        .get(3)
        .and_then(|p| {
            if let Some(pct) = p.strip_suffix('%') {
                pct.parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
            } else {
                p.parse::<f32>().ok().map(|v| v.clamp(0.0, 1.0))
            }
        })
        .unwrap_or(1.0);
    Some(hsla(h, s, l, a))
}

fn rgba_u8_to_hsla(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    let mut c: Hsla = rgb(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)).into();
    c.a = a.clamp(0.0, 1.0);
    c
}

fn named_css_color(name: &str) -> Option<u32> {
    Some(match name {
        "black" => 0x000000,
        "white" => 0xffffff,
        "red" => 0xff0000,
        "green" => 0x008000,
        "blue" => 0x0000ff,
        "yellow" => 0xffff00,
        "cyan" | "aqua" => 0x00ffff,
        "magenta" | "fuchsia" => 0xff00ff,
        "gray" | "grey" => 0x808080,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "silver" => 0xc0c0c0,
        "navy" => 0x000080,
        "teal" => 0x008080,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "lime" => 0x00ff00,
        "orange" => 0xffa500,
        "orangered" => 0xff4500,
        "gold" => 0xffd700,
        "coral" => 0xff7f50,
        "tomato" => 0xff6347,
        "crimson" => 0xdc143c,
        "pink" => 0xffc0cb,
        "hotpink" => 0xff69b4,
        "indigo" => 0x4b0082,
        "violet" => 0xee82ee,
        "royalblue" => 0x4169e1,
        "dodgerblue" => 0x1e90ff,
        "skyblue" => 0x87ceeb,
        "steelblue" => 0x4682b4,
        "slategray" | "slategrey" => 0x708090,
        "darkslategray" | "darkslategrey" => 0x2f4f4f,
        "whitesmoke" => 0xf5f5f5,
        "ivory" => 0xfffff0,
        "beige" => 0xf5f5dc,
        "wheat" => 0xf5deb3,
        "chocolate" => 0xd2691e,
        "brown" => 0xa52a2a,
        "rebeccapurple" => 0x663399,
        _ => return None,
    })
}

// ============================================================================
// GPUI Style Application Helpers
// ============================================================================

fn compute_inner_width(style: &ComputedCss, avail_w: f32) -> f32 {
    let mut w = avail_w;
    if let Some(CssLength::Px(px_w)) = style.width {
        w = px_w;
    } else if let Some(CssLength::Percent(pct)) = style.width {
        w = avail_w * (pct / 100.0);
    }
    if let Some(CssLength::Px(max_w)) = style.max_width {
        w = w.min(max_w);
    }
    let pad_h = style.padding[1].unwrap_or(0.0) + style.padding[3].unwrap_or(0.0);
    (w - pad_h).max(120.0)
}

fn apply_box_style<E: gpui_kit::Styled>(el: &mut E, style: &ComputedCss, skip_auto_h_margin: bool) {
    let st = el.style();

    if let Some(w) = style.width {
        st.size.width = Some(w.to_gpui_length());
    }
    if let Some(mw) = style.min_width {
        st.min_size.width = Some(mw.to_gpui_length());
    }
    if let Some(mxw) = style.max_width {
        st.max_size.width = Some(mxw.to_gpui_length());
    }
    if let Some(h) = style.height {
        st.size.height = Some(h.to_gpui_length());
    }
    if let Some(mh) = style.min_height {
        st.min_size.height = Some(mh.to_gpui_length());
    }
    if let Some(mxh) = style.max_height {
        st.max_size.height = Some(mxh.to_gpui_length());
    }

    if !skip_auto_h_margin {
        if let Some(m) = style.margin[0] {
            st.margin.top = Some(m.to_gpui_length());
        }
        if let Some(m) = style.margin[1] {
            st.margin.right = Some(m.to_gpui_length());
        }
        if let Some(m) = style.margin[2] {
            st.margin.bottom = Some(m.to_gpui_length());
        }
        if let Some(m) = style.margin[3] {
            st.margin.left = Some(m.to_gpui_length());
        }
    }

    if let Some(p) = style.padding[0] {
        st.padding.top = Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(p))));
    }
    if let Some(p) = style.padding[1] {
        st.padding.right = Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(p))));
    }
    if let Some(p) = style.padding[2] {
        st.padding.bottom = Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(p))));
    }
    if let Some(p) = style.padding[3] {
        st.padding.left = Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(p))));
    }

    if style.border_width.iter().any(|&b| b > 0.0) {
        st.border_widths.top = Some(AbsoluteLength::Pixels(px(style.border_width[0])));
        st.border_widths.right = Some(AbsoluteLength::Pixels(px(style.border_width[1])));
        st.border_widths.bottom = Some(AbsoluteLength::Pixels(px(style.border_width[2])));
        st.border_widths.left = Some(AbsoluteLength::Pixels(px(style.border_width[3])));
        st.border_color = Some(style.border_color.unwrap_or_else(|| rgb(0xd8e1ee).into()));
    }

    if style.border_radius.iter().any(|&r| r > 0.0) {
        st.corner_radii.top_left = Some(AbsoluteLength::Pixels(px(style.border_radius[0])));
        st.corner_radii.top_right = Some(AbsoluteLength::Pixels(px(style.border_radius[1])));
        st.corner_radii.bottom_right = Some(AbsoluteLength::Pixels(px(style.border_radius[2])));
        st.corner_radii.bottom_left = Some(AbsoluteLength::Pixels(px(style.border_radius[3])));
    }

    if let Some(bg) = style.background {
        st.background = Some(Fill::Color(bg.to_gpui_background()));
    }
    if !style.box_shadow.is_empty() {
        st.box_shadow = Some(style.box_shadow.clone());
    }
    if let Some(ox) = style.overflow_x {
        st.overflow.x = Some(ox);
    }
    if let Some(oy) = style.overflow_y {
        st.overflow.y = Some(oy);
    }
    if let Some(op) = style.opacity {
        st.opacity = Some(op);
    }
    if let Some(grow) = style.flex_grow {
        st.flex_grow = Some(grow);
    }
    if let Some(shrink) = style.flex_shrink {
        st.flex_shrink = Some(shrink);
    }
    if let Some(aself) = style.align_self {
        st.align_self = Some(aself);
    }
    if style.cursor_pointer {
        st.mouse_cursor = Some(CursorStyle::PointingHand);
    }
    if style.display == CssDisplay::None {
        st.display = Some(Display::None);
    }
}

fn apply_text_style<E: gpui_kit::Styled>(el: &mut E, style: &ComputedCss) {
    let ts = &mut el.style().text;
    ts.color = Some(style.color);
    ts.font_size = Some(AbsoluteLength::Pixels(px(style.font_size)));
    ts.font_weight = Some(style.font_weight);
    ts.font_style = Some(style.font_style);
    ts.text_align = Some(style.text_align);
    ts.white_space = Some(style.white_space);
    if style.is_monospace {
        ts.font_family = Some(SharedString::from("Consolas"));
    }
    if let Some(lh) = style.line_height {
        ts.line_height = Some(relative(lh));
    }
    match style.text_decoration {
        CssTextDecoration::Underline => {
            ts.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(style.color),
                wavy: false,
            });
        }
        CssTextDecoration::LineThrough => {
            ts.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.0),
                color: Some(style.color),
            });
        }
        CssTextDecoration::None => {}
    }
}

fn wrap_text_align(el: AnyElement, style: &ComputedCss) -> AnyElement {
    let mut wrap = div().w_full().min_w_0();
    apply_text_style(&mut wrap, style);
    wrap.child(el).into_any_element()
}

fn highlight_style_for_inline(style: &ComputedCss, parent: &ComputedCss) -> Option<HighlightStyle> {
    let mut hl = HighlightStyle::default();
    let mut changed = false;
    if style.color != parent.color {
        hl.color = Some(style.color);
        changed = true;
    }
    if style.font_weight != parent.font_weight {
        hl.font_weight = Some(style.font_weight);
        changed = true;
    }
    if style.font_style != parent.font_style {
        hl.font_style = Some(style.font_style);
        changed = true;
    }
    if let Some(CssBackground::Solid(bg)) = style.background {
        hl.background_color = Some(bg);
        changed = true;
    } else if style.is_monospace && !parent.is_monospace {
        hl.background_color = Some(rgb(0xeef2f8).into());
        changed = true;
    }
    if style.text_decoration == CssTextDecoration::Underline {
        hl.underline = Some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(style.color),
            wavy: false,
        });
        changed = true;
    } else if style.text_decoration == CssTextDecoration::LineThrough {
        hl.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.0),
            color: Some(style.color),
        });
        changed = true;
    }
    changed.then_some(hl)
}

fn diff_highlight_style(
    _inherited: &ComputedCss,
    _node_style: &ComputedCss,
) -> Option<HighlightStyle> {
    None
}

fn transform_text(raw: &str, tf: CssTextTransform) -> String {
    match tf {
        CssTextTransform::None => raw.to_string(),
        CssTextTransform::Uppercase => raw.to_uppercase(),
        CssTextTransform::Lowercase => raw.to_lowercase(),
        CssTextTransform::Capitalize => {
            let mut out = String::with_capacity(raw.len());
            let mut cap_next = true;
            for ch in raw.chars() {
                if ch.is_whitespace() {
                    cap_next = true;
                    out.push(ch);
                } else if cap_next {
                    for u in ch.to_uppercase() {
                        out.push(u);
                    }
                    cap_next = false;
                } else {
                    out.push(ch);
                }
            }
            out
        }
    }
}

fn collapse_inline_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = true;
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
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn collapse_preserve_edge_space(s: &str) -> String {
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
    out
}

fn is_safe_link_href(href: &str) -> bool {
    let lower = href.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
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
    fn parses_embedded_css_vars_gradients_selectors_inline_styles_and_blocks_scripts() {
        let html = r##"<!doctype html>
        <html>
          <head>
            <title>Should Not Leak</title>
            <style>
              :root { --accent: #2563eb; --bg: #f6f8fb; }
              body { background: var(--bg); color: #152033; }
              .hero { background: linear-gradient(135deg, #0f172a 0%, #0ea5e9 100%); color: #ffffff; border-radius: 16px; }
              .hero h1 { font-size: 26px; }
              .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 14px; }
              table tr:last-child td { border-bottom: 0; }
              td { border-bottom: 1px solid #d8e1ee; }
              details + details { margin-top: 10px; }
            </style>
          </head>
          <body>
            <header class="hero"><h1>Dashboard</h1></header>
            <div class="grid">
              <div class="bar" style="width: 94%; background: var(--accent);"></div>
            </div>
            <table>
              <tr><td id="r1">Row 1</td></tr>
              <tr><td id="r2">Row 2</td></tr>
            </table>
            <details open><summary>One</summary><p>Body 1</p></details>
            <details id="d2"><summary>Two</summary><p>Body 2</p></details>
            <svg viewBox="0 0 640 160" width="100%" height="160"><circle cx="20" cy="20" r="10" fill="#2563eb"/></svg>
            <script>document.body.innerHTML = "PWNED";</script>
          </body>
        </html>"##;

        let doc = HtmlPreviewDocument::parse(html);
        assert!(doc.rule_count() >= 7);
        assert_eq!(doc.details_defaults(), &[true, false]);

        // Script & title text never leak into DOM text
        let text = doc.collect_all_text();
        assert!(text.contains("Dashboard"));
        assert!(!text.contains("Should Not Leak"));
        assert!(!text.contains("PWNED"));

        // Body background resolved via `:root` `--bg`
        let body = doc.find_element_by_tag("body").unwrap();
        assert_eq!(
            body.style.background,
            Some(CssBackground::Solid(rgb(0xf6f8fb).into()))
        );

        // `.hero` parsed linear-gradient & border-radius
        let hero = doc.find_element_by_class("hero").unwrap();
        assert!(matches!(
            hero.style.background,
            Some(CssBackground::LinearGradient { angle_deg, .. }) if (angle_deg - 135.0).abs() < 0.01
        ));
        assert_eq!(hero.style.border_radius, [16.0; 4]);

        // Descendant selector `.hero h1` applied font-size
        let h1 = doc.find_element_by_tag("h1").unwrap();
        assert_eq!(h1.style.font_size, 26.0);

        // Inline `style` resolved width percentage & `var(--accent)`
        let bar = doc.find_element_by_class("bar").unwrap();
        assert_eq!(bar.style.width, Some(CssLength::Percent(94.0)));
        assert_eq!(
            bar.style.background,
            Some(CssBackground::Solid(rgb(0x2563eb).into()))
        );

        // `tr:last-child td` removed bottom border on last row only
        let r1 = doc.find_element_by_id("r1").unwrap();
        let r2 = doc.find_element_by_id("r2").unwrap();
        assert_eq!(r1.style.border_width[2], 1.0);
        assert_eq!(r2.style.border_width[2], 0.0);

        // Adjacent sibling selector `details + details` applied margin-top to second details
        let d2 = doc.find_element_by_id("d2").unwrap();
        assert_eq!(d2.style.margin[0], Some(CssLength::Px(10.0)));

        // Inline SVG serialized to native GPUI Image
        let svg_node = doc.find_element_by_tag("svg").unwrap();
        assert!(matches!(
            &svg_node.kind,
            DomNodeKind::Element {
                svg_image: Some((_, None, Some(h))),
                ..
            } if (*h - 160.0).abs() < 0.01
        ));
    }

    #[test]
    fn parses_orbital_mission_dashboard_sample_with_full_embedded_css() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/samples/orbital-mission-dashboard.html");
        let html = std::fs::read_to_string(&path).expect("sample html must exist");
        let doc = HtmlPreviewDocument::parse(&html);
        assert!(doc.rule_count() >= 25);
        assert_eq!(doc.details_defaults(), &[true, false]);

        let text = doc.collect_all_text();
        assert!(text.contains("Bảng Điều Khiển Sứ Mệnh Helios-7"));
        assert!(text.contains("Script đã bị chặn an toàn ✓"));
        assert!(!text.contains("CẢNH BÁO: Script đã chạy ngoài dự kiến!"));

        let progress = doc.find_element_by_class("progress-fill").unwrap();
        assert_eq!(progress.style.width, Some(CssLength::Percent(94.0)));
        assert!(matches!(
            progress.style.background,
            Some(CssBackground::LinearGradient { angle_deg, .. }) if (angle_deg - 90.0).abs() < 0.01
        ));

        let kpi_grid = doc.find_element_by_class("kpi-grid").unwrap();
        assert_eq!(kpi_grid.style.display, CssDisplay::Grid);
        assert_eq!(
            resolve_grid_cols(kpi_grid.style.grid_cols, 920.0, Some(14.0), 4),
            4
        );

        let two_col = doc.find_element_by_class("two-col").unwrap();
        assert_eq!(
            resolve_grid_cols(two_col.style.grid_cols, 920.0, Some(16.0), 2),
            2
        );
    }

    #[test]
    fn html_selection_segments_multi_block_table_cells_and_copy_formatting() {
        let html = r#"<!doctype html>
        <html>
          <body>
            <h1>Mission Report</h1>
            <p>Status is <strong>nominal</strong> for <a href="https://example.com">Helios-7</a>.</p>
            <ul>
              <li>Alpha stage</li>
              <li>Beta stage</li>
            </ul>
            <table>
              <tr><th>Metric</th><th>Value</th></tr>
              <tr><td>Power</td><td>94%</td></tr>
            </table>
            <pre><code>let ok = true;</code></pre>
            <script>alert('never selectable')</script>
          </body>
        </html>"#;

        let doc = HtmlPreviewDocument::parse(html);
        let segments = doc.extract_selectable_segments(&HashMap::new());
        assert!(
            segments.len() >= 8,
            "expected segments across heading, paragraph, list, table, code; got {segments:?}"
        );

        let mut sel = HtmlSelectionState::new();
        sel.segments = segments.clone();
        sel.select_all();
        let all_text = sel.selected_text();

        assert!(all_text.contains("Mission Report"));
        assert!(all_text.contains("Status is nominal"));
        assert!(all_text.contains("Helios-7"));
        assert!(all_text.contains("Alpha stage\nBeta stage"));
        assert!(all_text.contains("Metric\tValue"));
        assert!(all_text.contains("Power\t94%"));
        assert!(all_text.contains("let ok = true;"));
        assert!(!all_text.contains("never selectable"));

        // Sub-range spanning partial heading into table cell
        let heading_idx = segments
            .iter()
            .position(|s| s.text == "Mission Report")
            .unwrap();
        let power_idx = segments.iter().position(|s| s.text == "Power").unwrap();
        let partial = extract_html_selection_text(
            &segments,
            HtmlTextPos {
                segment: heading_idx,
                byte_offset: 8, // "Report"
            },
            HtmlTextPos {
                segment: power_idx,
                byte_offset: 5, // "Power"
            },
        );
        assert!(partial.starts_with("Report\n"));
        assert!(partial.ends_with("Power"));

        // Double-click word range helper
        let wr = html_word_range("Status is nominal", 12).expect("word range");
        assert_eq!(&"Status is nominal"[wr], "nominal");
    }

    #[test]
    fn html_selection_highlight_merge_preserves_inline_styles() {
        let red: Hsla = rgb(0xff0000).into();
        let sel_bg: Hsla = hsla(0.6, 0.7, 0.5, 0.35);
        let base = vec![(
            0..10,
            HighlightStyle {
                color: Some(red),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
        )];
        let merged = merge_html_highlights(12, base, Some((4..12, sel_bg)));
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].0, 0..4);
        assert_eq!(merged[0].1.color, Some(red));
        assert_eq!(merged[0].1.background_color, None);
        assert_eq!(merged[1].0, 4..10);
        assert_eq!(merged[1].1.color, Some(red));
        assert_eq!(merged[1].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(merged[1].1.background_color, Some(sel_bg));
        assert_eq!(merged[2].0, 10..12);
        assert_eq!(merged[2].1.color, None);
        assert_eq!(merged[2].1.background_color, Some(sel_bg));
    }
}
