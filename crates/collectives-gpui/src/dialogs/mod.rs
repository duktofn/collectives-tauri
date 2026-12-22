#![allow(clippy::type_complexity)]

//! Shared ModalLayer, QuickOpen, ContentSearch, Recovery/Conflict, ZipConflict, ChartEditor,
//! and Live Accessibility Announcer / toast banners (Wave 2).

pub mod chart_dialog;
pub mod conflict_dialogs;
pub mod modal_layer;
pub mod search_dialogs;

pub use chart_dialog::{
    CHART_COLORS, CHART_PREVIEW_DEBOUNCE_MS, ChartDraft, ChartEditorDialog, ChartEditorTab,
    ChartKind, ChartSeriesDraft, chart_draft_from_yaml, parse_chart_yaml, pie_shares,
    serialize_chart_draft, validate_chart_draft,
};
pub use conflict_dialogs::{
    MoveEntryDialog, MoveRelinkPromptDialog, MoveTargetOption, NoteLinkCandidateItem,
    NoteLinkCandidatesDialog, RECOVERY_PREVIEW_MAX_CHARS, RecoveryDialog, RecoveryDraftItem,
    ZipConflictDialog, ZipConflictItem, ZipResolution, apply_bulk_zip_resolution,
    merge_bulk_zip_resolution, render_editor_conflict_banner, truncate_recovery_preview,
    validate_zip_resolutions,
};
pub use modal_layer::{
    APP_NOTICE_MAX_WIDTH, APP_NOTICE_TOP_OFFSET, AnnouncementPriority, AnnouncementRecord,
    Announcer, DRAWER_TOP_OFFSET, MODAL_LAYER_DEFERRED_PRIORITY, ModalLayerView, ModalPlacement,
    ModalStack, SimpleDialogMode, SimpleDialogView, announcement_key, render_app_notice,
    render_folder_ref_readiness_notice, render_save_notice_banner,
};
pub use search_dialogs::{
    CONTENT_SEARCH_DEBOUNCE_MS, CONTENT_SEARCH_PAGE_SIZE, ContentSearchDialog, ContentSearchMatch,
    ContentSearchPage, QUICK_OPEN_DEBOUNCE_MS, QUICK_OPEN_LIMIT, QuickOpenCandidate,
    QuickOpenDialog, rank_quick_open_candidates, split_utf16_snippet_highlight,
};
