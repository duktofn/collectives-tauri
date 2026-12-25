//! Accent-tinted footer `CollectionPicker` pill and upward popover menu
//! (Switch, Inline Rename, Relink, Export ZIP, Delete Collection, New Collection, Import Folder, Import ZIP).

use crate::shell::icons::{ShellPalette, UiIcon, ui_icon};
use gpui_kit::{
    AnyElement, ClickEvent, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px, rgb,
};
use std::rc::Rc;
use tauri_app_lib::collection::model::Collection;

/// Sanitize collection name for folder export matching `CollectionItem.tsx`.
pub fn derive_collection_export_target(parent: &str, name: &str) -> String {
    let mut sanitized: String = name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    sanitized = sanitized.trim().trim_end_matches(['.', ' ']).to_string();
    if sanitized.is_empty() {
        sanitized = "Collection".to_string();
    }
    let clean_parent = parent.trim_end_matches(['/', '\\']);
    format!("{clean_parent}/{sanitized}")
}

/// Callbacks wired from `CollectionPicker` to the root shell.
#[derive(Clone)]
pub struct CollectionPickerCallbacks {
    pub on_toggle_open: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_switch: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_start_rename: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_relink_collection: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_export_zip: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_close_collection: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_delete_collection: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_new_collection: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_import_folder: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_import_zip: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
}

/// Render the footer accent-tinted `CollectionPicker` pill button.
pub fn render_collection_picker_trigger(
    active_name: Option<&str>,
    is_open: bool,
    palette: ShellPalette,
    on_toggle_open: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let bg = if is_open {
        palette.accent_pill_hover_bg
    } else {
        palette.accent_pill_bg
    };
    let border = if is_open {
        palette.accent_pill_border
    } else {
        palette.accent_border
    };
    let label = active_name.unwrap_or("Choose a collection").to_string();

    div()
        .id("sidebar-collection-trigger")
        .w_full()
        .h(px(30.0))
        .px(px(10.0))
        .gap(px(7.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(move |s| {
            s.bg(rgb(palette.accent_pill_hover_bg))
                .border_color(rgb(palette.accent_pill_border))
        })
        .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
            cx.stop_propagation();
        })
        .on_click(move |ev, win, cx| {
            cx.stop_propagation();
            on_toggle_open(ev, win, cx);
        })
        .child(ui_icon(UiIcon::Folder, 13.0, palette.accent))
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.accent))
                .child("COLLECTION"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text_primary))
                .child(SharedString::from(label)),
        )
        .child(ui_icon(
            if is_open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            12.0,
            palette.text_secondary,
        ))
        .into_any_element()
}

fn menu_action_row(
    id: &'static str,
    icon: UiIcon,
    label: &'static str,
    danger: bool,
    palette: ShellPalette,
    on_click: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let fg = if danger {
        palette.danger
    } else {
        palette.text_secondary
    };
    let hover_bg = if danger {
        palette.danger_bg
    } else {
        palette.bg_hover
    };
    let hover_fg = if danger {
        palette.danger
    } else {
        palette.text_primary
    };
    div()
        .id(id)
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_size(px(13.0))
        .text_color(rgb(fg))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(hover_fg)))
        .on_click(move |ev, win, cx| {
            cx.stop_propagation();
            on_click(ev, win, cx);
        })
        .child(ui_icon(icon, 14.0, fg))
        .child(label)
        .into_any_element()
}

/// Render the upward-opening `CollectionPicker` popover anchored above the footer pill.
pub fn render_collection_picker_popover(
    collections: &[Collection],
    active_id: Option<&str>,
    palette: ShellPalette,
    callbacks: &CollectionPickerCallbacks,
) -> AnyElement {
    let mut list = div()
        .id("collection-picker-listbox")
        .w_full()
        .max_h(px(220.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.0));

    for (idx, col) in collections.iter().enumerate() {
        let is_active = active_id == Some(col.id.as_str());
        let col_id = col.id.clone();
        let on_switch = callbacks.on_switch.clone();
        let mut row = div()
            .id(SharedString::from(format!("collection-option-{idx}")))
            .w_full()
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(13.0))
            .cursor_pointer()
            .on_click(move |_ev, win, cx| {
                cx.stop_propagation();
                on_switch(col_id.clone(), win, cx);
            });

        if is_active {
            row = row
                .bg(rgb(palette.bg_active))
                .text_color(rgb(palette.text_primary))
                .font_weight(FontWeight::MEDIUM);
        } else {
            row = row.text_color(rgb(palette.text_secondary)).hover(move |s| {
                s.bg(rgb(palette.bg_hover))
                    .text_color(rgb(palette.text_primary))
            });
        }

        row = row
            .child(ui_icon(
                UiIcon::Folder,
                14.0,
                if is_active {
                    palette.accent
                } else {
                    palette.text_secondary
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(SharedString::from(col.name.clone())),
            );
        list = list.child(row);
    }

    let mut popover = div()
        .id("sidebar-collection-dropdown")
        .w_full()
        .max_h(px(440.0))
        .p(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(palette.border))
        .bg(rgb(palette.bg_secondary))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .px(px(10.0))
                .pt(px(4.0))
                .pb(px(4.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.text_muted))
                .child("COLLECTIONS"),
        )
        .child(list)
        .child(div().h(px(1.0)).my(px(4.0)).bg(rgb(palette.border)));

    if active_id.is_some() {
        popover = popover
            .child(menu_action_row(
                "collection-action-rename",
                UiIcon::Edit,
                "Rename collection",
                false,
                palette,
                callbacks.on_start_rename.clone(),
            ))
            .child(menu_action_row(
                "collection-action-relink",
                UiIcon::FolderOpen,
                "Relink collection",
                false,
                palette,
                callbacks.on_relink_collection.clone(),
            ))
            .child(menu_action_row(
                "collection-action-export-zip",
                UiIcon::Download,
                "Export ZIP",
                false,
                palette,
                callbacks.on_export_zip.clone(),
            ))
            .child(menu_action_row(
                "collection-action-close",
                UiIcon::Close,
                "Close collection",
                false,
                palette,
                callbacks.on_close_collection.clone(),
            ))
            .child(menu_action_row(
                "collection-action-delete",
                UiIcon::Trash,
                "Delete collection",
                true,
                palette,
                callbacks.on_delete_collection.clone(),
            ))
            .child(div().h(px(1.0)).my(px(4.0)).bg(rgb(palette.border)));
    }

    popover
        .child(menu_action_row(
            "collection-action-new",
            UiIcon::Plus,
            "New Collection",
            false,
            palette,
            callbacks.on_new_collection.clone(),
        ))
        .child(menu_action_row(
            "collection-action-import-folder",
            UiIcon::FolderPlus,
            "Import Local Folder",
            false,
            palette,
            callbacks.on_import_folder.clone(),
        ))
        .child(menu_action_row(
            "collection-action-import-zip",
            UiIcon::Archive,
            "Import ZIP Archive",
            false,
            palette,
            callbacks.on_import_zip.clone(),
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_export_collection_folder_target() {
        assert_eq!(
            derive_collection_export_target(r"C:\Exports\", "My:Docs/2026."),
            r"C:\Exports/My_Docs_2026"
        );
        assert_eq!(
            derive_collection_export_target("/tmp/out/", " ... "),
            "/tmp/out/Collection"
        );
    }
}
