//! Standalone `.html` / `.htm` sandboxed Read preview (`TASK-135`, `TASK-139`)
//! rendered via `gpui-component`'s built-in `TextView::html(...)`.
//!
//! Security & mode invariants:
//! - Active ONLY when `is_html_preview_mode(file_kind, path, mode)` is `true`
//!   (standalone `.html`/`.htm` in `EditorMode::View`).
//! - Standalone HTML skips `EditorMode::EditRender` entirely.
//! - HTML inside Markdown documents is NEVER rendered by this module.
//! - Strips `<script>`, `<iframe>`, `<object>`, `<embed>`, and inline `on*=`
//!   handlers to uphold the `sandbox=""` no-script contract.

use crate::types::{DocumentFileKind, EditorMode, is_html_preview_mode};
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::{
    AnyElement, HighlightStyle, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled as _, div, px, rgb,
};
use regex::Regex;
use std::sync::LazyLock;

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

/// Sanitize standalone HTML for safe script-free rendering (`sandbox=""` parity).
/// Also strips `<head>` and `<style>` blocks so `<title>` or CSS rules never leak as body text
/// in `TextView::html`.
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

/// Build a light-surface `TextViewStyle` so standalone HTML on `#ffffff` stays crisp and
/// high-contrast even when Collectives is in Dark theme.
fn standalone_html_light_style() -> TextViewStyle {
    TextViewStyle {
        highlight_theme: HighlightTheme::default_light(),
        is_dark: false,
        table_head: StyleRefinement::default()
            .bg(rgb(0xeef2f8))
            .text_color(rgb(0x152033)),
        inline_code: HighlightStyle {
            background_color: Some(rgb(0xeef2f8).into()),
            color: Some(rgb(0x152033).into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Render a standalone HTML document preview using built-in `TextView::html`
/// on a clean light `#ffffff` surface. Returns `None` if the file/mode is not
/// an eligible standalone HTML preview.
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
    let sanitized = sanitize_html_for_sandbox(content);
    let view = TextView::html(
        ("collectives-html-preview", render_version as usize),
        SharedString::from(sanitized),
    )
    .style(standalone_html_light_style())
    .selectable(true);

    Some(
        div()
            .id(("html-preview-surface", render_version as usize))
            .size_full()
            .min_h_0()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x152033))
            .px(px(32.0))
            .py(px(24.0))
            .pb(px(88.0))
            .overflow_y_scroll()
            .child(view)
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
}
