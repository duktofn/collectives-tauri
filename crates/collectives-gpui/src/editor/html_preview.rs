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
use gpui_kit::component::text::TextView;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use regex::Regex;
use std::sync::LazyLock;

static SCRIPT_BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<(script|iframe|object|embed)\b[^>]*>.*?</(script|iframe|object|embed)>")
        .unwrap()
});
static SELF_CLOSING_UNSAFE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<(script|iframe|object|embed)\b[^>]*/?>").unwrap());
static EVENT_ATTR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#).unwrap());
static JAVASCRIPT_HREF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)(href|src)\s*=\s*["']\s*javascript:[^"']*["']"#).unwrap());

/// Sanitize standalone HTML for safe script-free rendering (`sandbox=""` parity).
pub fn sanitize_html_for_sandbox(raw_html: &str) -> String {
    let step1 = SCRIPT_BLOCK_RE.replace_all(raw_html, "");
    let step2 = SELF_CLOSING_UNSAFE_RE.replace_all(&step1, "");
    let step3 = EVENT_ATTR_RE.replace_all(&step2, "");
    let step4 = JAVASCRIPT_HREF_RE.replace_all(&step3, "");
    step4.into_owned()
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
    .selectable(true)
    .scrollable(true);

    Some(
        div()
            .id(("html-preview-surface", render_version as usize))
            .size_full()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x191919))
            .p(px(24.0))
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
