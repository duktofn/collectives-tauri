//! Unified 40px custom frameless `WindowFrame` and per-collection open-file tab strip.

use crate::editor::hscroll::horizontal_fade_overlay;
use crate::shell::icons::{
    FILE_TYPE_ICON_SIZE, ShellPalette, UiIcon, render_file_type_icon, ui_icon,
};
use crate::types::{SaveStatusKind, TabItem};
use gpui_kit::{
    AnyElement, ClickEvent, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    WindowControlArea, div, px, rgb,
};
use std::collections::HashMap;
use std::rc::Rc;

/// Fixed unified titlebar height (`40px`).
pub const TITLEBAR_HEIGHT: f32 = 40.0;
pub const TAB_WIDTH_MIN: f32 = 100.0;
pub const TAB_WIDTH_MAX: f32 = 280.0;
pub const TAB_WIDTH_DEFAULT: f32 = 160.0;
pub const WINDOW_CONTROL_WIDTH: f32 = 44.0;
pub const TOPBAR_ICON_BTN_SIZE: f32 = 28.0;
pub const TAB_HEIGHT: f32 = 28.0;

/// Clamp tab width to `100..=280px` (falling back to `160px` on non-finite/non-positive values).
pub fn clamp_tab_width(width: f32) -> f32 {
    if !width.is_finite() || width <= 0.0 {
        return TAB_WIDTH_DEFAULT;
    }
    width.clamp(TAB_WIDTH_MIN, TAB_WIDTH_MAX)
}

/// Normalize path separators and case for cross-platform tab deduplication (matches `editorTabs.ts`).
pub fn normalize_tab_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

/// Case-insensitive slash-normalized path equality for tabs.
pub fn is_same_tab_path(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(l), Some(r)) if !l.is_empty() && !r.is_empty() => {
            normalize_tab_path(l) == normalize_tab_path(r)
        }
        _ => false,
    }
}

/// Basename label for a tab, stripping trailing `.md` case-insensitively.
pub fn tab_label_for_path(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or(path);
    if base.len() > 3 && base[base.len() - 3..].eq_ignore_ascii_case(".md") {
        base[..base.len() - 3].to_string()
    } else if !base.is_empty() {
        base.to_string()
    } else {
        path.to_string()
    }
}

/// Returns true when the file path can be formatted from the topbar `Format` button
/// (matches `editor::commands::can_format_document`: `.json`, `.html`, `.htm`).
pub fn can_format_document_path(path: &str) -> bool {
    let ext = crate::shell::icons::file_extension(path);
    matches!(ext.as_str(), "json" | "html" | "htm")
}

/// Per-collection open-file tab strip state matching `src/features/editor/editorTabs.ts`.
#[derive(Debug, Clone, Default)]
pub struct TabStripState {
    tabs_by_collection: HashMap<String, Vec<TabItem>>,
}

impl TabStripState {
    pub fn get_tabs(&self, collection_id: Option<&str>) -> &[TabItem] {
        match collection_id {
            Some(id) => self
                .tabs_by_collection
                .get(id)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            None => &[],
        }
    }

    pub fn has_path(&self, collection_id: Option<&str>, path: Option<&str>) -> bool {
        let (Some(id), Some(path)) = (collection_id, path) else {
            return false;
        };
        let normalized = normalize_tab_path(path);
        self.tabs_by_collection.get(id).is_some_and(|tabs| {
            tabs.iter()
                .any(|tab| normalize_tab_path(&tab.path) == normalized)
        })
    }

    /// Return tabs for display, appending a synthetic transient tab if `active_path` is not yet stored.
    pub fn display_tabs(
        &self,
        collection_id: Option<&str>,
        active_path: Option<&str>,
    ) -> Vec<TabItem> {
        let mut tabs = self.get_tabs(collection_id).to_vec();
        if let Some(active) = active_path
            && !active.is_empty()
            && !tabs
                .iter()
                .any(|t| is_same_tab_path(Some(&t.path), Some(active)))
        {
            tabs.push(TabItem {
                entry_id: active.to_string(),
                path: active.to_string(),
                label: tab_label_for_path(active),
            });
        }
        tabs
    }

    pub fn ensure_tab(&mut self, collection_id: &str, entry_id: &str, path: &str) {
        if collection_id.is_empty() || path.is_empty() {
            return;
        }
        let normalized = normalize_tab_path(path);
        let label = tab_label_for_path(path);
        let list = self
            .tabs_by_collection
            .entry(collection_id.to_string())
            .or_default();
        if let Some(existing) = list
            .iter_mut()
            .find(|tab| normalize_tab_path(&tab.path) == normalized)
        {
            existing.entry_id = entry_id.to_string();
            existing.path = path.to_string();
            existing.label = label;
            return;
        }
        list.push(TabItem {
            entry_id: entry_id.to_string(),
            path: path.to_string(),
            label,
        });
    }

    /// Returns the neighbor tab to activate when closing `path` (right neighbor first, then left).
    pub fn get_next_tab_after_close(&self, collection_id: &str, path: &str) -> Option<TabItem> {
        let list = self.tabs_by_collection.get(collection_id)?;
        let normalized = normalize_tab_path(path);
        let index = list
            .iter()
            .position(|tab| normalize_tab_path(&tab.path) == normalized)?;
        if index + 1 < list.len() {
            Some(list[index + 1].clone())
        } else if index > 0 {
            Some(list[index - 1].clone())
        } else {
            None
        }
    }

    pub fn remove_tab(&mut self, collection_id: &str, path: &str) {
        let Some(list) = self.tabs_by_collection.get_mut(collection_id) else {
            return;
        };
        let normalized = normalize_tab_path(path);
        list.retain(|tab| normalize_tab_path(&tab.path) != normalized);
    }

    pub fn clear_collection(&mut self, collection_id: &str) {
        if let Some(list) = self.tabs_by_collection.get_mut(collection_id) {
            list.clear();
        }
    }

    pub fn replace_all(&mut self, tabs_by_collection: HashMap<String, Vec<TabItem>>) {
        self.tabs_by_collection = tabs_by_collection;
    }
}

/// View inputs for rendering the unified 40px topbar.
pub struct TopbarRenderProps<'a> {
    pub palette: ShellPalette,
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    pub is_maximized: bool,
    pub is_render_mode: bool,
    pub can_format: bool,
    pub is_formatting: bool,
    pub is_markdown: bool,
    pub reference_panel_open: bool,
    pub settings_open: bool,
    pub quick_notes_open: bool,
    pub active_path: Option<&'a str>,
    pub active_save_status: SaveStatusKind,
    pub active_read_only: bool,
    pub tabs: &'a [TabItem],
    pub tab_width: f32,
    pub tab_scroll_handle: &'a ScrollHandle,
    pub viewport_width: f32,
    pub on_toggle_sidebar: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_refresh_render: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_select_tab: Rc<dyn Fn(TabItem, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_close_tab: Rc<dyn Fn(TabItem, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_format: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_open_quick_notes: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_toggle_reference_panel:
        Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_open_settings: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_minimize: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_toggle_maximize: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_close_window: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
}

fn topbar_icon_button(
    id: impl Into<SharedString>,
    icon: UiIcon,
    icon_size: f32,
    active: bool,
    palette: ShellPalette,
    on_click: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let fg = if active {
        palette.accent
    } else {
        palette.text_secondary
    };
    let bg = if active {
        palette.accent_subtle_bg
    } else {
        0x000000
    };
    let mut btn = div()
        .id(id.into())
        .w(px(TOPBAR_ICON_BTN_SIZE))
        .h(px(TOPBAR_ICON_BTN_SIZE))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(rgb(fg))
        .hover(move |s| {
            s.bg(rgb(palette.bg_hover))
                .text_color(rgb(palette.text_primary))
        })
        .on_click(move |ev, win, cx| on_click(ev, win, cx))
        .child(ui_icon(icon, icon_size, fg));
    if active {
        btn = btn.bg(rgb(bg));
    }
    btn.into_any_element()
}

fn render_window_control_btn(
    id: &'static str,
    icon: UiIcon,
    area: WindowControlArea,
    is_close: bool,
    palette: ShellPalette,
    on_click: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let hover_bg = if is_close {
        palette.window_close_hover
    } else {
        palette.bg_hover
    };
    let hover_fg = if is_close {
        0xffffff
    } else {
        palette.text_primary
    };
    div()
        .id(id)
        .w(px(WINDOW_CONTROL_WIDTH))
        .h(px(TITLEBAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(area)
        .text_color(rgb(palette.text_primary))
        .hover(move |s| s.bg(rgb(hover_bg)).text_color(rgb(hover_fg)))
        .on_click(move |ev, win, cx| on_click(ev, win, cx))
        .child(ui_icon(icon, 12.0, palette.text_primary))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_tab_item(
    idx: usize,
    tab: TabItem,
    is_active: bool,
    tab_width: f32,
    save_status: SaveStatusKind,
    is_read_only: bool,
    palette: ShellPalette,
    on_select: Rc<dyn Fn(TabItem, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    on_close: Rc<dyn Fn(TabItem, &mut gpui_kit::Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let dirty_or_attention = is_active
        && matches!(
            save_status,
            SaveStatusKind::Dirty
                | SaveStatusKind::Saving
                | SaveStatusKind::Warning
                | SaveStatusKind::ConflictFile
                | SaveStatusKind::ConflictMetadata
                | SaveStatusKind::Error
        );
    let needs_attention = matches!(
        save_status,
        SaveStatusKind::Warning
            | SaveStatusKind::ConflictFile
            | SaveStatusKind::ConflictMetadata
            | SaveStatusKind::Error
    );

    let tab_for_select = tab.clone();
    let tab_for_middle = tab.clone();
    let tab_for_close = tab.clone();
    let close_for_middle = on_close.clone();

    let mut container = div()
        .id(SharedString::from(format!("topbar-tab-{idx}")))
        .group(SharedString::from(format!("tab-{idx}")))
        .flex_shrink_0()
        .w(px(tab_width))
        .min_w(px(tab_width))
        .max_w(px(tab_width))
        .h(px(TAB_HEIGHT))
        .pl(px(10.0))
        .pr(px(6.0))
        .gap(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .flex()
        .items_center()
        .cursor_pointer()
        .text_size(px(12.0))
        .on_mouse_down(MouseButton::Middle, move |_ev, win, cx| {
            close_for_middle(tab_for_middle.clone(), win, cx);
        })
        .on_click(move |_ev, win, cx| {
            on_select(tab_for_select.clone(), win, cx);
        });

    if is_active {
        container = container
            .bg(rgb(palette.bg_primary))
            .border_color(rgb(palette.border))
            .text_color(rgb(palette.text_primary))
            .font_weight(FontWeight::SEMIBOLD);
    } else {
        container = container
            .border_color(gpui_kit::transparent_black())
            .text_color(rgb(palette.text_secondary))
            .font_weight(FontWeight::MEDIUM)
            .hover(move |s| {
                s.bg(rgb(palette.bg_hover))
                    .text_color(rgb(palette.text_primary))
            });
    }

    // 12px Seti icon
    container = container.child(render_file_type_icon(
        &tab.path,
        FILE_TYPE_ICON_SIZE,
        palette.is_dark,
    ));

    // Title label with ellipsis
    container = container.child(
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(SharedString::from(tab.label.clone())),
    );

    // Unsaved dirty / saving / attention dot (6×6px circle)
    if dirty_or_attention {
        let dot_color = if needs_attention {
            palette.danger
        } else {
            palette.accent
        };
        container = container.child(
            div()
                .flex_shrink_0()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(rgb(dot_color)),
        );
    }

    // Read-only badge (active tab only)
    if is_active && is_read_only {
        container = container.child(
            div()
                .flex_shrink_0()
                .px(px(4.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(rgb(palette.warning_bg))
                .border_1()
                .border_color(rgb(palette.warning))
                .text_size(px(9.0))
                .text_color(rgb(palette.warning))
                .child("RO"),
        );
    }

    // Close × button (18×18px)
    let close_fg = if is_active {
        palette.text_secondary
    } else {
        palette.text_muted
    };
    let close_opacity = if is_active { 0.85 } else { 0.0 };
    container = container.child(
        div()
            .id(SharedString::from(format!("topbar-tab-close-{idx}")))
            .flex_shrink_0()
            .w(px(18.0))
            .h(px(18.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .opacity(close_opacity)
            .group_hover(SharedString::from(format!("tab-{idx}")), |s| {
                s.opacity(0.85)
            })
            .hover(move |s| {
                s.opacity(1.0)
                    .bg(rgb(palette.bg_hover))
                    .text_color(rgb(palette.text_primary))
            })
            .on_mouse_down(MouseButton::Left, |_ev, _win, cx| {
                cx.stop_propagation();
            })
            .on_click(move |_ev, win, cx| {
                cx.stop_propagation();
                on_close(tab_for_close.clone(), win, cx);
            })
            .child(ui_icon(UiIcon::Close, 12.0, close_fg)),
    );

    container.into_any_element()
}

/// Render the unified 40px frameless topbar with aligned tab strip and Windows/Linux window controls.
pub fn render_topbar(props: TopbarRenderProps<'_>) -> AnyElement {
    let palette = props.palette;
    let tab_width = clamp_tab_width(props.tab_width);
    let compact = props.viewport_width <= 760.0;
    let left_zone_width = if compact {
        76.0
    } else {
        (props.sidebar_width + 24.0).max(76.0)
    };
    let max_tabs_width = if compact {
        (props.viewport_width - 290.0).max(120.0)
    } else {
        (props.viewport_width - props.sidebar_width - 320.0).max(180.0)
    };

    // Left zone: [Sidebar toggle, conditional Refresh render] + drag spacer
    let mut left_actions = div()
        .flex_shrink_0()
        .pl(px(8.0))
        .flex()
        .items_center()
        .gap(px(3.0))
        .child(topbar_icon_button(
            "topbar-sidebar-toggle",
            UiIcon::PanelLeft,
            15.0,
            props.sidebar_open,
            palette,
            props.on_toggle_sidebar,
        ));

    if props.is_render_mode {
        left_actions = left_actions.child(topbar_icon_button(
            "topbar-refresh-render",
            UiIcon::RefreshCw,
            14.0,
            false,
            palette,
            props.on_refresh_render,
        ));
    }

    let left_zone = div()
        .flex_shrink_0()
        .w(px(left_zone_width))
        .min_w(px(76.0))
        .h_full()
        .flex()
        .items_center()
        .child(left_actions)
        .child(
            div()
                .flex_1()
                .min_w(px(16.0))
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        );

    // Center zone: horizontally scrollable open-file tab strip (NO topbar brand logo/title)
    // Native `overflow_x_scroll` (without axis restriction) scrolls horizontally on both vertical
    // mouse wheel and horizontal gestures, and triggers view redraw so edge fades stay in sync.
    let center_zone = if !props.tabs.is_empty() {
        let mut strip = div()
            .id("topbar-tabs-strip")
            .track_scroll(props.tab_scroll_handle)
            .flex()
            .items_center()
            .gap(px(4.0))
            .h_full()
            .overflow_x_scroll();

        for (idx, tab) in props.tabs.iter().cloned().enumerate() {
            let is_active = is_same_tab_path(Some(&tab.path), props.active_path);
            strip = strip.child(render_tab_item(
                idx,
                tab,
                is_active,
                tab_width,
                props.active_save_status,
                props.active_read_only,
                palette,
                props.on_select_tab.clone(),
                props.on_close_tab.clone(),
            ));
        }

        let fade_surface: Hsla = rgb(palette.bg_secondary).into();
        div()
            .relative()
            .min_w_0()
            .max_w(px(max_tabs_width))
            .h_full()
            .flex()
            .items_center()
            .child(strip)
            .child(horizontal_fade_overlay(
                props.tab_scroll_handle.clone(),
                fade_surface,
                28.0,
                px(0.0),
            ))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    // Flexible drag region between tabs and right controls
    let drag_region = div()
        .flex_1()
        .min_w(px(16.0))
        .h_full()
        .window_control_area(WindowControlArea::Drag);

    // Right actions: [conditional Format, Quick Notes, conditional Outline/Backlinks, Settings]
    let mut right_actions = div()
        .flex_shrink_0()
        .pr(px(4.0))
        .flex()
        .items_center()
        .gap(px(3.0));

    if props.can_format {
        let on_format = props.on_format;
        let label = if props.is_formatting {
            "Formatting…"
        } else {
            "Format"
        };
        right_actions = right_actions.child(
            div()
                .id("topbar-format-btn")
                .h(px(TOPBAR_ICON_BTN_SIZE))
                .px(px(8.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(palette.text_secondary))
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(rgb(palette.bg_hover))
                        .text_color(rgb(palette.text_primary))
                })
                .on_click(move |ev, win, cx| on_format(ev, win, cx))
                .child(label),
        );
    }

    right_actions = right_actions.child(topbar_icon_button(
        "topbar-quick-notes-btn",
        UiIcon::StickyNote,
        15.0,
        props.quick_notes_open,
        palette,
        props.on_open_quick_notes,
    ));

    right_actions = right_actions.child(topbar_icon_button(
        "topbar-outline-toggle",
        UiIcon::PanelRight,
        15.0,
        props.reference_panel_open,
        palette,
        props.on_toggle_reference_panel,
    ));

    right_actions = right_actions.child(topbar_icon_button(
        "topbar-settings-btn",
        UiIcon::Settings,
        15.0,
        props.settings_open,
        palette,
        props.on_open_settings,
    ));

    let separator = div()
        .flex_shrink_0()
        .w(px(1.0))
        .h(px(16.0))
        .ml(px(2.0))
        .mr(px(4.0))
        .bg(rgb(palette.border));

    let window_controls = div()
        .flex_shrink_0()
        .h_full()
        .flex()
        .items_center()
        .child(render_window_control_btn(
            "window-btn-minimize",
            UiIcon::WindowMinimize,
            WindowControlArea::Min,
            false,
            palette,
            props.on_minimize,
        ))
        .child(render_window_control_btn(
            "window-btn-maximize",
            if props.is_maximized {
                UiIcon::WindowRestore
            } else {
                UiIcon::WindowMaximize
            },
            WindowControlArea::Max,
            false,
            palette,
            props.on_toggle_maximize,
        ))
        .child(render_window_control_btn(
            "window-btn-close",
            UiIcon::Close,
            WindowControlArea::Close,
            true,
            palette,
            props.on_close_window,
        ));

    div()
        .id("window-titlebar")
        .w_full()
        .h(px(TITLEBAR_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .bg(rgb(palette.bg_secondary))
        .border_b_1()
        .border_color(rgb(palette.border))
        .text_color(rgb(palette.text_secondary))
        .child(left_zone)
        .child(center_zone)
        .child(drag_region)
        .child(right_actions)
        .child(separator)
        .child(window_controls)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_tab_width_to_100_280_with_160_default() {
        assert_eq!(clamp_tab_width(0.0), 160.0);
        assert_eq!(clamp_tab_width(-50.0), 160.0);
        assert_eq!(clamp_tab_width(f32::NAN), 160.0);
        assert_eq!(clamp_tab_width(80.0), 100.0);
        assert_eq!(clamp_tab_width(160.0), 160.0);
        assert_eq!(clamp_tab_width(220.0), 220.0);
        assert_eq!(clamp_tab_width(400.0), 280.0);
    }

    #[test]
    fn normalizes_paths_and_labels_across_windows_and_linux() {
        assert!(is_same_tab_path(
            Some(r"C:\Notes\Alpha.MD"),
            Some("c:/notes/alpha.md")
        ));
        assert!(!is_same_tab_path(Some("a.md"), None));
        assert_eq!(tab_label_for_path(r"C:\Notes\Daily.MD"), "Daily");
        assert_eq!(tab_label_for_path("/home/me/app.rs"), "app.rs");
        assert_eq!(tab_label_for_path(".md"), ".md");
    }

    #[test]
    fn tab_strip_deduplicates_and_picks_right_then_left_neighbor_on_close() {
        let mut store = TabStripState::default();
        store.ensure_tab("c1", "e1", r"C:\notes\a.md");
        store.ensure_tab("c1", "e2", r"C:\notes\b.md");
        store.ensure_tab("c1", "e3", r"C:\notes\c.md");
        // Updating existing normalized path updates metadata without duplicating.
        store.ensure_tab("c1", "e2-new", "c:/notes/B.md");
        assert_eq!(store.get_tabs(Some("c1")).len(), 3);
        assert_eq!(store.get_tabs(Some("c1"))[1].entry_id, "e2-new");

        // Middle tab picks right neighbor (c).
        assert_eq!(
            store
                .get_next_tab_after_close("c1", "c:/notes/b.md")
                .unwrap()
                .entry_id,
            "e3"
        );
        // Rightmost tab picks left neighbor (b).
        assert_eq!(
            store
                .get_next_tab_after_close("c1", "c:/notes/c.md")
                .unwrap()
                .entry_id,
            "e2-new"
        );
        // Synthetic active tab appended in display_tabs when missing from stored list.
        let displayed = store.display_tabs(Some("c1"), Some("c:/notes/d.md"));
        assert_eq!(displayed.len(), 4);
        assert_eq!(displayed[3].label, "d");

        store.remove_tab("c1", "c:/notes/a.md");
        store.remove_tab("c1", "c:/notes/b.md");
        assert!(
            store
                .get_next_tab_after_close("c1", "c:/notes/c.md")
                .is_none()
        );
    }

    #[test]
    fn can_format_document_path_matches_supported_code_formats() {
        assert!(can_format_document_path("config.json"));
        assert!(can_format_document_path("page.html"));
        assert!(can_format_document_path("page.htm"));
        assert!(!can_format_document_path("index.ts"));
        assert!(!can_format_document_path("style.css"));
        assert!(!can_format_document_path("note.md"));
        assert!(!can_format_document_path("readme.txt"));
    }

    #[test]
    fn topbar_tab_strip_fade_indicators_track_horizontal_overflow() {
        use crate::editor::hscroll::HorizontalFadeState;

        // Tabs fit within max_tabs_width -> no fades.
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 0.0),
            HorizontalFadeState::NONE
        );
        // Many open tabs overflowing right -> right fade only.
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 320.0),
            HorizontalFadeState {
                show_left: false,
                show_right: true
            }
        );
        // Scrolled midway across tab strip -> both left and right fades.
        assert_eq!(
            HorizontalFadeState::from_scroll(-160.0, 320.0),
            HorizontalFadeState {
                show_left: true,
                show_right: true
            }
        );
        // Scrolled to far right tab -> left fade only.
        assert_eq!(
            HorizontalFadeState::from_scroll(-320.0, 320.0),
            HorizontalFadeState {
                show_left: true,
                show_right: false
            }
        );
    }
}
