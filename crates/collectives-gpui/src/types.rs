use serde::{Deserialize, Serialize};
use tauri_app_lib::settings::{CodeColors, ThemeColors};

/// Active editor surface mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EditorMode {
    View,
    EditSource,
    #[default]
    EditRender,
}

/// High-level document kind aligned with `contracts/file-capabilities.v1.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocumentFileKind {
    Markdown,
    TextSource,
}

impl DocumentFileKind {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "markdown" => Some(Self::Markdown),
            "text-source" => Some(Self::TextSource),
            _ => None,
        }
    }

    pub fn classify_path(path: &str) -> Option<Self> {
        if path.trim().is_empty() {
            return None;
        }
        match tauri_app_lib::file_capabilities_generated::classify_path(std::path::Path::new(path))
        {
            Some(tauri_app_lib::file_capabilities_generated::FileKind::Markdown) => {
                Some(Self::Markdown)
            }
            Some(tauri_app_lib::file_capabilities_generated::FileKind::TextSource) => {
                Some(Self::TextSource)
            }
            None => Some(Self::TextSource),
        }
    }
}

/// Returns true when the path refers to a standalone `.html` or `.htm` document.
pub fn is_html_file_path(path: Option<&str>) -> bool {
    let Some(path) = path else {
        return false;
    };
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

/// Returns true when the active document is in standalone HTML sandboxed Read preview mode.
pub fn is_html_preview_mode(
    file_kind: Option<DocumentFileKind>,
    path: Option<&str>,
    mode: EditorMode,
) -> bool {
    file_kind == Some(DocumentFileKind::TextSource)
        && is_html_file_path(path)
        && mode == EditorMode::View
}

/// An open file tab in the per-collection topbar tab strip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabItem {
    pub entry_id: String,
    pub path: String,
    pub label: String,
}

/// Parsed Markdown heading entry for the right-hand Outline panel (`H1`–`H6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineHeading {
    pub level: u8,
    pub text: String,
    pub line: usize,
    pub slug: String,
}

/// Backlink match referencing the active note from another note in the collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklinkItem {
    pub entry_id: String,
    pub display_name: String,
    pub path: String,
    pub snippet: String,
    pub line: usize,
}

/// Wikilink target fragment (`#Heading` or `#^blockId`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum WikiLinkFragment {
    Heading(String),
    Block(String),
}

/// Active document conflict barrier kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentConflictKind {
    File,
    Metadata,
}

/// High-level save status indicator for the active document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SaveStatusKind {
    #[default]
    Saved,
    Dirty,
    Saving,
    Warning,
    ConflictFile,
    ConflictMetadata,
    Error,
    ReadOnly,
}

/// 7-state Quick Notes session status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuickNoteSaveStatus {
    #[default]
    Saved,
    Journaled,
    Unsafe,
    Saving,
    Error,
    Conflict,
    Missing,
}

/// Active modal dialog kind managed by the shared `ModalLayer`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ModalKind {
    #[default]
    None,
    NewCollection,
    NewNote,
    ImportFolderName,
    ZipConflicts,
    Settings,
    SettingsRecovery,
    QuickOpen,
    ContentSearch,
    RecoveryDrafts,
    NoteLinkCandidates,
    MissingWikiLink,
    MovePrompt,
    ChartEditor,
    SaveSelectionTemplate,
    Confirm,
}

/// Progressive startup stage bounded to `STARTUP_MAX_DELAY_MS = 1000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupStage {
    #[default]
    Booting,
    LoadingWorkspace,
    OpeningNote,
    Hydrating,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupProgress {
    pub stage: StartupStage,
    pub label: String,
    pub progress: u8,
    pub blocking_shell: bool,
}

impl StartupProgress {
    pub fn ready() -> Self {
        Self {
            stage: StartupStage::Ready,
            label: String::new(),
            progress: 100,
            blocking_shell: false,
        }
    }
}

/// Severity for transient workspace banners and toasts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoticeSeverity {
    #[default]
    Info,
    Warning,
    Error,
}

/// Transient notification banner displayed in the shell notice slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeBanner {
    pub title: String,
    pub message: String,
    pub severity: NoticeSeverity,
}

/// Resolved design tokens used across the GPUI shell, editor, and dialogs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub accent: String,
    pub selection: String,
    pub interface: ThemeColors,
    pub code: CodeColors,
    pub font_body: Option<String>,
    pub font_mono: Option<String>,
    pub font_scale: f32,
    pub line_height: f32,
    pub note_width: f32,
    pub tab_width: f32,
    pub note_layout_wide: bool,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self {
            is_dark: true,
            accent: "#d57852".into(),
            selection: "#d5785240".into(),
            interface: ThemeColors {
                background: Some("#18181b".into()),
                surface: Some("#202024".into()),
                border: Some("#313138".into()),
                text: Some("#f4f4f5".into()),
                secondary_text: Some("#a1a1aa".into()),
                hover: Some("#27272c".into()),
                active: Some("#303038".into()),
            },
            code: CodeColors::default(),
            font_body: None,
            font_mono: None,
            font_scale: 1.0,
            line_height: 1.6,
            note_width: 760.0,
            tab_width: 160.0,
            note_layout_wide: false,
        }
    }
}
