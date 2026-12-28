//! Custom frameless `WindowFrame`, unified 40px topbar tabs, island `AppShell`, hover-reveal,
//! right `Outline` / `Backlinks` panel, `WorkspaceHome`, Seti file-type icons, and UI icon catalog.

#![allow(clippy::type_complexity)]

pub mod app_shell;
pub mod icons;
pub mod window_frame;
pub mod workspace_home;

pub use app_shell::{
    CollectivesShellView, DocumentSearchMatch, HOVER_EDGE_WIDTH, HOVER_HIDE_DELAY,
    HOVER_REVEAL_DELAY, HoverRevealState, MAX_BACKLINKS, MAX_OUTLINE_HEADINGS,
    REFERENCE_PANEL_WIDTH, ReferencePanelSearchProps, ReferencePanelTab, SEARCH_ATTENTION_DURATION,
    SearchAttentionPulse, ShellCallbacks, attention_pulse_intensity, extract_outline_headings,
    filter_backlinks, heading_slug, island_gap_for_viewport, render_reference_panel,
    replace_all_document_matches, replace_document_match, search_in_document,
};
pub use icons::{
    FILE_TYPE_ICON_SIZE, FileTypePresentation, ShellPalette, UiIcon, brand_logo, file_extension,
    file_type_presentation, mix_rgb, parse_hex_rgb, render_file_type_icon, ui_icon,
};
pub use window_frame::{
    TAB_HEIGHT, TAB_WIDTH_DEFAULT, TAB_WIDTH_MAX, TAB_WIDTH_MIN, TITLEBAR_HEIGHT,
    TOPBAR_ICON_BTN_SIZE, TabStripState, TopbarRenderProps, WINDOW_CONTROL_WIDTH,
    can_format_document_path, clamp_tab_width, is_same_tab_path, normalize_tab_path, render_topbar,
    tab_label_for_path,
};
pub use workspace_home::{
    ActivityStatusState, ActivityTone, FolderRefReadinessBanner, OverviewNoteRow,
    SelectedEntryOverview, render_activity_status_pill, render_empty_workspace,
    render_folder_ref_readiness_notice, render_selected_entry_overview, render_startup_splash,
    render_workspace_home,
};
