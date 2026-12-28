//! Resizable Left Sidebar (`180–480px`), `40px` top action row, inline banners,
//! sticky `FILES` action bar, virtualized `FileTree`, and footer `CollectionPicker`.

use crate::platform::{MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH};
use crate::shell::icons::{ShellPalette, UiIcon, mix_rgb, ui_icon};
use crate::sidebar::collection_picker::{
    CollectionPickerCallbacks, render_collection_picker_popover, render_collection_picker_trigger,
};
use crate::sidebar::file_tree::{
    FlattenedTreeRow, InlineTreeEdit, TreeCallbacks, render_virtual_file_tree,
};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AnyElement, BoxShadow, ClickEvent, CursorStyle, Entity, FocusHandle, FontWeight, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, div, point,
    prelude::FluentBuilder as _, px, rgb,
};
use std::rc::Rc;
use tauri_app_lib::collection::model::Collection;

/// Clamp sidebar width to `180..=480px` matching `src/components/sidebar/Sidebar.tsx`.
pub fn clamp_sidebar_width(width: f32) -> f32 {
    if !width.is_finite() {
        return crate::platform::DEFAULT_SIDEBAR_WIDTH;
    }
    width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
}

/// Action error alert displayed inline above the tree when sidebar file/folder operations fail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarActionError {
    pub title: String,
    pub message: String,
    pub details: String,
}

/// Props for rendering the left sidebar island.
pub struct SidebarRenderProps<'a> {
    pub palette: ShellPalette,
    pub width: f32,
    pub is_resizing: bool,
    pub has_active_collection: bool,
    pub active_collection_name: Option<&'a str>,
    pub active_collection_id: Option<&'a str>,
    pub collections: &'a [Collection],
    pub collection_picker_open: bool,
    pub recovery_draft_count: usize,
    pub show_move_reminder: bool,
    pub action_error: Option<&'a SidebarActionError>,
    pub inline_edit: Option<&'a InlineTreeEdit>,
    pub inline_edit_input: Option<&'a Entity<InputState>>,
    pub file_search_input: Option<&'a Entity<InputState>>,
    pub file_search_query: &'a str,
    pub file_search_attention: f32,
    pub tree_focus_handle: Option<&'a FocusHandle>,
    pub tree_rows: Vec<FlattenedTreeRow>,
    pub tree_scroll_handle: &'a UniformListScrollHandle,
    pub on_new_note: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_clear_file_search: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_add_files: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_add_folder: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_create_group: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_review_recovery: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_review_move_prompt: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_dismiss_error: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_resize_mouse_down:
        Rc<dyn Fn(&MouseDownEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub tree_callbacks: TreeCallbacks,
    pub picker_callbacks: CollectionPickerCallbacks,
}

fn sidebar_icon_btn(
    id: &'static str,
    icon: UiIcon,
    size: f32,
    box_size: f32,
    palette: ShellPalette,
    on_click: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    div()
        .id(id)
        .w(px(box_size))
        .h(px(box_size))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(rgb(palette.text_secondary))
        .hover(move |s| {
            s.bg(rgb(palette.bg_hover))
                .text_color(rgb(palette.text_primary))
        })
        .on_click(move |ev, win, cx| {
            cx.stop_propagation();
            on_click(ev, win, cx);
        })
        .child(ui_icon(icon, size, palette.text_secondary))
        .into_any_element()
}

/// Render the complete resizable left sidebar island.
pub fn render_sidebar(props: SidebarRenderProps<'_>) -> AnyElement {
    let palette = props.palette;
    let width = clamp_sidebar_width(props.width);
    let has_rows = !props.tree_rows.is_empty();

    // 1. Compact 40px top row (`Group 3.png`: Search Files... + add file / add folder / + group)
    let mut top_bar = div()
        .id("sidebar-top-bar")
        .w_full()
        .h(px(40.0))
        .flex_shrink_0()
        .px(px(8.0))
        .gap(px(4.0))
        .border_b_1()
        .border_color(rgb(palette.border))
        .flex()
        .items_center();

    if props.has_active_collection {
        let search_has_text = !props.file_search_query.is_empty();
        let on_clear_search = props.on_clear_file_search.clone();
        let search_input_el: AnyElement = if let Some(input_entity) = props.file_search_input {
            Input::new(input_entity)
                .xsmall()
                .appearance(false)
                .bordered(false)
                .w_full()
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(12.0))
                .text_color(rgb(palette.text_muted))
                .child("Search Files…")
                .into_any_element()
        };

        let attention = props.file_search_attention.clamp(0.0, 1.0);
        let search_border = if attention > 0.01 {
            mix_rgb(palette.accent, palette.border, attention)
        } else {
            palette.border
        };
        let search_bg = if attention > 0.01 {
            mix_rgb(palette.accent, palette.bg_primary, 0.16 * attention)
        } else {
            palette.bg_primary
        };
        let search_icon_color = if attention > 0.01 {
            mix_rgb(palette.accent, palette.text_muted, attention)
        } else {
            palette.text_muted
        };

        let mut search_box = div()
            .id("sidebar-file-search-box")
            .flex_1()
            .min_w_0()
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(rgb(search_border))
            .bg(rgb(search_bg))
            .when(attention > 0.01, |el| {
                let glow: Hsla = rgb(palette.accent).into();
                el.shadow(vec![BoxShadow {
                    color: glow.opacity(0.55 * attention),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(10.0 * attention),
                    spread_radius: px(2.5 * attention),
                    inset: false,
                }])
            })
            .flex()
            .items_center()
            .gap(px(5.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui_icon(UiIcon::Search, 13.0, search_icon_color))
            .child(div().flex_1().min_w_0().child(search_input_el));

        if search_has_text {
            search_box = search_box.child(
                div()
                    .id("sidebar-file-search-clear")
                    .w(px(16.0))
                    .h(px(16.0))
                    .flex_shrink_0()
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(palette.bg_hover)))
                    .on_click(move |ev, win, cx| {
                        cx.stop_propagation();
                        on_clear_search(ev, win, cx);
                    })
                    .child(ui_icon(UiIcon::Close, 11.0, palette.text_muted)),
            );
        }

        top_bar = top_bar.child(search_box).child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(sidebar_icon_btn(
                    "sidebar-add-files-btn",
                    UiIcon::FilePlus,
                    14.0,
                    26.0,
                    palette,
                    props.on_add_files.clone(),
                ))
                .child(sidebar_icon_btn(
                    "sidebar-add-folder-btn",
                    UiIcon::FolderPlus,
                    14.0,
                    26.0,
                    palette,
                    props.on_add_folder.clone(),
                ))
                .child(sidebar_icon_btn(
                    "sidebar-create-group-btn",
                    UiIcon::Plus,
                    14.0,
                    26.0,
                    palette,
                    props.on_create_group,
                )),
        );
    } else {
        top_bar = top_bar.child(
            div()
                .flex_1()
                .pl(px(4.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text_secondary))
                .child("Workspace"),
        );
    }

    // 2. Main content area (banners + sticky FILES bar + virtualized tree)
    let mut content = div()
        .id("sidebar-content")
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden();

    if props.recovery_draft_count > 0 {
        let on_review = props.on_review_recovery;
        let label = format!(
            "{} recovered draft{} need review.",
            props.recovery_draft_count,
            if props.recovery_draft_count == 1 {
                ""
            } else {
                "s"
            }
        );
        content = content.child(
            div()
                .mx(px(10.0))
                .mt(px(8.0))
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(5.0))
                .bg(rgb(palette.bg_hover))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .text_size(px(12.0))
                .text_color(rgb(palette.text_secondary))
                .child(div().flex_1().min_w_0().child(SharedString::from(label)))
                .child(
                    div()
                        .id("sidebar-review-recovery")
                        .text_color(rgb(palette.accent))
                        .cursor_pointer()
                        .on_click(move |ev, win, cx| on_review(ev, win, cx))
                        .child("Review"),
                ),
        );
    }

    if !props.has_active_collection {
        let on_new_col = props.picker_callbacks.on_new_collection.clone();
        content = content.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .px(px(16.0))
                .py(px(32.0))
                .text_size(px(13.0))
                .text_color(rgb(palette.text_muted))
                .child(ui_icon(UiIcon::Folder, 22.0, palette.text_muted))
                .child(
                    div()
                        .text_center()
                        .child("Choose a collection or start from your local notes."),
                )
                .child(
                    div()
                        .id("sidebar-empty-create-col")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(rgb(palette.text_primary))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.bg_hover)))
                        .on_click(move |ev, win, cx| on_new_col(ev, win, cx))
                        .child(ui_icon(UiIcon::Plus, 14.0, palette.text_primary))
                        .child("Create collection"),
                ),
        );
    } else {
        if props.show_move_reminder {
            let on_review = props.on_review_move_prompt;
            content = content.child(
                div()
                    .mx(px(10.0))
                    .mt(px(8.0))
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(5.0))
                    .bg(rgb(palette.bg_hover))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.0))
                    .text_color(rgb(palette.text_secondary))
                    .child("Moved file needs attention.")
                    .child(
                        div()
                            .id("sidebar-review-move")
                            .text_color(rgb(palette.accent))
                            .cursor_pointer()
                            .on_click(move |ev, win, cx| on_review(ev, win, cx))
                            .child("Review"),
                    ),
            );
        }

        if let Some(error) = props.action_error {
            let on_dismiss = props.on_dismiss_error;
            content = content.child(
                div()
                    .mx(px(10.0))
                    .mt(px(8.0))
                    .p(px(10.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(rgb(palette.danger))
                    .bg(rgb(palette.danger_bg))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .text_size(px(12.0))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary))
                            .child(SharedString::from(error.title.clone())),
                    )
                    .child(
                        div()
                            .text_color(rgb(palette.text_secondary))
                            .child(SharedString::from(error.message.clone())),
                    )
                    .child(
                        div()
                            .id("sidebar-dismiss-error")
                            .self_end()
                            .text_color(rgb(palette.danger))
                            .cursor_pointer()
                            .on_click(move |ev, win, cx| on_dismiss(ev, win, cx))
                            .child("Dismiss"),
                    ),
            );
        }

        // Sticky `FILES` action bar (`FILES` label + "+ Note" pill)
        let on_new_note = props.on_new_note;
        content = content.child(
            div()
                .id("sidebar-files-bar")
                .w_full()
                .flex_shrink_0()
                .pl(px(12.0))
                .pr(px(8.0))
                .py(px(6.0))
                .bg(rgb(palette.bg_secondary))
                .border_b_1()
                .border_color(rgb(palette.border))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.text_muted))
                        .child("FILES"),
                )
                .child(
                    div()
                        .id("sidebar-new-note-btn")
                        .h(px(24.0))
                        .px(px(9.0))
                        .rounded(px(6.0))
                        .bg(rgb(palette.accent))
                        .text_color(rgb(palette.on_accent))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.accent_hover)))
                        .on_click(move |ev, win, cx| {
                            cx.stop_propagation();
                            on_new_note(ev, win, cx);
                        })
                        .child(ui_icon(UiIcon::Plus, 12.0, palette.on_accent))
                        .child("Note"),
                ),
        );

        // Optional inline create / rename input bar
        if let Some(edit) = props.inline_edit {
            let (title, draft, err) = match edit {
                InlineTreeEdit::CreateRootGroup { draft, error } => {
                    ("New group", draft.as_str(), error.as_deref())
                }
                InlineTreeEdit::CreateSubGroup { draft, error, .. } => {
                    ("New subgroup", draft.as_str(), error.as_deref())
                }
                InlineTreeEdit::RenameGroup { draft, error, .. } => {
                    ("Rename group", draft.as_str(), error.as_deref())
                }
            };
            let on_commit = props.tree_callbacks.on_inline_input_commit.clone();
            let on_cancel = props.tree_callbacks.on_inline_input_cancel.clone();
            let input_field: AnyElement = if let Some(input_entity) = props.inline_edit_input {
                Input::new(input_entity).xsmall().into_any_element()
            } else {
                div()
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .text_color(rgb(palette.text_primary))
                    .child(SharedString::from(if draft.is_empty() {
                        "Type a name…".to_string()
                    } else {
                        draft.to_string()
                    }))
                    .into_any_element()
            };
            let mut box_el = div()
                .id("sidebar-inline-edit-box")
                .mx(px(8.0))
                .mt(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(palette.accent_border))
                .bg(rgb(palette.bg_primary))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .text_size(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(palette.accent))
                        .child(title),
                )
                .child(input_field);
            if let Some(msg) = err {
                box_el = box_el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(palette.danger))
                        .child(SharedString::from(msg.to_string())),
                );
            }
            box_el = box_el.child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("inline-edit-cancel")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .text_color(rgb(palette.text_secondary))
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(palette.bg_hover)))
                            .on_click(move |ev, win, cx| on_cancel(ev, win, cx))
                            .child("Cancel"),
                    )
                    .child(
                        div()
                            .id("inline-edit-save")
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(rgb(palette.accent))
                            .text_color(rgb(palette.on_accent))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .on_click(move |ev, win, cx| on_commit(ev, win, cx))
                            .child("Save"),
                    ),
            );
            content = content.child(box_el);
        }

        // Virtualized tree scroll area or empty state
        if has_rows {
            let mut tree_wrap = div()
                .id("sidebar-tree-focus-container")
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(render_virtual_file_tree(
                    props.tree_rows,
                    props.tree_scroll_handle,
                    palette,
                    props.tree_callbacks,
                ));
            if let Some(fh) = props.tree_focus_handle {
                tree_wrap = tree_wrap.track_focus(fh);
            }
            content = content.child(tree_wrap);
        } else if !props.file_search_query.trim().is_empty() {
            let on_clear = props.on_clear_file_search;
            let query_display = props.file_search_query.trim().to_string();
            content = content.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .py(px(24.0))
                    .text_size(px(12.5))
                    .text_color(rgb(palette.text_muted))
                    .child(ui_icon(UiIcon::Search, 20.0, palette.text_muted))
                    .child(div().text_center().child(SharedString::from(format!(
                        "No files match “{query_display}”."
                    ))))
                    .child(
                        div()
                            .id("sidebar-clear-file-search-empty")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.accent))
                            .cursor_pointer()
                            .hover(move |s| s.bg(rgb(palette.bg_hover)))
                            .on_click(move |ev, win, cx| on_clear(ev, win, cx))
                            .child("Clear search"),
                    ),
            );
        } else {
            let on_add_files = props.on_add_files;
            let on_add_folder = props.on_add_folder;
            content = content.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .px(px(16.0))
                    .py(px(24.0))
                    .text_size(px(12.5))
                    .text_color(rgb(palette.text_muted))
                    .child(ui_icon(UiIcon::FilePlus, 22.0, palette.text_muted))
                    .child("No notes here yet.")
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("tree-empty-add-files")
                                    .w_full()
                                    .py(px(6.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_color(rgb(palette.text_primary))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgb(palette.bg_hover)))
                                    .on_click(move |ev, win, cx| on_add_files(ev, win, cx))
                                    .child(ui_icon(UiIcon::FilePlus, 14.0, palette.text_primary))
                                    .child("Add Files"),
                            )
                            .child(
                                div()
                                    .id("tree-empty-add-folder")
                                    .w_full()
                                    .py(px(6.0))
                                    .rounded(px(5.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .text_color(rgb(palette.text_primary))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(rgb(palette.bg_hover)))
                                    .on_click(move |ev, win, cx| on_add_folder(ev, win, cx))
                                    .child(ui_icon(UiIcon::FolderPlus, 14.0, palette.text_primary))
                                    .child("Add Folder"),
                            ),
                    ),
            );
        }
    }

    // 3. Footer CollectionPicker (with upward popover anchored above pill)
    let mut footer = div()
        .id("sidebar-footer")
        .relative()
        .w_full()
        .min_h(px(44.0))
        .flex_shrink_0()
        .px(px(8.0))
        .py(px(7.0))
        .border_t_1()
        .border_color(rgb(palette.border))
        .bg(rgb(palette.bg_secondary))
        .flex()
        .items_center()
        .child(render_collection_picker_trigger(
            props.active_collection_name,
            props.collection_picker_open,
            palette,
            props.picker_callbacks.on_toggle_open.clone(),
        ));

    if props.collection_picker_open {
        footer = footer.child(
            div()
                .absolute()
                .bottom(px(50.0))
                .left(px(8.0))
                .right(px(8.0))
                .child(render_collection_picker_popover(
                    props.collections,
                    props.active_collection_id,
                    palette,
                    &props.picker_callbacks,
                )),
        );
    }

    // 4. Right-edge 4px resize handle
    let on_resize_down = props.on_resize_mouse_down;
    let resizer = div()
        .id("sidebar-resizer")
        .absolute()
        .top(px(16.0))
        .bottom(px(16.0))
        .right(px(0.0))
        .w(px(4.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .when(props.is_resizing, |el| el.bg(rgb(palette.accent)))
        .hover(move |s| s.bg(rgb(palette.accent)))
        .on_mouse_down(MouseButton::Left, move |ev, win, cx| {
            cx.stop_propagation();
            on_resize_down(ev, win, cx);
        });

    div()
        .id("sidebar-island")
        .relative()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .rounded(px(10.0))
        .border_1()
        .border_color(rgb(palette.island_surface_edge))
        .bg(rgb(palette.bg_secondary))
        .overflow_hidden()
        .flex()
        .flex_col()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(top_bar)
        .child(content)
        .child(footer)
        .child(resizer)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_sidebar_width_between_180_and_480() {
        assert_eq!(clamp_sidebar_width(100.0), 180.0);
        assert_eq!(clamp_sidebar_width(280.0), 280.0);
        assert_eq!(clamp_sidebar_width(900.0), 480.0);
        assert_eq!(clamp_sidebar_width(f32::NAN), 280.0);
    }
}
