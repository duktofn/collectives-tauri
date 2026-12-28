//! Slash commands & custom templates autocomplete engine (`DEC-022`).
//!
//! Shares literal slash templates across Markdown and code files:
//! - Exact 10 builtin commands (`/heading`, `/checklist`, `/table`, `/code`,
//!   `/chart`, `/chart-bar`, `/chart-line`, `/chart-area`, `/chart-pie`, `/chart-doughnut`).
//! - Case-insensitive saved custom template discovery via `/name`, `/template`,
//!   `/template:name`, `/template name`, and partial prefixes of `"template"`.
//! - Markdown code-fence/inline-code exclusion vs literal code-file support.
//! - Revision/session/selection revalidation & single-step undo insertion.

use crate::editor::commands::{
    TextEditResult, clamp_char_boundary, is_inside_markdown_code, line_bounds_at,
};
use crate::types::DocumentFileKind;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

static SLASH_TRIGGER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)/(?:([^/\r\n][^\r\n]*)?)$").unwrap());

/// Built-in slash commands matching `slash-template-autocomplete.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinSlashCommand {
    Heading,
    Checklist,
    Table,
    Code,
    Chart,
    ChartBar,
    ChartLine,
    ChartArea,
    ChartPie,
    ChartDoughnut,
}

impl BuiltinSlashCommand {
    pub const ALL: &'static [Self] = &[
        Self::Heading,
        Self::Checklist,
        Self::Table,
        Self::Code,
        Self::Chart,
        Self::ChartBar,
        Self::ChartLine,
        Self::ChartArea,
        Self::ChartPie,
        Self::ChartDoughnut,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Checklist => "checklist",
            Self::Table => "table",
            Self::Code => "code",
            Self::Chart => "chart",
            Self::ChartBar => "chart-bar",
            Self::ChartLine => "chart-line",
            Self::ChartArea => "chart-area",
            Self::ChartPie => "chart-pie",
            Self::ChartDoughnut => "chart-doughnut",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Heading => "Insert a level 2 heading",
            Self::Checklist => "Insert an unchecked task",
            Self::Table => "Insert a two-column table",
            Self::Code => "Insert a fenced code block",
            Self::Chart => "Insert a Markdown chart block",
            Self::ChartBar => "Insert a bar chart",
            Self::ChartLine => "Insert a line chart",
            Self::ChartArea => "Insert a area chart",
            Self::ChartPie => "Insert a pie chart",
            Self::ChartDoughnut => "Insert a doughnut chart",
        }
    }

    fn chart_kind(self) -> Option<&'static str> {
        match self {
            Self::Chart | Self::ChartBar => Some("bar"),
            Self::ChartLine => Some("line"),
            Self::ChartArea => Some("area"),
            Self::ChartPie => Some("pie"),
            Self::ChartDoughnut => Some("doughnut"),
            _ => None,
        }
    }
}

/// Custom template metadata provided by the templates store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTemplateEntry {
    pub id: String,
    pub name: String,
    pub content: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashMenuItemKind {
    Builtin(BuiltinSlashCommand),
    CustomTemplate(CustomTemplateEntry),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashMenuItem {
    pub label: String,
    pub display_label: String,
    pub detail: String,
    pub kind: SlashMenuItemKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashQuery {
    pub range: Range<usize>,
    pub query: String,
}

/// Checks whether a template can be inserted at `range` given `file_kind` and `read_only`.
pub fn can_insert_template_at(
    text: &str,
    range: &Range<usize>,
    file_kind: DocumentFileKind,
    read_only: bool,
) -> bool {
    if read_only || range.start > range.end || range.end > text.len() {
        return false;
    }
    if file_kind == DocumentFileKind::Pdf {
        return false;
    }
    if file_kind == DocumentFileKind::TextSource {
        return true;
    }
    !is_inside_markdown_code(text, range.start)
}

/// Detect a slash autocomplete trigger before `cursor` (rejects `//` comments and URL/path slashes).
pub fn detect_slash_query(
    text: &str,
    cursor: usize,
    file_kind: DocumentFileKind,
    read_only: bool,
) -> Option<SlashQuery> {
    if read_only {
        return None;
    }
    let pos = clamp_char_boundary(text, cursor);
    let (line_start, _) = line_bounds_at(text, pos);
    let before = &text[line_start..pos];
    let m = SLASH_TRIGGER_RE.find(before)?;
    let slash_rel = m.as_str().find('/')?;
    let from = line_start + m.start() + slash_rel;
    if !can_insert_template_at(text, &(from..pos), file_kind, read_only) {
        return None;
    }
    let query = text[from + 1..pos].to_ascii_lowercase();
    Some(SlashQuery {
        range: from..pos,
        query,
    })
}

/// Filter builtin commands + saved custom templates for `query` (`DEC-022`).
/// Builtin commands always sort first; name collisions remain separate visible choices.
pub fn filter_slash_items(
    query: &str,
    custom_templates: &[CustomTemplateEntry],
) -> Vec<SlashMenuItem> {
    let q = query.to_ascii_lowercase();
    let mut items = Vec::new();

    // 1. Builtin commands first
    for &cmd in BuiltinSlashCommand::ALL {
        if cmd.label().starts_with(&q) {
            items.push(SlashMenuItem {
                label: cmd.label().to_string(),
                display_label: format!("/{}", cmd.label()),
                detail: cmd.detail().to_string(),
                kind: SlashMenuItemKind::Builtin(cmd),
            });
        }
    }

    // 2. Custom templates (direct `/name` OR `/template`, `/template:name`, `/template name`,
    //    or partial prefix of `"template"` like `/t`, `/te`, `/tem`)
    let template_filter = if q == "template" {
        ""
    } else if let Some(rest) = q.strip_prefix("template:") {
        rest.trim_start()
    } else if let Some(rest) = q.strip_prefix("template ") {
        rest.trim_start()
    } else if "template".starts_with(&q) {
        ""
    } else {
        &q
    };

    for entry in custom_templates {
        if entry.name.to_ascii_lowercase().starts_with(template_filter) {
            items.push(SlashMenuItem {
                label: format!("template:{}", entry.name),
                display_label: entry.name.clone(),
                detail: "Saved template".to_string(),
                kind: SlashMenuItemKind::CustomTemplate(entry.clone()),
            });
        }
    }

    items
}

/// Exact parity with `buildMarkdownTemplateTransaction` (`editorCommands.ts`).
pub fn apply_builtin_slash_command(
    text: &str,
    replace_range: Range<usize>,
    command: BuiltinSlashCommand,
    file_kind: DocumentFileKind,
    read_only: bool,
) -> Option<TextEditResult> {
    let from = clamp_char_boundary(text, replace_range.start.min(replace_range.end));
    let to = clamp_char_boundary(text, replace_range.start.max(replace_range.end));
    if !can_insert_template_at(text, &(from..to), file_kind, read_only) {
        return None;
    }

    let (insertion, is_block, is_chart) = match command {
        BuiltinSlashCommand::Heading => ("## ".to_string(), false, false),
        BuiltinSlashCommand::Checklist => ("- [ ] ".to_string(), false, false),
        BuiltinSlashCommand::Table => (
            "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |".to_string(),
            true,
            false,
        ),
        BuiltinSlashCommand::Code => ("```text\n\n```".to_string(), true, false),
        cmd => {
            let kind = cmd.chart_kind().unwrap_or("bar");
            (
                format!(
                    "```chart\ntype: {kind}\ndata:\n  labels: [A, B, C]\n  datasets:\n    - label: Series\n      data: [3, 7, 5]\n```"
                ),
                true,
                true,
            )
        }
    };

    let before = if is_block && from > 0 && !text[..from].ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let after = if is_chart {
        let following = &text[to..];
        if following.starts_with("\n\n") {
            ""
        } else if following.starts_with('\n') {
            "\n"
        } else {
            "\n\n"
        }
    } else if is_block && to < text.len() && !text[to..].starts_with('\n') {
        "\n"
    } else {
        ""
    };

    let replacement = format!("{before}{insertion}{after}");
    let cursor_offset = match command {
        BuiltinSlashCommand::Heading | BuiltinSlashCommand::Checklist => {
            before.len() + insertion.len()
        }
        BuiltinSlashCommand::Code => before.len() + insertion.find("\n\n").unwrap_or(0) + 1,
        BuiltinSlashCommand::Table => before.len() + insertion.len().saturating_sub(3),
        _ => before.len() + insertion.len() + 2,
    };

    let mut new_text = String::with_capacity(text.len() - (to - from) + replacement.len());
    new_text.push_str(&text[..from]);
    new_text.push_str(&replacement);
    new_text.push_str(&text[to..]);
    let caret = (from + cursor_offset).min(new_text.len());

    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

/// Validate a custom template against its live store entry before literal insertion (`DEC-022`).
pub fn validate_custom_template_revision<'a>(
    selected: &CustomTemplateEntry,
    live_entries: &'a [CustomTemplateEntry],
) -> Result<&'a CustomTemplateEntry, &'static str> {
    let live = live_entries
        .iter()
        .find(|candidate| candidate.id == selected.id)
        .ok_or("Template changed or was deleted. Open suggestions again.")?;
    if live.revision != selected.revision || live.name != selected.name {
        return Err("Template changed or was deleted. Open suggestions again.");
    }
    Ok(live)
}

/// Exact parity with `insertCustomTemplate` (`editorCommands.ts`): literal insertion, single undo step.
pub fn apply_custom_template_insertion(
    text: &str,
    replace_range: Range<usize>,
    content: &str,
    file_kind: DocumentFileKind,
    read_only: bool,
) -> Option<TextEditResult> {
    let from = clamp_char_boundary(text, replace_range.start.min(replace_range.end));
    let to = clamp_char_boundary(text, replace_range.start.max(replace_range.end));
    if !can_insert_template_at(text, &(from..to), file_kind, read_only) {
        return None;
    }
    let mut new_text = String::with_capacity(text.len() - (to - from) + content.len());
    new_text.push_str(&text[..from]);
    new_text.push_str(content);
    new_text.push_str(&text[to..]);
    let caret = from + content.len();
    Some(TextEditResult {
        new_text,
        new_selection: caret..caret,
        isolate_history: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_slash_trigger_and_rejects_comments_urls_and_md_fences() {
        let q = detect_slash_query("/ch", 3, DocumentFileKind::Markdown, false).unwrap();
        assert_eq!(q.range, 0..3);
        assert_eq!(q.query, "ch");

        assert!(
            detect_slash_query("// comment", 10, DocumentFileKind::TextSource, false).is_none()
        );
        assert!(
            detect_slash_query("https://a.b/c", 13, DocumentFileKind::Markdown, false).is_none()
        );
        assert!(
            detect_slash_query("```rs\n/code\n```", 11, DocumentFileKind::Markdown, false)
                .is_none()
        );

        // Allowed literally in code files!
        let code_q =
            detect_slash_query("let x = /tpl", 12, DocumentFileKind::TextSource, false).unwrap();
        assert_eq!(code_q.query, "tpl");
    }

    #[test]
    fn filters_builtins_first_and_supports_template_namespace_and_collisions() {
        let custom = vec![
            CustomTemplateEntry {
                id: "1".into(),
                name: "Meeting Notes".into(),
                content: "# Meeting\n".into(),
                revision: 1,
            },
            CustomTemplateEntry {
                id: "2".into(),
                name: "table".into(),
                content: "custom table".into(),
                revision: 2,
            },
        ];

        let all = filter_slash_items("", &custom);
        assert_eq!(all.len(), 12);
        assert_eq!(all[0].display_label, "/heading");

        // Collision: builtin `/table` sorts before custom `table`
        let tables = filter_slash_items("table", &custom);
        assert_eq!(tables.len(), 2);
        assert!(matches!(
            tables[0].kind,
            SlashMenuItemKind::Builtin(BuiltinSlashCommand::Table)
        ));
        assert!(matches!(
            tables[1].kind,
            SlashMenuItemKind::CustomTemplate(_)
        ));

        // Namespace disambiguates saved templates only
        let ns = filter_slash_items("template:meet", &custom);
        assert_eq!(ns.len(), 1);
        assert_eq!(ns[0].display_label, "Meeting Notes");
    }

    #[test]
    fn chart_insertion_keeps_caret_outside_fence() {
        let res = apply_builtin_slash_command(
            "Before\n\nAfter",
            6..6,
            BuiltinSlashCommand::ChartPie,
            DocumentFileKind::Markdown,
            false,
        )
        .unwrap();
        assert!(res.new_text.contains("type: pie"));
        assert!(res.new_text[res.new_selection.start..].starts_with("After"));
    }

    #[test]
    fn validates_template_revision_and_inserts_literally() {
        let entry = CustomTemplateEntry {
            id: "1".into(),
            name: "Snippet".into(),
            content: "fn main() {}".into(),
            revision: 3,
        };
        let stale = CustomTemplateEntry {
            revision: 4,
            ..entry.clone()
        };
        assert!(validate_custom_template_revision(&entry, &[stale]).is_err());
        assert!(validate_custom_template_revision(&entry, std::slice::from_ref(&entry)).is_ok());

        let inserted = apply_custom_template_insertion(
            "a /snip b",
            2..7,
            &entry.content,
            DocumentFileKind::TextSource,
            false,
        )
        .unwrap();
        assert_eq!(inserted.new_text, "a fn main() {} b");
    }
}
