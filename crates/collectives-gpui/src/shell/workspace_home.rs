//! Main workspace surface views: `StartupSplash`, `EmptyWorkspace`, `WorkspaceHome`,
//! `SelectedEntryOverview`, `FolderRefReadinessNotice`, and floating `ActivityStatus` pill.

use crate::shell::icons::{
    FILE_TYPE_ICON_SIZE, ShellPalette, UiIcon, brand_logo, render_file_type_icon, ui_icon,
};
use crate::types::StartupProgress;
use gpui_kit::{
    AnyElement, ClickEvent, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px, rgb,
};
use std::rc::Rc;

/// Lightweight note row displayed inside `WorkspaceHome` and `SelectedEntryOverview`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewNoteRow {
    pub entry_id: String,
    pub display_name: String,
    pub path: String,
}

/// Overview info for a selected non-file entry (virtual group or FolderRef).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectedEntryOverview {
    Group {
        id: String,
        name: String,
        notes: Vec<OverviewNoteRow>,
    },
    FolderRef {
        id: String,
        name: String,
        path: String,
    },
}

/// Active FolderRef broken readiness notice banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRefReadinessBanner {
    pub message: String,
    pub retryable: bool,
}

/// Tone for `ActivityStatus` pill indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityTone {
    #[default]
    Neutral,
    Success,
    Warning,
    Danger,
    Accent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityStatusState {
    pub label: String,
    pub detail: Option<String>,
    pub tone: ActivityTone,
}

/// Startup splash screen shown while `startup_progress.blocking_shell` is true.
pub fn render_startup_splash(progress: &StartupProgress, palette: ShellPalette) -> AnyElement {
    let pct = progress.progress.clamp(0, 100) as f32;
    let fill_width = 148.0 * (pct / 100.0);

    div()
        .id("workspace-startup-shell")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .child(brand_logo(40.0))
        .child(
            div()
                .w(px(148.0))
                .h(px(3.0))
                .rounded_full()
                .bg(rgb(palette.border))
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(px(fill_width))
                        .rounded_full()
                        .bg(rgb(palette.accent)),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgb(palette.text_muted))
                .child(SharedString::from(progress.label.clone())),
        )
        .into_any_element()
}

/// Empty workspace landing view (shown when no collection is active).
pub fn render_empty_workspace(
    palette: ShellPalette,
    on_new_collection: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_import_folder: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_import_zip: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let action_btn =
        |id: &'static str,
         icon: UiIcon,
         label: &'static str,
         primary: bool,
         cb: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>| {
            let fg = if primary {
                palette.on_accent
            } else {
                palette.text_primary
            };
            let bg = if primary {
                palette.accent
            } else {
                palette.bg_primary
            };
            let border = if primary {
                palette.accent
            } else {
                palette.border
            };
            let hover_bg = if primary {
                palette.accent_hover
            } else {
                palette.bg_secondary
            };
            div()
                .id(id)
                .min_h(px(40.0))
                .px(px(16.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .flex()
                .items_center()
                .gap(px(8.0))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(hover_bg)))
                .on_click(move |ev, win, cx| cb(ev, win, cx))
                .child(ui_icon(icon, 16.0, fg))
                .child(label)
        };

    div()
        .id("empty-workspace")
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(16.0))
        .p(px(32.0))
        // Collectives logo inside 72×72px rounded-20px bordered card
        .child(
            div()
                .w(px(72.0))
                .h(px(72.0))
                .mb(px(8.0))
                .rounded(px(20.0))
                .border_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.bg_secondary))
                .flex()
                .items_center()
                .justify_center()
                .child(brand_logo(43.0)),
        )
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("A place for your ideas"),
        )
        .child(
            div()
                .text_size(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text_primary))
                .child("Welcome to Collectives"),
        )
        .child(
            div()
                .max_w(px(440.0))
                .text_size(px(15.0))
                .text_color(rgb(palette.text_secondary))
                .text_center()
                .child("Start a collection for your notes, or bring in the Markdown files you already use."),
        )
        .child(
            div()
                .mt(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .flex_wrap()
                .child(action_btn(
                    "empty-new-collection",
                    UiIcon::Plus,
                    "New Collection",
                    true,
                    on_new_collection,
                ))
                .child(action_btn(
                    "empty-import-folder",
                    UiIcon::FolderPlus,
                    "Import Folder",
                    false,
                    on_import_folder,
                ))
                .child(action_btn(
                    "empty-import-zip",
                    UiIcon::File,
                    "Import ZIP",
                    false,
                    on_import_zip,
                )),
        )
        .child(
            div()
                .mt(px(16.0))
                .text_size(px(12.0))
                .text_color(rgb(palette.text_secondary))
                .child("Your notes stay in local files that you own."),
        )
        .into_any_element()
}

/// Shared compact aligned overview row (`12px` Seti icon + name + path ellipsis + chevron).
fn render_overview_note_row(
    id: SharedString,
    note: OverviewNoteRow,
    is_last: bool,
    palette: ShellPalette,
    on_open: Rc<dyn Fn(OverviewNoteRow, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let note_path = note.path.clone();
    let note_name = note.display_name.clone();
    let mut row = div()
        .id(id)
        .w_full()
        .min_h(px(64.0))
        .px(px(14.0))
        .py(px(12.0))
        .flex()
        .items_center()
        .gap(px(12.0))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(palette.bg_hover)))
        .on_click(move |_ev, win, cx| on_open(note.clone(), win, cx));

    if !is_last {
        row = row.border_b_1().border_color(rgb(palette.border));
    }

    row.child(render_file_type_icon(
        &note_path,
        FILE_TYPE_ICON_SIZE,
        palette.is_dark,
    ))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(note_name)),
            )
            .child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_secondary))
                    .child(SharedString::from(note_path)),
            ),
    )
    .child(ui_icon(UiIcon::ChevronRight, 16.0, palette.text_secondary))
    .into_any_element()
}

/// Active collection home surface (shown when a collection is active and nothing is open/selected).
pub fn render_workspace_home(
    collection_name: &str,
    notes: &[OverviewNoteRow],
    palette: ShellPalette,
    on_new_note: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_quick_open: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_open_note: Rc<dyn Fn(OverviewNoteRow, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let visible_notes = &notes[..notes.len().min(5)];

    let mut body = div()
        .id("workspace-home")
        .w_full()
        .max_w(px(680.0))
        .mx_auto()
        .my_auto()
        .px(px(24.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("Your workspace"),
        )
        .child(
            div()
                .mt(px(8.0))
                .mb(px(10.0))
                .text_size(px(28.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text_primary))
                .child(SharedString::from(collection_name.to_string())),
        )
        .child(
            div()
                .text_size(px(15.0))
                .text_color(rgb(palette.text_secondary))
                .child("Pick up an idea, or start a new one."),
        )
        .child(
            div()
                .mt(px(20.0))
                .mb(px(28.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .id("workspace-home-new-note")
                        .min_h(px(38.0))
                        .px(px(16.0))
                        .rounded(px(6.0))
                        .bg(rgb(palette.accent))
                        .text_color(rgb(palette.on_accent))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.accent_hover)))
                        .on_click(move |ev, win, cx| on_new_note(ev, win, cx))
                        .child(ui_icon(UiIcon::Plus, 16.0, palette.on_accent))
                        .child("New note"),
                )
                .child(
                    div()
                        .id("workspace-home-quick-open")
                        .min_h(px(38.0))
                        .px(px(16.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_primary))
                        .text_color(rgb(palette.text_primary))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.bg_hover)))
                        .on_click(move |ev, win, cx| on_quick_open(ev, win, cx))
                        .child(ui_icon(UiIcon::Search, 16.0, palette.text_primary))
                        .child("Find a note"),
                ),
        );

    if visible_notes.is_empty() {
        body = body.child(
            div()
                .p(px(28.0))
                .rounded(px(10.0))
                .border_1()
                .border_dashed()
                .border_color(rgb(palette.border))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(ui_icon(UiIcon::File, 24.0, palette.text_secondary))
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text_primary))
                        .child("A little space for your ideas"),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(palette.text_secondary))
                        .child("Create your first note or add existing Markdown files from the sidebar."),
                ),
        );
    } else {
        let mut list_card = div()
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.bg_secondary))
            .overflow_hidden()
            .flex()
            .flex_col();

        for (idx, note) in visible_notes.iter().enumerate() {
            list_card = list_card.child(render_overview_note_row(
                SharedString::from(format!("workspace-home-note-{idx}")),
                note.clone(),
                idx + 1 == visible_notes.len(),
                palette,
                on_open_note.clone(),
            ));
        }

        body = body
            .child(
                div()
                    .mb(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_secondary))
                    .child(ui_icon(UiIcon::Folder, 16.0, palette.text_secondary))
                    .child("Notes in this collection"),
            )
            .child(list_card);
    }

    let kbd = |label: &'static str| {
        div()
            .px(px(5.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(rgb(palette.border))
            .text_size(px(11.0))
            .text_color(rgb(palette.text_secondary))
            .child(label)
    };

    body = body.child(
        div()
            .mt(px(28.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(rgb(palette.text_secondary))
            .child(kbd("Ctrl P"))
            .child("to find a note ·")
            .child(kbd("Ctrl N"))
            .child("to start writing"),
    );

    div()
        .id("workspace-home-scroll")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .justify_center()
        .child(body)
        .into_any_element()
}

/// Overview panel shown when a virtual group or external FolderRef is selected.
pub fn render_selected_entry_overview(
    overview: &SelectedEntryOverview,
    palette: ShellPalette,
    on_new_note: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_open_note: Rc<dyn Fn(OverviewNoteRow, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let (title, meta) = match overview {
        SelectedEntryOverview::Group { name, .. } => (name.clone(), "Virtual group"),
        SelectedEntryOverview::FolderRef { name, .. } => (name.clone(), "Folder reference"),
    };

    let mut panel = div()
        .id("selected-entry-panel")
        .size_full()
        .overflow_y_scroll()
        .p(px(32.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(
            div()
                .pb(px(24.0))
                .border_b_1()
                .border_color(rgb(palette.border))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_primary))
                        .child(SharedString::from(title)),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_secondary))
                        .child(meta),
                ),
        );

    match overview {
        SelectedEntryOverview::Group { notes, .. } => {
            let mut card = div()
                .p(px(20.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(rgb(palette.border))
                .bg(rgb(palette.bg_secondary))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_primary))
                        .child(SharedString::from(format!(
                            "Notes in this group ({})",
                            notes.len()
                        ))),
                );

            if notes.is_empty() {
                card = card.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(palette.text_secondary))
                        .child("This group is empty. Create a note here or add existing files."),
                );
            } else {
                let mut rows = div()
                    .w_full()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .bg(rgb(palette.bg_primary))
                    .overflow_hidden()
                    .flex()
                    .flex_col();
                for (idx, note) in notes.iter().take(100).enumerate() {
                    rows = rows.child(render_overview_note_row(
                        SharedString::from(format!("group-overview-note-{idx}")),
                        note.clone(),
                        idx + 1 == notes.len().min(100),
                        palette,
                        on_open_note.clone(),
                    ));
                }
                card = card.child(rows);
            }

            panel = panel
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(palette.text_secondary))
                        .child("This group organizes note references. It does not create a folder on disk."),
                )
                .child(card)
                .child(
                    div()
                        .id("group-overview-new-note")
                        .self_start()
                        .min_h(px(36.0))
                        .px(px(14.0))
                        .rounded(px(6.0))
                        .bg(rgb(palette.accent))
                        .text_color(rgb(palette.on_accent))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.accent_hover)))
                        .on_click(move |ev, win, cx| on_new_note(ev, win, cx))
                        .child("New note in this group"),
                );
        }
        SelectedEntryOverview::FolderRef { path, .. } => {
            panel = panel
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(rgb(palette.text_secondary))
                        .child("This folder is referenced in place. Files stay in their original location."),
                )
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_secondary))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_primary))
                        .child(SharedString::from(path.clone())),
                )
                .child(
                    div()
                        .id("folderref-overview-new-note")
                        .self_start()
                        .min_h(px(36.0))
                        .px(px(14.0))
                        .rounded(px(6.0))
                        .bg(rgb(palette.accent))
                        .text_color(rgb(palette.on_accent))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.accent_hover)))
                        .on_click(move |ev, win, cx| on_new_note(ev, win, cx))
                        .child("New note…"),
                );
        }
    }

    panel.into_any_element()
}

/// Banner displayed above workspace body when an active FolderRef child fails readiness.
pub fn render_folder_ref_readiness_notice(
    banner: &FolderRefReadinessBanner,
    palette: ShellPalette,
    on_retry: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let mut row = div()
        .id("folder-ref-readiness-notice")
        .w_full()
        .px(px(16.0))
        .py(px(10.0))
        .bg(rgb(palette.danger_bg))
        .border_b_1()
        .border_color(rgb(palette.danger))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .text_size(px(12.0))
        .text_color(rgb(palette.danger))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(SharedString::from(banner.message.clone())),
        );

    if banner.retryable {
        row = row.child(
            div()
                .id("folder-ref-retry-btn")
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(rgb(palette.danger))
                .cursor_pointer()
                .on_click(move |ev, win, cx| on_retry(ev, win, cx))
                .child("Retry"),
        );
    }

    row.into_any_element()
}

/// Floating `ActivityStatus` pill anchored bottom-left during background hydration or status updates.
pub fn render_activity_status_pill(
    status: &ActivityStatusState,
    palette: ShellPalette,
) -> AnyElement {
    let dot_color = match status.tone {
        ActivityTone::Neutral => palette.text_muted,
        ActivityTone::Success => palette.success,
        ActivityTone::Warning => palette.warning,
        ActivityTone::Danger => palette.danger,
        ActivityTone::Accent => palette.accent,
    };

    let mut pill = div()
        .id("activity-status-pill")
        .min_h(px(24.0))
        .px(px(10.0))
        .py(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(rgb(palette.border))
        .bg(rgb(palette.bg_secondary))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(11.0))
        .text_color(rgb(palette.text_secondary))
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(rgb(dot_color)),
        )
        .child(SharedString::from(status.label.clone()));

    if let Some(detail) = &status.detail
        && !detail.is_empty()
    {
        pill = pill.child(
            div()
                .text_color(rgb(palette.text_muted))
                .child(SharedString::from(detail.clone())),
        );
    }

    pill.into_any_element()
}
