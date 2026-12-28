//! Island-layout `AppShell`, collapsed left-edge hover-reveal state machine (`65ms` open / `200ms` hide),
//! right `Outline` & `Backlinks` reference panel, and root `CollectivesShellView`.

use crate::actions::{
    CloseActiveTab, ContentSearch, FindInDocument, FormatDocument, NavigateBack, NavigateForward,
    NewNote, OpenQuickNotes, OpenSettings, QuickOpen, Quit, RefreshRender, ReplaceInDocument,
    SaveDocument, ToggleReferencePanel, ToggleSidebar,
};
use crate::shell::icons::{ShellPalette, UiIcon, mix_rgb, ui_icon};
use crate::shell::window_frame::{
    TabStripState, TopbarRenderProps, can_format_document_path, clamp_tab_width, is_same_tab_path,
    render_topbar, tab_label_for_path,
};
use crate::shell::workspace_home::{
    ActivityStatusState, ActivityTone, FolderRefReadinessBanner, OverviewNoteRow,
    SelectedEntryOverview, render_activity_status_pill, render_empty_workspace,
    render_folder_ref_readiness_notice, render_selected_entry_overview, render_startup_splash,
    render_workspace_home,
};
use crate::sidebar::collection_picker::{
    CollectionPickerCallbacks, derive_collection_export_target,
};
use crate::sidebar::file_tree::{
    FlattenTreeParams, FlattenedTreeRow, FolderRefChildReadiness, InlineTreeEdit, TreeCallbacks,
    TreeKeyAction, TreeRowKind, TreeTypeahead, display_file_name, display_folder_name,
    ensure_picked_markdown_files_exist, flatten_entries, flatten_matching_entries, handle_tree_key,
};
use crate::sidebar::sidebar_view::{
    SidebarActionError, SidebarRenderProps, clamp_sidebar_width, render_sidebar,
};
use crate::state::{AppStore, BackendRuntime};
use crate::types::{
    BacklinkItem, CollectionPreloadStatus, DocumentFileKind, EditorMode, ModalKind, NoticeBanner,
    NoticeSeverity, OutlineHeading, SaveStatusKind, StartupProgress, StartupStage, TabItem,
    ThemeTokens, is_html_preview_mode,
};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyElement, AppContext as _, BoxShadow, ClickEvent, Context, Decorations, Div, Entity,
    FocusHandle, Focusable, FontWeight, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, Task,
    UniformListScrollHandle, Window, div, point, prelude::FluentBuilder as _, px, rgb,
    transparent_black,
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use tauri_app_lib::application::services;
use tauri_app_lib::collection::model::{Collection, Entry};
use tauri_app_lib::fs_ops::FsEntry;

/// Edge sensor width (`14px`) matching `AppShell.tsx` / `AppShell.css`.
pub const HOVER_EDGE_WIDTH: f32 = 14.0;
/// Open debounce timer (`65ms`) matching `AppShell.tsx`.
pub const HOVER_REVEAL_DELAY: Duration = Duration::from_millis(65);
/// Retraction debounce timer (`200ms`) matching `AppShell.tsx`.
pub const HOVER_HIDE_DELAY: Duration = Duration::from_millis(200);
/// Right Outline/Backlinks island width (`260px`) matching `workspace-polish.css`.
pub const REFERENCE_PANEL_WIDTH: f32 = 260.0;
/// Smooth open/close and hover-reveal slide animation duration (`200ms`).
pub const SIDEBAR_ANIMATION_DURATION: Duration = Duration::from_millis(200);
/// Maximum headings extracted for the Outline tab (`Editor.tsx`).
pub const MAX_OUTLINE_HEADINGS: usize = 500;
/// Maximum backlinks shown in the Backlinks tab (`Editor.tsx`).
pub const MAX_BACKLINKS: usize = 100;
/// Maximum in-document `Ctrl+F` matches rendered in the Outline panel.
pub const MAX_DOCUMENT_SEARCH_MATCHES: usize = 500;
/// Visual attention pulse duration (`850ms`) when `Ctrl+P`, `Ctrl+F`, or `Ctrl+Shift+F` focuses a sidebar search bar.
pub const SEARCH_ATTENTION_DURATION: Duration = Duration::from_millis(850);

/// Single in-document match produced by the right sidebar `Ctrl+F` / `Ctrl+Shift+F` search bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSearchMatch {
    pub line: usize,
    pub column_utf16: usize,
    pub byte_range: std::ops::Range<usize>,
    pub snippet: String,
    pub match_range: std::ops::Range<usize>,
}

fn collect_document_matches(
    content: &str,
    query: &str,
    limit: Option<usize>,
) -> Vec<DocumentSearchMatch> {
    let needle = query.trim();
    if needle.is_empty() {
        return Vec::new();
    }
    let needle_chars: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    if needle_chars.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut line_start_byte = 0usize;
    for (line_idx, raw_segment) in content.split_inclusive('\n').enumerate() {
        if limit.is_some_and(|cap| matches.len() >= cap) {
            break;
        }
        let raw_line = raw_segment.trim_end_matches('\n').trim_end_matches('\r');
        let mut lower_chars: Vec<(usize, usize, char)> = Vec::new();
        for (b_idx, ch) in raw_line.char_indices() {
            let b_end = b_idx + ch.len_utf8();
            for lc in ch.to_lowercase() {
                lower_chars.push((b_idx, b_end, lc));
            }
        }
        if lower_chars.len() >= needle_chars.len() {
            let mut pos = 0usize;
            while pos + needle_chars.len() <= lower_chars.len() {
                if limit.is_some_and(|cap| matches.len() >= cap) {
                    break;
                }
                let matched = needle_chars
                    .iter()
                    .enumerate()
                    .all(|(k, &nc)| lower_chars[pos + k].2 == nc);
                if matched {
                    let start_byte = lower_chars[pos].0;
                    let end_byte = lower_chars[pos + needle_chars.len() - 1].1;
                    let column_utf16 = raw_line[..start_byte].encode_utf16().count();
                    let trimmed_start = raw_line.len() - raw_line.trim_start().len();
                    let snippet = raw_line.trim().to_string();
                    let m_start = start_byte.saturating_sub(trimmed_start).min(snippet.len());
                    let m_end = end_byte.saturating_sub(trimmed_start).min(snippet.len());
                    matches.push(DocumentSearchMatch {
                        line: line_idx + 1,
                        column_utf16,
                        byte_range: (line_start_byte + start_byte)..(line_start_byte + end_byte),
                        snippet,
                        match_range: m_start..m_end,
                    });
                    pos += needle_chars.len();
                } else {
                    pos += 1;
                }
            }
        }
        line_start_byte += raw_segment.len();
    }
    matches
}

/// Case-insensitive Unicode-safe in-document search (`Ctrl+F`) returning up to 500 matches.
pub fn search_in_document(content: &str, query: &str) -> Vec<DocumentSearchMatch> {
    collect_document_matches(content, query, Some(MAX_DOCUMENT_SEARCH_MATCHES))
}

/// Replace the single match at `match_index` (clamped to valid matches) in `content`.
/// Returns `Some((updated_content, cursor_byte_after_replacement))` or `None` when `query` is empty
/// or has no matches.
pub fn replace_document_match(
    content: &str,
    query: &str,
    replacement: &str,
    match_index: usize,
) -> Option<(String, usize)> {
    if query.trim().is_empty() {
        return None;
    }
    let matches = search_in_document(content, query);
    if matches.is_empty() {
        return None;
    }
    let idx = match_index.min(matches.len() - 1);
    let range = matches[idx].byte_range.clone();
    if range.start > range.end
        || range.end > content.len()
        || !content.is_char_boundary(range.start)
        || !content.is_char_boundary(range.end)
    {
        return None;
    }
    let mut updated =
        String::with_capacity(content.len() + replacement.len().saturating_sub(range.len()));
    updated.push_str(&content[..range.start]);
    updated.push_str(replacement);
    updated.push_str(&content[range.end..]);
    let cursor = range.start + replacement.len();
    Some((updated, cursor))
}

/// Replace all case-insensitive Unicode-safe occurrences of `query` in `content`.
/// Returns `Some((updated_content, replaced_count))` or `None` when `query` is empty or matches nothing.
pub fn replace_all_document_matches(
    content: &str,
    query: &str,
    replacement: &str,
) -> Option<(String, usize)> {
    if query.trim().is_empty() {
        return None;
    }
    let matches = collect_document_matches(content, query, None);
    if matches.is_empty() {
        return None;
    }
    let mut updated = String::with_capacity(content.len());
    let mut last_end = 0usize;
    let mut count = 0usize;
    for m in &matches {
        let range = &m.byte_range;
        if range.start < last_end
            || range.end > content.len()
            || !content.is_char_boundary(range.start)
            || !content.is_char_boundary(range.end)
        {
            continue;
        }
        updated.push_str(&content[last_end..range.start]);
        updated.push_str(replacement);
        last_end = range.end;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    updated.push_str(&content[last_end..]);
    Some((updated, count))
}

/// Smooth two-beat visual attention pulse curve in `[0.0, 1.0]` over normalized time `t`.
pub fn attention_pulse_intensity(t: f32) -> f32 {
    if !(0.0..1.0).contains(&t) {
        return 0.0;
    }
    if t < 0.35 {
        let p = t / 0.35;
        1.0 - 0.5 * ease_out_cubic(p)
    } else if t < 0.60 {
        let p = (t - 0.35) / 0.25;
        0.5 + 0.4 * ease_out_cubic(p)
    } else {
        let p = (t - 0.60) / 0.40;
        0.9 * (1.0 - ease_out_cubic(p))
    }
}

/// Lightweight 60fps attention-highlight pulse state with zero work once settled.
#[derive(Debug, Clone)]
pub struct SearchAttentionPulse {
    started_at: Option<Instant>,
    pub intensity: f32,
    pub duration: Duration,
}

impl Default for SearchAttentionPulse {
    fn default() -> Self {
        Self {
            started_at: None,
            intensity: 0.0,
            duration: SEARCH_ATTENTION_DURATION,
        }
    }
}

impl SearchAttentionPulse {
    pub fn trigger(&mut self, now: Instant) {
        self.started_at = Some(now);
        self.intensity = 1.0;
    }

    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(started_at) = self.started_at else {
            self.intensity = 0.0;
            return false;
        };
        let dur_secs = self.duration.as_secs_f32().max(0.001);
        let raw_t = now.saturating_duration_since(started_at).as_secs_f32() / dur_secs;
        if raw_t >= 1.0 {
            self.started_at = None;
            self.intensity = 0.0;
            false
        } else {
            self.intensity = attention_pulse_intensity(raw_t);
            true
        }
    }

    pub fn is_animating(&self) -> bool {
        self.started_at.is_some()
    }
}

/// Cubic ease-out interpolation curve `1 - (1 - t)^3`, clamped to `[0.0, 1.0]`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    let inv = 1.0 - clamped;
    1.0 - inv * inv * inv
}

/// Lightweight 60fps panel animation state machine with zero work when settled.
#[derive(Debug, Clone)]
pub struct PanelTransition {
    pub current: f32,
    pub from: f32,
    pub target: f32,
    pub started_at: Option<Instant>,
    pub duration: Duration,
}

impl PanelTransition {
    pub fn settled(open: bool) -> Self {
        let v = if open { 1.0 } else { 0.0 };
        Self {
            current: v,
            from: v,
            target: v,
            started_at: None,
            duration: SIDEBAR_ANIMATION_DURATION,
        }
    }

    /// Start animating toward `open` (`1.0`) or closed (`0.0`). Returns `true` if a new
    /// transition was started.
    pub fn set_target(&mut self, open: bool, now: Instant) -> bool {
        let next = if open { 1.0 } else { 0.0 };
        if (self.target - next).abs() < f32::EPSILON {
            return false;
        }
        self.from = self.current;
        self.target = next;
        self.started_at = Some(now);
        true
    }

    /// Advance the transition to `now`. Returns `true` while still animating, `false` once settled.
    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(started_at) = self.started_at else {
            return false;
        };
        let dur_secs = self.duration.as_secs_f32().max(0.001);
        let raw_t =
            (now.saturating_duration_since(started_at).as_secs_f32() / dur_secs).clamp(0.0, 1.0);
        let eased = ease_out_cubic(raw_t);
        self.current = self.from + (self.target - self.from) * eased;
        if raw_t >= 1.0 {
            self.current = self.target;
            self.started_at = None;
            false
        } else {
            true
        }
    }

    pub fn is_animating(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn is_visible(&self) -> bool {
        self.current > 0.005 || self.target > 0.5
    }
}

/// Compute the island outer padding / gap (`12px`, or `8px` when viewport ≤ `900px`).
pub fn island_gap_for_viewport(viewport_width: f32) -> f32 {
    if viewport_width <= 900.0 { 8.0 } else { 12.0 }
}

/// Active tab inside the right-hand reference panel (`Outline` / `Backlinks`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReferencePanelTab {
    #[default]
    Outline,
    Backlinks,
}

/// Pure state machine for collapsed left-sidebar hover-reveal & auto-retraction.
#[derive(Debug, Clone, Default)]
pub struct HoverRevealState {
    pub sidebar_collapsed: bool,
    pub hover_enabled: bool,
    pub peeking: bool,
    pub reveal_generation: u64,
    pub hide_generation: u64,
    pub last_pointer_x: f32,
    pub last_pointer_y: f32,
    pub menu_open: bool,
    pub modal_open: bool,
    pub sidebar_input_focused: bool,
    pub sidebar_keyboard_nav: bool,
}

impl HoverRevealState {
    pub fn new(sidebar_collapsed: bool, hover_enabled: bool) -> Self {
        Self {
            sidebar_collapsed,
            hover_enabled,
            last_pointer_x: f32::INFINITY,
            last_pointer_y: f32::INFINITY,
            ..Self::default()
        }
    }

    pub fn enabled(&self) -> bool {
        self.sidebar_collapsed && self.hover_enabled
    }

    pub fn is_near_edge(&self, x: f32, y: f32, viewport_height: f32) -> bool {
        (0.0..=HOVER_EDGE_WIDTH).contains(&x) && (0.0..=viewport_height).contains(&y)
    }

    pub fn is_inside_sidebar(
        &self,
        x: f32,
        y: f32,
        sidebar_right: f32,
        sidebar_top: f32,
        sidebar_bottom: f32,
    ) -> bool {
        x >= 0.0 && x <= sidebar_right + 18.0 && y >= sidebar_top - 8.0 && y <= sidebar_bottom + 8.0
    }

    pub fn is_suppressed(&self) -> bool {
        self.menu_open || self.modal_open || self.sidebar_input_focused || self.sidebar_keyboard_nav
    }

    /// Process a pointer move; returns `Some(true)` to schedule reveal (`65ms`),
    /// `Some(false)` to schedule hide (`200ms`), or `None` for no timer change.
    pub fn on_pointer_move(
        &mut self,
        x: f32,
        y: f32,
        viewport_height: f32,
        sidebar_right: f32,
        sidebar_top: f32,
        sidebar_bottom: f32,
    ) -> Option<bool> {
        self.last_pointer_x = x;
        self.last_pointer_y = y;
        if !self.enabled() {
            return None;
        }
        if self.is_near_edge(x, y, viewport_height) {
            self.hide_generation = self.hide_generation.wrapping_add(1);
            if !self.peeking {
                self.reveal_generation = self.reveal_generation.wrapping_add(1);
                return Some(true);
            }
            None
        } else {
            self.reveal_generation = self.reveal_generation.wrapping_add(1);
            if self.peeking {
                if self.is_inside_sidebar(x, y, sidebar_right, sidebar_top, sidebar_bottom) {
                    self.hide_generation = self.hide_generation.wrapping_add(1);
                    None
                } else {
                    self.hide_generation = self.hide_generation.wrapping_add(1);
                    Some(false)
                }
            } else {
                None
            }
        }
    }

    pub fn complete_reveal(&mut self, generation: u64, viewport_height: f32) -> bool {
        if generation != self.reveal_generation || !self.enabled() {
            return false;
        }
        if self.is_near_edge(self.last_pointer_x, self.last_pointer_y, viewport_height) {
            self.peeking = true;
            return true;
        }
        false
    }

    pub fn complete_hide(
        &mut self,
        generation: u64,
        viewport_height: f32,
        sidebar_right: f32,
        sidebar_top: f32,
        sidebar_bottom: f32,
    ) -> bool {
        if generation != self.hide_generation || !self.peeking {
            return false;
        }
        if self.is_near_edge(self.last_pointer_x, self.last_pointer_y, viewport_height)
            || self.is_inside_sidebar(
                self.last_pointer_x,
                self.last_pointer_y,
                sidebar_right,
                sidebar_top,
                sidebar_bottom,
            )
            || self.is_suppressed()
        {
            return false;
        }
        self.peeking = false;
        true
    }

    pub fn force_hide(&mut self) {
        self.reveal_generation = self.reveal_generation.wrapping_add(1);
        self.hide_generation = self.hide_generation.wrapping_add(1);
        self.peeking = false;
        self.sidebar_keyboard_nav = false;
    }

    pub fn sync_collapsed(&mut self, collapsed: bool, hover_enabled: bool) {
        self.sidebar_collapsed = collapsed;
        self.hover_enabled = hover_enabled;
        if !collapsed || !hover_enabled {
            self.force_hide();
        }
    }
}

/// Generate a heading slug for outline navigation.
pub fn heading_slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_dash = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            out.push_str(&ch.to_lowercase().to_string());
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Extract ATX (`#..######`) and Setext (`===` / `---`) headings from Markdown content (max `500`).
pub fn extract_outline_headings(content: &str) -> Vec<OutlineHeading> {
    let mut headings = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let mut in_fence = false;
    let mut fence_marker = '\0';
    let mut i = 0;

    while i < lines.len() && headings.len() < MAX_OUTLINE_HEADINGS {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = trimmed.chars().next().unwrap_or('`');
            if !in_fence {
                in_fence = true;
                fence_marker = marker;
            } else if marker == fence_marker {
                in_fence = false;
            }
            i += 1;
            continue;
        }
        if in_fence {
            i += 1;
            continue;
        }

        // ATX heading
        let hash_count = trimmed.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hash_count) {
            let rest = &trimmed[hash_count..];
            if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
                let text = rest.trim().trim_end_matches('#').trim();
                if !text.is_empty() {
                    headings.push(OutlineHeading {
                        level: hash_count as u8,
                        text: text.to_string(),
                        line: i + 1,
                        slug: heading_slug(text),
                    });
                    i += 1;
                    continue;
                }
            }
        }

        // Setext heading
        if i + 1 < lines.len() && !trimmed.is_empty() {
            let next_trimmed = lines[i + 1].trim();
            if next_trimmed.len() >= 2 && next_trimmed.bytes().all(|b| b == b'=') {
                headings.push(OutlineHeading {
                    level: 1,
                    text: trimmed.to_string(),
                    line: i + 1,
                    slug: heading_slug(trimmed),
                });
                i += 2;
                continue;
            } else if next_trimmed.len() >= 2 && next_trimmed.bytes().all(|b| b == b'-') {
                headings.push(OutlineHeading {
                    level: 2,
                    text: trimmed.to_string(),
                    line: i + 1,
                    slug: heading_slug(trimmed),
                });
                i += 2;
                continue;
            }
        }

        i += 1;
    }

    headings
}

/// Filter out self-links from backlinks (case-insensitive slash-normalized) and clamp to `100`.
pub fn filter_backlinks(items: Vec<BacklinkItem>, current_path: Option<&str>) -> Vec<BacklinkItem> {
    let current_norm = current_path.map(|p| p.replace('\\', "/").to_ascii_lowercase());
    items
        .into_iter()
        .filter(|item| {
            current_norm
                .as_deref()
                .is_none_or(|cur| item.path.replace('\\', "/").to_ascii_lowercase() != cur)
        })
        .take(MAX_BACKLINKS)
        .collect()
}

/// Search & Replace controls state and callbacks for the right-hand reference panel.
pub struct ReferencePanelSearchProps<'a> {
    pub doc_search_input: Option<&'a Entity<InputState>>,
    pub doc_search_query: &'a str,
    pub doc_search_matches: &'a [DocumentSearchMatch],
    pub doc_search_active_index: usize,
    pub doc_search_attention: f32,
    pub doc_replace_open: bool,
    pub doc_replace_input: Option<&'a Entity<InputState>>,
    pub doc_replace_query: &'a str,
    pub doc_replace_status: Option<&'a str>,
    pub can_replace: bool,
    pub is_read_only: bool,
    pub on_toggle_replace: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_clear_doc_search: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_clear_doc_replace: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_prev_search_match: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_next_search_match: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_replace_current: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_replace_all: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    pub on_jump_search_match:
        Rc<dyn Fn(usize, DocumentSearchMatch, &mut Window, &mut gpui_kit::App)>,
}

/// Render the collapsible & dynamic hover-reveal right-hand `Outline` / `Backlinks` + `Ctrl+F` / `Ctrl+Shift+F` panel island.
#[allow(clippy::too_many_arguments)]
pub fn render_reference_panel(
    active_tab: ReferencePanelTab,
    headings: &[OutlineHeading],
    backlinks: &[BacklinkItem],
    backlinks_loading: bool,
    backlinks_error: Option<&str>,
    search: ReferencePanelSearchProps<'_>,
    overlay: bool,
    palette: ShellPalette,
    on_select_tab: Rc<dyn Fn(ReferencePanelTab, &mut Window, &mut gpui_kit::App)>,
    on_jump_heading: Rc<dyn Fn(OutlineHeading, &mut Window, &mut gpui_kit::App)>,
    on_refresh_backlinks: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>,
    on_open_backlink: Rc<dyn Fn(BacklinkItem, &mut Window, &mut gpui_kit::App)>,
) -> AnyElement {
    let panel_width = if overlay {
        280.0
    } else {
        REFERENCE_PANEL_WIDTH
    };

    let doc_search_query = search.doc_search_query;
    let doc_search_matches = search.doc_search_matches;
    let doc_search_active_index = search.doc_search_active_index;
    let search_has_text = !doc_search_query.is_empty();
    let search_active = !doc_search_query.trim().is_empty();
    let attention = search.doc_search_attention.clamp(0.0, 1.0);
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

    let search_input_el: AnyElement = if let Some(input_entity) = search.doc_search_input {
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
            .child("Search in file…")
            .into_any_element()
    };

    let mut search_box = div()
        .id("reference-doc-search-box")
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
        .gap(px(4.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(ui_icon(UiIcon::Search, 13.0, search_icon_color))
        .child(div().flex_1().min_w_0().child(search_input_el));

    if search_active {
        let count_label = if doc_search_matches.is_empty() {
            "0".to_string()
        } else {
            let cur = doc_search_active_index.min(doc_search_matches.len().saturating_sub(1)) + 1;
            format!("{cur}/{}", doc_search_matches.len())
        };
        search_box = search_box.child(
            div()
                .flex_shrink_0()
                .text_size(px(10.5))
                .text_color(rgb(palette.text_muted))
                .child(SharedString::from(count_label)),
        );
    }

    if search_has_text {
        let on_clear = search.on_clear_doc_search.clone();
        search_box = search_box.child(
            div()
                .id("reference-doc-search-clear")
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
                    on_clear(ev, win, cx);
                })
                .child(ui_icon(UiIcon::Close, 11.0, palette.text_muted)),
        );
    }

    let on_toggle_replace = search.on_toggle_replace.clone();
    let toggle_replace_btn = div()
        .id("reference-toggle-replace-btn")
        .w(px(22.0))
        .h(px(26.0))
        .flex_shrink_0()
        .rounded(px(5.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(search.doc_replace_open, |el| {
            el.bg(rgb(palette.accent_subtle_bg))
        })
        .hover(move |s| s.bg(rgb(palette.bg_hover)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |ev, win, cx| {
            cx.stop_propagation();
            on_toggle_replace(ev, win, cx);
        })
        .child(ui_icon(
            if search.doc_replace_open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            12.0,
            if search.doc_replace_open {
                palette.accent
            } else {
                palette.text_muted
            },
        ));

    let mut header = div()
        .id("reference-panel-top-bar")
        .w_full()
        .flex_shrink_0()
        .px(px(8.0))
        .py(px(6.0))
        .border_b_1()
        .border_color(rgb(palette.border))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .h(px(28.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(toggle_replace_btn)
                .child(search_box),
        );

    let has_matches = !doc_search_matches.is_empty();

    if search.doc_replace_open {
        let replace_has_text = !search.doc_replace_query.is_empty();
        let replace_input_el: AnyElement = if let Some(input_entity) = search.doc_replace_input {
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
                .child("Replace with…")
                .into_any_element()
        };

        let mut replace_box = div()
            .id("reference-doc-replace-box")
            .w_full()
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(7.0))
            .border_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.bg_primary))
            .flex()
            .items_center()
            .gap(px(5.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(ui_icon(UiIcon::Edit, 12.0, palette.text_muted))
            .child(div().flex_1().min_w_0().child(replace_input_el));

        if replace_has_text {
            let on_clear_rep = search.on_clear_doc_replace.clone();
            replace_box = replace_box.child(
                div()
                    .id("reference-doc-replace-clear")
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
                        on_clear_rep(ev, win, cx);
                    })
                    .child(ui_icon(UiIcon::Close, 11.0, palette.text_muted)),
            );
        }

        let can_step = has_matches;
        let can_apply_replace = search.can_replace && has_matches && !search.is_read_only;
        let on_prev = search.on_prev_search_match.clone();
        let on_next = search.on_next_search_match.clone();
        let on_rep_cur = search.on_replace_current.clone();
        let on_rep_all = search.on_replace_all.clone();

        let nav_btn =
            |id: &'static str,
             icon: UiIcon,
             enabled: bool,
             cb: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>| {
                let fg = if enabled {
                    palette.text_secondary
                } else {
                    palette.text_muted
                };
                div()
                    .id(id)
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .bg(rgb(palette.bg_primary))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!enabled, |el| el.opacity(0.45))
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .hover(move |s| s.bg(rgb(palette.bg_hover)))
                            .on_click(move |ev, win, cx| {
                                cx.stop_propagation();
                                cb(ev, win, cx);
                            })
                    })
                    .child(ui_icon(icon, 12.0, fg))
            };

        let action_btn =
            |id: &'static str,
             label: &'static str,
             primary: bool,
             enabled: bool,
             cb: Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui_kit::App)>| {
                let mut el = div()
                    .id(id)
                    .flex_1()
                    .h(px(24.0))
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap();
                if primary {
                    el = el
                        .bg(rgb(palette.accent))
                        .text_color(rgb(palette.on_accent));
                } else {
                    el = el
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_primary))
                        .text_color(rgb(palette.text_primary));
                }
                if enabled {
                    el = el
                        .cursor_pointer()
                        .hover(move |s| {
                            if primary {
                                s.bg(rgb(palette.accent_hover))
                            } else {
                                s.bg(rgb(palette.bg_hover))
                            }
                        })
                        .on_click(move |ev, win, cx| {
                            cx.stop_propagation();
                            cb(ev, win, cx);
                        });
                } else {
                    el = el.opacity(0.45);
                }
                el.child(label)
            };

        header = header.child(replace_box).child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(nav_btn(
                    "reference-search-prev",
                    UiIcon::ChevronLeft,
                    can_step,
                    on_prev,
                ))
                .child(nav_btn(
                    "reference-search-next",
                    UiIcon::ChevronRight,
                    can_step,
                    on_next,
                ))
                .child(action_btn(
                    "reference-replace-one",
                    "Replace",
                    true,
                    can_apply_replace,
                    on_rep_cur,
                ))
                .child(action_btn(
                    "reference-replace-all",
                    "Replace All",
                    false,
                    can_apply_replace,
                    on_rep_all,
                )),
        );

        if search.is_read_only {
            header = header.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(palette.warning))
                    .child("Read-only file: replace is disabled."),
            );
        } else if let Some(status) = search.doc_replace_status {
            header = header.child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(palette.text_muted))
                    .child(SharedString::from(status.to_string())),
            );
        }
    } else if search_active && has_matches {
        let on_prev = search.on_prev_search_match.clone();
        let on_next = search.on_next_search_match.clone();
        header = header.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .child(
                    div()
                        .id("reference-find-prev")
                        .px(px(6.0))
                        .h(px(22.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_primary))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_secondary))
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(rgb(palette.bg_hover))
                                .text_color(rgb(palette.text_primary))
                        })
                        .on_click(move |ev, win, cx| {
                            cx.stop_propagation();
                            on_prev(ev, win, cx);
                        })
                        .child(ui_icon(UiIcon::ChevronLeft, 11.0, palette.text_secondary))
                        .child("Prev"),
                )
                .child(
                    div()
                        .id("reference-find-next")
                        .px(px(6.0))
                        .h(px(22.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_primary))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_secondary))
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(rgb(palette.bg_hover))
                                .text_color(rgb(palette.text_primary))
                        })
                        .on_click(move |ev, win, cx| {
                            cx.stop_propagation();
                            on_next(ev, win, cx);
                        })
                        .child("Next")
                        .child(ui_icon(UiIcon::ChevronRight, 11.0, palette.text_secondary)),
                ),
        );
    }

    let on_jump_search_match = search.on_jump_search_match;

    let tab_btn = |id: &'static str, tab: ReferencePanelTab, label: &'static str| {
        let is_active = active_tab == tab;
        let cb = on_select_tab.clone();
        div()
            .id(id)
            .flex_1()
            .min_h(px(30.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .cursor_pointer()
            .when(is_active, |el| {
                el.bg(rgb(palette.bg_secondary))
                    .text_color(rgb(palette.text_primary))
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!is_active, |el| {
                el.text_color(rgb(palette.text_secondary))
                    .hover(move |s| s.text_color(rgb(palette.text_primary)))
            })
            .on_click(move |_ev, win, cx| cb(tab, win, cx))
            .child(label)
    };

    let tabs = div()
        .mx(px(12.0))
        .mt(px(10.0))
        .p(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(palette.border))
        .bg(rgb(palette.bg_primary))
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(tab_btn(
            "reference-tab-outline",
            ReferencePanelTab::Outline,
            "Outline",
        ))
        .child(tab_btn(
            "reference-tab-backlinks",
            ReferencePanelTab::Backlinks,
            "Backlinks",
        ));

    let body = match active_tab {
        ReferencePanelTab::Outline => {
            let mut list = div()
                .id("reference-outline-list")
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(3.0));
            if search_active {
                if doc_search_matches.is_empty() {
                    let q = doc_search_query.trim().to_string();
                    list = list.child(
                        div()
                            .p(px(8.0))
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_muted))
                            .child(SharedString::from(format!("No matches for “{q}”."))),
                    );
                } else {
                    let active_ix =
                        doc_search_active_index.min(doc_search_matches.len().saturating_sub(1));
                    for (idx, m) in doc_search_matches.iter().enumerate() {
                        let is_selected = idx == active_ix;
                        let m_clone = m.clone();
                        let on_jump = on_jump_search_match.clone();
                        let snippet = &m.snippet;
                        let start = m.match_range.start.min(snippet.len());
                        let end = m.match_range.end.min(snippet.len()).max(start);
                        let (before, matched, after) = if snippet.is_char_boundary(start)
                            && snippet.is_char_boundary(end)
                            && start < end
                        {
                            (
                                snippet[..start].to_string(),
                                snippet[start..end].to_string(),
                                snippet[end..].to_string(),
                            )
                        } else {
                            (snippet.clone(), String::new(), String::new())
                        };
                        let mut row = div()
                            .id(SharedString::from(format!("doc-search-match-{idx}")))
                            .w_full()
                            .min_h(px(32.0))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .text_color(rgb(palette.text_secondary))
                            .hover(move |s| {
                                s.bg(rgb(palette.bg_hover))
                                    .text_color(rgb(palette.text_primary))
                            })
                            .on_click(move |_ev, win, cx| {
                                on_jump(idx, m_clone.clone(), win, cx);
                            });
                        if is_selected {
                            row = row
                                .bg(rgb(palette.accent_subtle_bg))
                                .text_color(rgb(palette.text_primary));
                        }
                        let mut text_el = div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .flex()
                            .items_center();
                        if !before.is_empty() {
                            text_el = text_el.child(SharedString::from(before));
                        }
                        if !matched.is_empty() {
                            text_el = text_el.child(
                                div()
                                    .px(px(2.0))
                                    .rounded(px(3.0))
                                    .bg(rgb(palette.accent_pill_bg))
                                    .text_color(rgb(palette.accent))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(SharedString::from(matched)),
                            );
                        }
                        if !after.is_empty() {
                            text_el = text_el.child(SharedString::from(after));
                        }
                        list = list.child(
                            row.child(text_el).child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.text_muted))
                                    .child(SharedString::from(m.line.to_string())),
                            ),
                        );
                    }
                }
            } else if headings.is_empty() {
                list = list.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_muted))
                        .child("No headings in this note yet."),
                );
            } else {
                for (idx, h) in headings.iter().enumerate() {
                    let indent = 6.0 + (h.level.saturating_sub(1) as f32) * 10.0;
                    let h_clone = h.clone();
                    let on_jump = on_jump_heading.clone();
                    list = list.child(
                        div()
                            .id(SharedString::from(format!("outline-item-{idx}")))
                            .w_full()
                            .min_h(px(36.0))
                            .pl(px(indent))
                            .pr(px(6.0))
                            .py(px(8.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .text_color(rgb(palette.text_secondary))
                            .hover(move |s| {
                                s.bg(rgb(palette.bg_hover))
                                    .text_color(rgb(palette.text_primary))
                            })
                            .on_click(move |_ev, win, cx| on_jump(h_clone.clone(), win, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.0))
                                    .child(SharedString::from(h.text.clone())),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .text_color(rgb(palette.text_muted))
                                    .child(SharedString::from(h.line.to_string())),
                            ),
                    );
                }
            }
            list.into_any_element()
        }
        ReferencePanelTab::Backlinks => {
            let mut list = div()
                .id("reference-backlinks-list")
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .id("reference-backlinks-refresh")
                        .self_start()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .bg(rgb(palette.bg_primary))
                        .text_size(px(11.0))
                        .text_color(rgb(palette.text_secondary))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.bg_hover)))
                        .on_click(move |ev, win, cx| on_refresh_backlinks(ev, win, cx))
                        .child(if backlinks_loading {
                            "Searching…"
                        } else {
                            "Refresh backlinks"
                        }),
                );

            if backlinks_loading {
                list = list.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_muted))
                        .child("Searching this collection in the background…"),
                );
            }
            if let Some(err) = backlinks_error {
                list = list.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.danger))
                        .child(SharedString::from(err.to_string())),
                );
            }
            if !backlinks_loading && backlinks_error.is_none() && backlinks.is_empty() {
                list = list.child(
                    div()
                        .p(px(8.0))
                        .text_size(px(12.0))
                        .text_color(rgb(palette.text_muted))
                        .child("No backlinks found."),
                );
            }
            for (idx, item) in backlinks.iter().enumerate() {
                let item_clone = item.clone();
                let on_open = on_open_backlink.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("backlink-item-{idx}")))
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(rgb(palette.border))
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(palette.bg_hover)))
                        .on_click(move |_ev, win, cx| on_open(item_clone.clone(), win, cx))
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(palette.text_primary))
                                .child(SharedString::from(item.display_name.clone())),
                        )
                        .child(
                            div()
                                .w_full()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(12.0))
                                .text_color(rgb(palette.text_muted))
                                .child(SharedString::from(item.path.clone())),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_size(px(12.0))
                                .text_color(rgb(palette.text_secondary))
                                .child(SharedString::from(item.snippet.clone())),
                        ),
                );
            }
            list.into_any_element()
        }
    };

    div()
        .id("editor-reference-panel")
        .w(px(panel_width))
        .h_full()
        .flex_shrink_0()
        .rounded(px(8.0))
        .border_1()
        .border_color(rgb(palette.island_surface_edge))
        .bg(rgb(palette.bg_secondary))
        .overflow_hidden()
        .flex()
        .flex_col()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(header)
        .child(tabs)
        .child(body)
        .into_any_element()
}

/// Optional integration callbacks enabling sibling modules (`editor/`, `dialogs/`, `theme/`, `quick_notes/`)
/// to attach cleanly without changing `CollectivesShellView::new(runtime)`.
#[derive(Default)]
pub struct ShellCallbacks {
    pub on_new_note: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_quick_open: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_content_search: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_open_settings: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_open_quick_notes: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_new_collection: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_import_folder: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_import_zip: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_export_zip: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_delete_collection: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_rename_collection: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_relink_collection: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_switch_collection: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_close_collection: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_open_file_path: Option<Rc<dyn Fn(String, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_close_tab: Option<Rc<dyn Fn(TabItem, &mut Window, &mut gpui_kit::App)>>,
    pub on_navigate_back: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_navigate_forward: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_save_document: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_request_close_window: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_refresh_render: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_format_document: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_jump_heading: Option<Rc<dyn Fn(OutlineHeading, &mut Window, &mut gpui_kit::App)>>,
    pub on_jump_search_match: Option<Rc<dyn Fn(usize, usize, &mut Window, &mut gpui_kit::App)>>,
    pub on_replace_document_content:
        Option<Rc<dyn Fn(String, usize, &mut Window, &mut gpui_kit::App)>>,
    pub on_open_backlink: Option<Rc<dyn Fn(BacklinkItem, &mut Window, &mut gpui_kit::App)>>,
    pub on_review_recovery: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_review_move_prompt: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_add_files: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_add_folder: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_move_entry: Option<Rc<dyn Fn(String, String, bool, &mut Window, &mut gpui_kit::App)>>,
    pub on_remove_entry: Option<Rc<dyn Fn(String, &mut Window, &mut gpui_kit::App)>>,
    pub on_rename_file: Option<Rc<dyn Fn(Option<String>, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_delete_file: Option<Rc<dyn Fn(Option<String>, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_delete_group: Option<Rc<dyn Fn(String, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_relink_entry: Option<Rc<dyn Fn(String, bool, &mut Window, &mut gpui_kit::App)>>,
    pub on_toggle_folder_ref: Option<Rc<dyn Fn(String, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_retry_folder_ref_child:
        Option<Rc<dyn Fn(String, String, &mut Window, &mut gpui_kit::App)>>,
    pub on_collections_mutated: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub on_toggle_sidebar: Option<Rc<dyn Fn(bool, &mut Window, &mut gpui_kit::App)>>,
    pub on_dismiss_notice: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>>,
    pub render_editor_slot: Option<Rc<dyn Fn(&mut Window, &mut gpui_kit::App) -> AnyElement>>,
}

/// Root GPUI workspace shell view.
pub struct CollectivesShellView {
    pub runtime: BackendRuntime,
    focus_handle: Option<FocusHandle>,
    tree_focus_handle: Option<FocusHandle>,
    theme_tokens: ThemeTokens,
    startup_progress: StartupProgress,
    preload_status: CollectionPreloadStatus,
    collections: Vec<Collection>,
    active_collection_id: Option<String>,
    selected_entry_id: Option<String>,
    open_file_path: Option<String>,
    open_file_kind: Option<DocumentFileKind>,
    editor_mode: EditorMode,
    active_save_status: SaveStatusKind,
    active_read_only: bool,
    is_formatting: bool,
    tabs: TabStripState,
    tab_scroll_handle: ScrollHandle,
    tree_scroll_handle: UniformListScrollHandle,
    expanded_ids: HashSet<String>,
    broken_ids: HashSet<String>,
    folder_ref_children: HashMap<String, Vec<FsEntry>>,
    loading_folder_ids: HashSet<String>,
    folder_ref_readiness: HashMap<String, FolderRefChildReadiness>,
    active_folder_ref_banner: Option<FolderRefReadinessBanner>,
    active_folder_ref_retry_target: Option<(String, String)>,
    focused_row_id: Option<String>,
    typeahead: TreeTypeahead,
    sidebar_open: bool,
    sidebar_width: f32,
    sidebar_resizing: bool,
    resize_drag_start_x: f32,
    resize_drag_start_width: f32,
    hover_reveal: HoverRevealState,
    right_hover_reveal: HoverRevealState,
    docked_sidebar_anim: PanelTransition,
    peek_sidebar_anim: PanelTransition,
    reference_panel_anim: PanelTransition,
    peek_reference_anim: PanelTransition,
    left_search_attention: SearchAttentionPulse,
    right_search_attention: SearchAttentionPulse,
    animation_task: Option<Task<()>>,
    collection_picker_open: bool,
    settings_open: bool,
    quick_notes_open: bool,
    inline_edit: Option<InlineTreeEdit>,
    inline_edit_input: Option<Entity<InputState>>,
    _inline_edit_sub: Option<Subscription>,
    file_search_input: Option<Entity<InputState>>,
    file_search_query: String,
    _file_search_sub: Option<Subscription>,
    doc_search_input: Option<Entity<InputState>>,
    doc_search_query: String,
    doc_search_matches: Vec<DocumentSearchMatch>,
    doc_search_active_index: usize,
    doc_replace_input: Option<Entity<InputState>>,
    doc_replace_query: String,
    doc_replace_open: bool,
    doc_replace_status: Option<String>,
    active_document_content: String,
    _doc_search_sub: Option<Subscription>,
    _doc_replace_sub: Option<Subscription>,
    sidebar_error: Option<SidebarActionError>,
    recovery_draft_count: usize,
    show_move_reminder: bool,
    reference_panel_open: bool,
    reference_tab: ReferencePanelTab,
    outline_headings: Vec<OutlineHeading>,
    backlinks: Vec<BacklinkItem>,
    backlinks_loading: bool,
    backlinks_error: Option<String>,
    notice: Option<NoticeBanner>,
    callbacks: ShellCallbacks,
}

impl Focusable for CollectivesShellView {
    fn focus_handle(&self, cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle
            .clone()
            .unwrap_or_else(|| cx.focus_handle())
    }
}

impl CollectivesShellView {
    /// Construct the root shell view using the initialized pure-Rust `BackendRuntime`.
    /// Preserves the exact signature called from `src/main.rs`.
    pub fn new(runtime: BackendRuntime) -> Self {
        let ui_state = runtime.ui_state_store.load_ui_state();
        let collections = services::get_collections(&runtime.services).unwrap_or_default();
        let active_collection_id = ui_state
            .last_active_collection_id
            .filter(|id| collections.iter().any(|c| c.id == *id))
            .or_else(|| collections.first().map(|c| c.id.clone()));
        let sidebar_width = clamp_sidebar_width(ui_state.sidebar_width);
        let settings = services::load_settings(&runtime.services);
        let theme_tokens = ThemeTokens {
            is_dark: !matches!(settings.theme.as_str(), "light"),
            tab_width: settings
                .tab_width
                .map(clamp_tab_width)
                .unwrap_or_else(|| ThemeTokens::default().tab_width),
            ..ThemeTokens::default()
        };
        let (left_hover_enabled, right_hover_enabled) = settings.effective_sidebar_hover_reveal();

        Self {
            runtime,
            focus_handle: None,
            tree_focus_handle: None,
            theme_tokens,
            startup_progress: StartupProgress::ready(),
            preload_status: CollectionPreloadStatus::default(),
            collections,
            active_collection_id,
            selected_entry_id: ui_state.last_selected_entry_id,
            open_file_path: None,
            open_file_kind: None,
            editor_mode: EditorMode::default(),
            active_save_status: SaveStatusKind::Saved,
            active_read_only: false,
            is_formatting: false,
            tabs: TabStripState::default(),
            tab_scroll_handle: ScrollHandle::new(),
            tree_scroll_handle: UniformListScrollHandle::new(),
            expanded_ids: HashSet::new(),
            broken_ids: HashSet::new(),
            folder_ref_children: HashMap::new(),
            loading_folder_ids: HashSet::new(),
            folder_ref_readiness: HashMap::new(),
            active_folder_ref_banner: None,
            active_folder_ref_retry_target: None,
            focused_row_id: None,
            typeahead: TreeTypeahead::default(),
            sidebar_open: true,
            sidebar_width,
            sidebar_resizing: false,
            resize_drag_start_x: 0.0,
            resize_drag_start_width: sidebar_width,
            hover_reveal: HoverRevealState::new(false, left_hover_enabled),
            right_hover_reveal: HoverRevealState::new(true, right_hover_enabled),
            docked_sidebar_anim: PanelTransition::settled(true),
            peek_sidebar_anim: PanelTransition::settled(false),
            reference_panel_anim: PanelTransition::settled(false),
            peek_reference_anim: PanelTransition::settled(false),
            left_search_attention: SearchAttentionPulse::default(),
            right_search_attention: SearchAttentionPulse::default(),
            animation_task: None,
            collection_picker_open: false,
            settings_open: false,
            quick_notes_open: false,
            inline_edit: None,
            inline_edit_input: None,
            _inline_edit_sub: None,
            file_search_input: None,
            file_search_query: String::new(),
            _file_search_sub: None,
            doc_search_input: None,
            doc_search_query: String::new(),
            doc_search_matches: Vec::new(),
            doc_search_active_index: 0,
            doc_replace_input: None,
            doc_replace_query: String::new(),
            doc_replace_open: false,
            doc_replace_status: None,
            active_document_content: String::new(),
            _doc_search_sub: None,
            _doc_replace_sub: None,
            sidebar_error: None,
            recovery_draft_count: 0,
            show_move_reminder: false,
            reference_panel_open: false,
            reference_tab: ReferencePanelTab::Outline,
            outline_headings: Vec::new(),
            backlinks: Vec::new(),
            backlinks_loading: false,
            backlinks_error: None,
            notice: None,
            callbacks: ShellCallbacks::default(),
        }
    }

    /// Construct with pre-allocated GPUI `FocusHandle`s for shell and sidebar tree.
    pub fn new_with_cx(runtime: BackendRuntime, cx: &mut Context<Self>) -> Self {
        let mut view = Self::new(runtime);
        view.focus_handle = Some(cx.focus_handle());
        view.tree_focus_handle = Some(cx.focus_handle());
        view
    }

    fn reveal_active_tab(&self) {
        let displayed = self.tabs.display_tabs(
            self.active_collection_id.as_deref(),
            self.open_file_path.as_deref(),
        );
        if let Some(idx) = displayed
            .iter()
            .position(|tab| is_same_tab_path(Some(&tab.path), self.open_file_path.as_deref()))
        {
            self.tab_scroll_handle.scroll_to_item(idx);
        }
    }

    fn ensure_search_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_search_input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search Files…"));
            let sub = cx.subscribe_in(
                &input,
                window,
                |this, state, event: &InputEvent, win, cx| match event {
                    InputEvent::Change => {
                        let val = state.read(cx).value().to_string();
                        if this.file_search_query != val {
                            this.file_search_query = val;
                            cx.notify();
                        }
                    }
                    InputEvent::Focus => {
                        this.hover_reveal.sidebar_input_focused = true;
                    }
                    InputEvent::Blur => {
                        this.hover_reveal.sidebar_input_focused = false;
                    }
                    InputEvent::PressEnter { .. } => {
                        if this.file_search_query.trim().is_empty() {
                            return;
                        }
                        let rows = this.flatten_active_tree();
                        if let Some(row) = rows.into_iter().find(|r| {
                            r.is_supported
                                && !r.is_broken
                                && matches!(
                                    r.kind,
                                    TreeRowKind::File { .. }
                                        | TreeRowKind::FolderRefChildFile { .. }
                                )
                        }) {
                            match row.kind {
                                TreeRowKind::File { entry_id, path } => {
                                    if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                        cb(entry_id, path, win, cx);
                                    } else {
                                        this.set_active_document(
                                            Some(entry_id),
                                            Some(path),
                                            this.editor_mode,
                                            SaveStatusKind::Saved,
                                            false,
                                            None,
                                            cx,
                                        );
                                    }
                                }
                                TreeRowKind::FolderRefChildFile { path, .. } => {
                                    if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                        cb(path.clone(), path, win, cx);
                                    } else {
                                        this.set_active_document(
                                            Some(path.clone()),
                                            Some(path),
                                            this.editor_mode,
                                            SaveStatusKind::Saved,
                                            false,
                                            None,
                                            cx,
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                },
            );
            self.file_search_input = Some(input);
            self._file_search_sub = Some(sub);
        }

        if self.doc_search_input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in file…"));
            let sub = cx.subscribe_in(
                &input,
                window,
                |this, state, event: &InputEvent, win, cx| match event {
                    InputEvent::Change => {
                        let val = state.read(cx).value().to_string();
                        if this.doc_search_query != val {
                            this.doc_search_query = val;
                            this.doc_search_active_index = 0;
                            this.doc_replace_status = None;
                            this.reference_tab = ReferencePanelTab::Outline;
                            this.recompute_doc_search_matches();
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        this.step_doc_search_match(if *shift { -1 } else { 1 }, win, cx);
                    }
                    InputEvent::Focus => {
                        this.right_hover_reveal.sidebar_input_focused = true;
                    }
                    InputEvent::Blur => {
                        this.right_hover_reveal.sidebar_input_focused = false;
                    }
                },
            );
            self.doc_search_input = Some(input);
            self._doc_search_sub = Some(sub);
        }

        if self.doc_replace_input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with…"));
            let sub = cx.subscribe_in(
                &input,
                window,
                |this, state, event: &InputEvent, win, cx| match event {
                    InputEvent::Change => {
                        let val = state.read(cx).value().to_string();
                        if this.doc_replace_query != val {
                            this.doc_replace_query = val;
                            this.doc_replace_status = None;
                            cx.notify();
                        }
                    }
                    InputEvent::PressEnter { .. } => {
                        this.replace_current_doc_match(win, cx);
                    }
                    InputEvent::Focus => {
                        this.right_hover_reveal.sidebar_input_focused = true;
                    }
                    InputEvent::Blur => {
                        this.right_hover_reveal.sidebar_input_focused = false;
                    }
                },
            );
            self.doc_replace_input = Some(input);
            self._doc_replace_sub = Some(sub);
        }
    }

    fn recompute_doc_search_matches(&mut self) {
        if self.doc_search_query.trim().is_empty() {
            self.doc_search_matches.clear();
            self.doc_search_active_index = 0;
        } else {
            self.doc_search_matches =
                search_in_document(&self.active_document_content, &self.doc_search_query);
            if self.doc_search_matches.is_empty() {
                self.doc_search_active_index = 0;
            } else {
                self.doc_search_active_index = self
                    .doc_search_active_index
                    .min(self.doc_search_matches.len() - 1);
            }
        }
    }

    fn clear_file_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_search_query.clear();
        if let Some(input) = &self.file_search_input {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn clear_doc_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doc_search_query.clear();
        self.doc_search_matches.clear();
        self.doc_search_active_index = 0;
        self.doc_replace_status = None;
        if let Some(input) = &self.doc_search_input {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn clear_doc_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doc_replace_query.clear();
        self.doc_replace_status = None;
        if let Some(input) = &self.doc_replace_input {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    fn step_doc_search_match(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.doc_search_matches.is_empty() {
            return;
        }
        let len = self.doc_search_matches.len();
        let next_idx = if delta < 0 {
            self.doc_search_active_index
                .checked_sub(1)
                .unwrap_or(len - 1)
        } else {
            (self.doc_search_active_index + 1) % len
        };
        self.doc_search_active_index = next_idx;
        let m = self.doc_search_matches[next_idx].clone();
        if let Some(cb) = self.callbacks.on_jump_search_match.clone() {
            cb(m.line, m.column_utf16, window, cx);
        }
        cx.notify();
    }

    fn replace_current_doc_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_read_only || self.open_file_path.is_none() {
            return;
        }
        let Some((updated, cursor_byte)) = replace_document_match(
            &self.active_document_content,
            &self.doc_search_query,
            &self.doc_replace_query,
            self.doc_search_active_index,
        ) else {
            return;
        };
        self.active_document_content = updated.clone();
        self.recompute_doc_search_matches();
        self.doc_replace_status = Some("Replaced 1 match".to_string());
        if let Some(cb) = self.callbacks.on_replace_document_content.clone() {
            cb(updated, cursor_byte, window, cx);
        }
        if let Some(next_match) = self.doc_search_matches.get(self.doc_search_active_index)
            && let Some(cb) = self.callbacks.on_jump_search_match.clone()
        {
            cb(next_match.line, next_match.column_utf16, window, cx);
        }
        cx.notify();
    }

    fn replace_all_doc_matches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_read_only || self.open_file_path.is_none() {
            return;
        }
        let Some((updated, count)) = replace_all_document_matches(
            &self.active_document_content,
            &self.doc_search_query,
            &self.doc_replace_query,
        ) else {
            return;
        };
        self.active_document_content = updated.clone();
        self.recompute_doc_search_matches();
        self.doc_replace_status = Some(format!(
            "Replaced {count} {}",
            if count == 1 { "match" } else { "matches" }
        ));
        if let Some(cb) = self.callbacks.on_replace_document_content.clone() {
            cb(updated, 0, window, cx);
        }
        cx.notify();
    }

    /// Update live document text used by the right sidebar `Ctrl+F` search bar.
    pub fn set_active_document_content(&mut self, content: String, cx: &mut Context<Self>) {
        if self.active_document_content == content {
            return;
        }
        self.active_document_content = content;
        if !self.doc_search_query.trim().is_empty() {
            self.recompute_doc_search_matches();
            cx.notify();
        }
    }

    /// Update the Settings topbar toggle active visual state.
    pub fn set_settings_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.settings_open != open {
            self.settings_open = open;
            cx.notify();
        }
    }

    /// Update the Quick Notes topbar toggle active visual state.
    pub fn set_quick_notes_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.quick_notes_open != open {
            self.quick_notes_open = open;
            cx.notify();
        }
    }

    /// Open the left sidebar (if collapsed), focus its `"Search Files…"` input, select any existing
    /// query text, and trigger the visual attention pulse (`Ctrl+P`).
    pub fn focus_file_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_search_inputs(window, cx);
        let was_open = self.sidebar_open;
        self.set_sidebar_open(true, cx);
        if !was_open && let Some(cb) = self.callbacks.on_toggle_sidebar.clone() {
            cb(true, window, cx);
        }
        if let Some(input) = self.file_search_input.clone() {
            input.update(cx, |state, cx| {
                state.focus(window, cx);
                if !state.value().is_empty() {
                    state.select_all(window, cx);
                }
            });
        }
        self.left_search_attention.trigger(Instant::now());
        self.ensure_animation_loop(cx);
        cx.notify();
    }

    /// Open the right sidebar, optionally expand Replace controls (`Ctrl+Shift+F`), focus the
    /// `"Search in file…"` input, select existing query text, and trigger the visual attention pulse.
    pub fn focus_document_search(
        &mut self,
        open_replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_search_inputs(window, cx);
        self.doc_replace_open = open_replace;
        self.doc_replace_status = None;
        self.reference_tab = ReferencePanelTab::Outline;
        self.set_reference_panel_open(true, cx);
        if let Some(input) = self.doc_search_input.clone() {
            input.update(cx, |state, cx| {
                state.focus(window, cx);
                if !state.value().is_empty() {
                    state.select_all(window, cx);
                }
            });
        }
        self.right_search_attention.trigger(Instant::now());
        self.ensure_animation_loop(cx);
        cx.notify();
    }

    fn start_inline_edit(
        &mut self,
        edit: InlineTreeEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let initial = match &edit {
            InlineTreeEdit::CreateRootGroup { draft, .. }
            | InlineTreeEdit::CreateSubGroup { draft, .. }
            | InlineTreeEdit::RenameGroup { draft, .. } => draft.clone(),
        };
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Group name…")
                .default_value(initial)
        });
        input.update(cx, |state, cx| state.focus(window, cx));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, state, event: &InputEvent, win, cx| match event {
                InputEvent::Change => {
                    let val = state.read(cx).value().to_string();
                    if let Some(edit) = &mut this.inline_edit {
                        match edit {
                            InlineTreeEdit::CreateRootGroup { draft, error }
                            | InlineTreeEdit::CreateSubGroup { draft, error, .. }
                            | InlineTreeEdit::RenameGroup { draft, error, .. } => {
                                *draft = val;
                                *error = None;
                            }
                        }
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    this.commit_inline_edit(win, cx);
                }
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        self.inline_edit = Some(edit);
        self.inline_edit_input = Some(input);
        self._inline_edit_sub = Some(sub);
        self.hover_reveal.sidebar_input_focused = true;
        cx.notify();
    }

    fn cancel_inline_edit(&mut self, cx: &mut Context<Self>) {
        self.inline_edit = None;
        self.inline_edit_input = None;
        self._inline_edit_sub = None;
        self.hover_reveal.sidebar_input_focused = false;
        cx.notify();
    }

    fn commit_inline_edit(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(mut edit) = self.inline_edit.take() else {
            return;
        };
        let raw_draft = self
            .inline_edit_input
            .as_ref()
            .map(|inp| inp.read(cx).value().to_string())
            .unwrap_or_else(|| match &edit {
                InlineTreeEdit::CreateRootGroup { draft, .. }
                | InlineTreeEdit::CreateSubGroup { draft, .. }
                | InlineTreeEdit::RenameGroup { draft, .. } => draft.clone(),
            });
        let name = raw_draft.trim().to_string();
        if name.is_empty() {
            match &mut edit {
                InlineTreeEdit::CreateRootGroup { draft, error }
                | InlineTreeEdit::CreateSubGroup { draft, error, .. }
                | InlineTreeEdit::RenameGroup { draft, error, .. } => {
                    *draft = raw_draft;
                    *error = Some("Group name cannot be empty".to_string());
                }
            }
            self.inline_edit = Some(edit);
            cx.notify();
            return;
        }
        self.inline_edit_input = None;
        self._inline_edit_sub = None;
        self.hover_reveal.sidebar_input_focused = false;

        let Some(col_id) = self.active_collection_id.clone() else {
            cx.notify();
            return;
        };
        let mut mutated = false;
        match edit {
            InlineTreeEdit::CreateRootGroup { .. } => {
                if services::create_group(&self.runtime.services, col_id, name, Vec::new()).is_ok()
                {
                    mutated = true;
                }
            }
            InlineTreeEdit::CreateSubGroup {
                parent_id,
                parent_path,
                ..
            } => {
                if services::create_group(&self.runtime.services, col_id, name, parent_path).is_ok()
                {
                    self.expanded_ids.insert(parent_id);
                    mutated = true;
                }
            }
            InlineTreeEdit::RenameGroup { entry_id, .. } => {
                if services::rename_group(&self.runtime.services, col_id, entry_id, name).is_ok() {
                    mutated = true;
                }
            }
        }
        if mutated {
            self.reload_collections(cx);
            if let Some(cb) = self.callbacks.on_collections_mutated.clone() {
                cb(win, cx);
            }
        }
        cx.notify();
    }

    pub fn set_callbacks(&mut self, callbacks: ShellCallbacks) {
        self.callbacks = callbacks;
    }

    /// Synchronize every shell display field cleanly from the authoritative `AppStore`.
    pub fn sync_from_store(
        &mut self,
        store: &AppStore,
        tokens: ThemeTokens,
        cx: &mut Context<Self>,
    ) {
        self.collections = store.collections.collections.clone();
        self.active_collection_id = store.collections.active_collection_id.clone();
        self.selected_entry_id = store.selected_entry_id.clone();
        self.open_file_path = store.document.open_file_path.clone();
        self.open_file_kind = store.document.file_kind;
        self.editor_mode = store.document.mode;
        self.active_save_status = store.document.save_status();
        self.active_read_only = store.document.is_read_only;
        self.tabs.replace_all(store.navigation.tabs.export_tabs());
        self.reveal_active_tab();
        self.broken_ids = store
            .collections
            .broken_entries
            .iter()
            .map(|b| b.id.clone())
            .collect();
        self.recovery_draft_count = store.pending_recovery_drafts.len();
        self.show_move_reminder = store.collections.move_prompt.is_some();
        self.outline_headings = store.navigation.active_outline.clone();
        self.active_document_content = store.document.current_content.clone();
        if !self.doc_search_query.trim().is_empty() {
            self.recompute_doc_search_matches();
        }
        self.backlinks = filter_backlinks(
            store.navigation.active_backlinks.clone(),
            self.open_file_path.as_deref(),
        );
        self.startup_progress = store.startup.progress.clone();
        self.preload_status = store.file_cache.status().clone();
        self.theme_tokens = tokens;
        let (left_hover_enabled, right_hover_enabled) =
            store.settings.effective_sidebar_hover_reveal();
        let was_peeking = self.hover_reveal.peeking;
        self.hover_reveal
            .sync_collapsed(!self.sidebar_open, left_hover_enabled);
        if was_peeking != self.hover_reveal.peeking {
            self.sync_peek_animation(cx);
        }
        let was_right_peeking = self.right_hover_reveal.peeking;
        self.right_hover_reveal
            .sync_collapsed(!self.reference_panel_open, right_hover_enabled);
        if was_right_peeking != self.right_hover_reveal.peeking {
            self.sync_right_peek_animation(cx);
        }
        self.notice = store.notice.clone();
        self.settings_open = store.active_modal == ModalKind::Settings;

        for (node_id, expanded) in &store.expanded_nodes {
            if *expanded {
                self.expanded_ids.insert(node_id.clone());
            } else {
                self.expanded_ids.remove(node_id);
            }
        }
        if let Some(active) = self.active_collection().cloned() {
            fn sync_fr(
                entries: &[Entry],
                store: &AppStore,
                out: &mut HashMap<String, Vec<FsEntry>>,
            ) {
                for entry in entries {
                    match entry {
                        Entry::FolderRef { path, .. } => {
                            let children = store.collections.cached_folder_ref_children(path);
                            if !children.is_empty() {
                                out.insert(path.clone(), children.to_vec());
                            }
                        }
                        Entry::Group { children, .. } => sync_fr(children, store, out),
                        Entry::File { .. } => {}
                    }
                }
            }
            sync_fr(&active.entries, store, &mut self.folder_ref_children);
        }
        cx.notify();
    }

    pub fn reload_collections(&mut self, cx: &mut Context<Self>) {
        if let Ok(cols) = services::get_collections(&self.runtime.services) {
            self.collections = cols;
            if self
                .active_collection_id
                .as_deref()
                .is_some_and(|id| !self.collections.iter().any(|c| c.id == id))
            {
                self.active_collection_id = self.collections.first().map(|c| c.id.clone());
            }
            cx.notify();
        }
    }

    pub fn set_theme_tokens(&mut self, tokens: ThemeTokens, cx: &mut Context<Self>) {
        self.theme_tokens = tokens;
        cx.notify();
    }

    pub fn set_startup_progress(&mut self, progress: StartupProgress, cx: &mut Context<Self>) {
        self.startup_progress = progress;
        cx.notify();
    }

    pub fn set_notice(&mut self, notice: Option<NoticeBanner>, cx: &mut Context<Self>) {
        self.notice = notice;
        cx.notify();
    }

    pub fn set_modal_open(&mut self, open: bool) {
        self.hover_reveal.modal_open = open;
        self.right_hover_reveal.modal_open = open;
    }

    pub fn set_recovery_draft_count(&mut self, count: usize, cx: &mut Context<Self>) {
        self.recovery_draft_count = count;
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_active_document(
        &mut self,
        entry_id: Option<String>,
        path: Option<String>,
        mode: EditorMode,
        save_status: SaveStatusKind,
        read_only: bool,
        markdown_content_for_outline: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.open_file_kind = path.as_deref().and_then(DocumentFileKind::classify_path);
        if let (Some(col_id), Some(p)) = (self.active_collection_id.as_deref(), path.as_deref()) {
            let tab_entry_id = entry_id.as_deref().unwrap_or(p);
            self.tabs.ensure_tab(col_id, tab_entry_id, p);
        }
        self.selected_entry_id = entry_id;
        self.open_file_path = path;
        self.editor_mode = mode;
        self.active_save_status = save_status;
        self.active_read_only = read_only;
        self.reveal_active_tab();
        if let Some(content) = markdown_content_for_outline {
            self.outline_headings = extract_outline_headings(content);
        } else if self.open_file_kind != Some(DocumentFileKind::Markdown) {
            self.outline_headings.clear();
            self.backlinks.clear();
        }
        cx.notify();
    }

    pub fn set_outline_headings(&mut self, headings: Vec<OutlineHeading>, cx: &mut Context<Self>) {
        self.outline_headings = headings;
        cx.notify();
    }

    pub fn set_backlinks(&mut self, items: Vec<BacklinkItem>, cx: &mut Context<Self>) {
        self.backlinks = filter_backlinks(items, self.open_file_path.as_deref());
        self.backlinks_loading = false;
        self.backlinks_error = None;
        cx.notify();
    }

    pub fn set_folder_ref_readiness(
        &mut self,
        path: String,
        readiness: FolderRefChildReadiness,
        banner: Option<FolderRefReadinessBanner>,
        cx: &mut Context<Self>,
    ) {
        self.folder_ref_readiness.insert(path.clone(), readiness);
        self.active_folder_ref_retry_target = banner
            .as_ref()
            .map(|_| (self.selected_entry_id.clone().unwrap_or_default(), path));
        self.active_folder_ref_banner = banner;
        cx.notify();
    }

    fn any_panel_animating(&self) -> bool {
        self.docked_sidebar_anim.is_animating()
            || self.peek_sidebar_anim.is_animating()
            || self.reference_panel_anim.is_animating()
            || self.peek_reference_anim.is_animating()
            || self.left_search_attention.is_animating()
            || self.right_search_attention.is_animating()
    }

    fn ensure_animation_loop(&mut self, cx: &mut Context<Self>) {
        if self.animation_task.is_some() || !self.any_panel_animating() {
            return;
        }
        self.animation_task = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        let now = Instant::now();
                        let a = this.docked_sidebar_anim.advance(now);
                        let b = this.peek_sidebar_anim.advance(now);
                        let c = this.reference_panel_anim.advance(now);
                        let d = this.peek_reference_anim.advance(now);
                        let e = this.left_search_attention.advance(now);
                        let f = this.right_search_attention.advance(now);
                        let active = a || b || c || d || e || f;
                        if !active {
                            this.animation_task = None;
                        }
                        cx.notify();
                        active
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn sync_peek_animation(&mut self, cx: &mut Context<Self>) {
        if self.peek_sidebar_anim.set_target(
            !self.sidebar_open && self.hover_reveal.peeking,
            Instant::now(),
        ) {
            self.ensure_animation_loop(cx);
        }
    }

    fn sync_right_peek_animation(&mut self, cx: &mut Context<Self>) {
        if self.peek_reference_anim.set_target(
            !self.reference_panel_open && self.right_hover_reveal.peeking,
            Instant::now(),
        ) {
            self.ensure_animation_loop(cx);
        }
    }

    pub fn set_reference_panel_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.reference_panel_open == open {
            return;
        }
        self.reference_panel_open = open;
        self.right_hover_reveal.sync_collapsed(
            !self.reference_panel_open,
            self.right_hover_reveal.hover_enabled,
        );
        if self.reference_panel_open && self.reference_tab == ReferencePanelTab::Backlinks {
            self.refresh_backlinks(cx);
        }
        let now = Instant::now();
        let started_docked = self.reference_panel_anim.set_target(open, now);
        let started_peek = self.peek_reference_anim.set_target(
            !self.reference_panel_open && self.right_hover_reveal.peeking,
            now,
        );
        if started_docked || started_peek {
            self.ensure_animation_loop(cx);
        }
        cx.notify();
    }

    pub fn set_sidebar_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.sidebar_open == open {
            return;
        }
        self.sidebar_open = open;
        self.hover_reveal
            .sync_collapsed(!self.sidebar_open, self.hover_reveal.hover_enabled);
        let now = Instant::now();
        let started_docked = self.docked_sidebar_anim.set_target(self.sidebar_open, now);
        let started_peek = self
            .peek_sidebar_anim
            .set_target(!self.sidebar_open && self.hover_reveal.peeking, now);
        if started_docked || started_peek {
            self.ensure_animation_loop(cx);
        }
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_open(!self.sidebar_open, cx);
    }

    pub fn toggle_reference_panel(&mut self, cx: &mut Context<Self>) {
        self.set_reference_panel_open(!self.reference_panel_open, cx);
    }

    pub fn active_collection(&self) -> Option<&Collection> {
        let id = self.active_collection_id.as_deref()?;
        self.collections.iter().find(|c| c.id == id)
    }

    fn collection_overview_notes(&self) -> Vec<OverviewNoteRow> {
        let Some(col) = self.active_collection() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        fn visit(entries: &[Entry], out: &mut Vec<OverviewNoteRow>) {
            for entry in entries {
                if out.len() >= 100 {
                    break;
                }
                match entry {
                    Entry::File { id, path }
                        if matches!(
                            DocumentFileKind::classify_path(path),
                            Some(DocumentFileKind::Markdown)
                        ) =>
                    {
                        out.push(OverviewNoteRow {
                            entry_id: id.clone(),
                            display_name: display_file_name(path),
                            path: path.clone(),
                        });
                    }
                    Entry::Group { children, .. } => visit(children, out),
                    _ => {}
                }
            }
        }
        visit(&col.entries, &mut out);
        out
    }

    fn selected_entry_overview(&self) -> Option<SelectedEntryOverview> {
        let selected_id = self.selected_entry_id.as_deref()?;
        let col = self.active_collection()?;
        fn find<'a>(entries: &'a [Entry], target: &str) -> Option<&'a Entry> {
            for entry in entries {
                match entry {
                    Entry::File { id, .. } | Entry::FolderRef { id, .. } if id == target => {
                        return Some(entry);
                    }
                    Entry::Group { id, children, .. } => {
                        if id == target {
                            return Some(entry);
                        }
                        if let Some(found) = find(children, target) {
                            return Some(found);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        match find(&col.entries, selected_id)? {
            Entry::Group { id, name, children } => {
                let mut notes = Vec::new();
                fn collect(entries: &[Entry], out: &mut Vec<OverviewNoteRow>) {
                    for child in entries {
                        if out.len() >= 100 {
                            break;
                        }
                        match child {
                            Entry::File { id, path } => notes_push(out, id, path),
                            Entry::Group { children, .. } => collect(children, out),
                            Entry::FolderRef { .. } => {}
                        }
                    }
                }
                fn notes_push(out: &mut Vec<OverviewNoteRow>, id: &str, path: &str) {
                    out.push(OverviewNoteRow {
                        entry_id: id.to_string(),
                        display_name: display_file_name(path),
                        path: path.to_string(),
                    });
                }
                collect(children, &mut notes);
                Some(SelectedEntryOverview::Group {
                    id: id.clone(),
                    name: name.clone(),
                    notes,
                })
            }
            Entry::FolderRef { id, path } => Some(SelectedEntryOverview::FolderRef {
                id: id.clone(),
                name: display_folder_name(path),
                path: path.clone(),
            }),
            Entry::File { .. } => None,
        }
    }

    fn find_entry_path_by_id(&self, entry_id: &str) -> Option<String> {
        let col = self.active_collection()?;
        fn visit(entries: &[Entry], target: &str) -> Option<String> {
            for entry in entries {
                match entry {
                    Entry::File { id, path } | Entry::FolderRef { id, path } if id == target => {
                        return Some(path.clone());
                    }
                    Entry::Group { children, .. } => {
                        if let Some(found) = visit(children, target) {
                            return Some(found);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        visit(&col.entries, entry_id)
    }

    fn flatten_active_tree(&self) -> Vec<FlattenedTreeRow> {
        let Some(col) = self.active_collection() else {
            return Vec::new();
        };
        let params = FlattenTreeParams {
            entries: &col.entries,
            expanded_ids: &self.expanded_ids,
            broken_ids: &self.broken_ids,
            folder_ref_children: &self.folder_ref_children,
            loading_folder_ids: &self.loading_folder_ids,
            folder_ref_readiness: &self.folder_ref_readiness,
            selected_entry_id: self.selected_entry_id.as_deref(),
            open_file_path: self.open_file_path.as_deref(),
            focused_row_id: self.focused_row_id.as_deref(),
        };
        if self.file_search_query.trim().is_empty() {
            flatten_entries(&params)
        } else {
            flatten_matching_entries(&params, &self.file_search_query)
        }
    }

    fn switch_collection(&mut self, collection_id: String, cx: &mut Context<Self>) {
        if self.active_collection_id.as_deref() == Some(collection_id.as_str()) {
            self.collection_picker_open = false;
            cx.notify();
            return;
        }
        self.active_collection_id = Some(collection_id.clone());
        self.selected_entry_id = None;
        self.open_file_path = None;
        self.open_file_kind = None;
        self.outline_headings.clear();
        self.backlinks.clear();
        self.collection_picker_open = false;
        self.hover_reveal.menu_open = false;
        let mut ui = self.runtime.ui_state_store.load_ui_state();
        ui.last_active_collection_id = Some(collection_id);
        ui.last_selected_entry_id = None;
        let _ = self.runtime.ui_state_store.save_ui_state(&ui);
        cx.notify();
    }

    fn toggle_folder_ref(&mut self, entry_id: String, path: String, cx: &mut Context<Self>) {
        if self.expanded_ids.contains(&entry_id) {
            self.expanded_ids.remove(&entry_id);
            let _ =
                services::unwatch_folder(&self.runtime.services, &self.runtime.watch_state, path);
            cx.notify();
            return;
        }
        self.expanded_ids.insert(entry_id.clone());
        self.loading_folder_ids.insert(entry_id.clone());
        let _ = services::watch_folder(
            &self.runtime.services,
            &self.runtime.watch_state,
            path.clone(),
            entry_id.clone(),
        );
        match services::read_folder_children(&self.runtime.services, path.clone()) {
            Ok(children) => {
                self.folder_ref_children.insert(path, children);
                self.broken_ids.remove(&entry_id);
            }
            Err(_) => {
                self.broken_ids.insert(entry_id.clone());
            }
        }
        self.loading_folder_ids.remove(&entry_id);
        cx.notify();
    }

    fn toggle_folder_ref_subdir(&mut self, path: String, cx: &mut Context<Self>) {
        if self.expanded_ids.contains(&path) {
            self.expanded_ids.remove(&path);
            cx.notify();
            return;
        }
        self.expanded_ids.insert(path.clone());
        self.loading_folder_ids.insert(path.clone());
        match services::read_folder_children(&self.runtime.services, path.clone()) {
            Ok(children) => {
                self.folder_ref_children.insert(path.clone(), children);
                self.broken_ids.remove(&path);
            }
            Err(_) => {
                self.broken_ids.insert(path.clone());
            }
        }
        self.loading_folder_ids.remove(&path);
        cx.notify();
    }

    fn refresh_backlinks(&mut self, cx: &mut Context<Self>) {
        let (Some(col_id), Some(path)) = (
            self.active_collection_id.clone(),
            self.open_file_path.clone(),
        ) else {
            self.backlinks.clear();
            return;
        };
        let note_name = tab_label_for_path(&path);
        let query = format!("[[{note_name}");
        self.backlinks_loading = true;
        self.backlinks_error = None;
        match services::search_note_content(&self.runtime.services, col_id, query, 0, MAX_BACKLINKS)
        {
            Ok(page) => {
                let items = page
                    .results
                    .into_iter()
                    .map(|r| BacklinkItem {
                        entry_id: r.entry_id,
                        display_name: r.display_name,
                        path: r.path,
                        snippet: r.snippet,
                        line: r.line_number,
                    })
                    .collect();
                self.backlinks = filter_backlinks(items, Some(&path));
                if page.truncated {
                    self.backlinks_error = Some(
                        "The scan reached its safety limit; refresh after narrowing the collection."
                            .to_string(),
                    );
                }
            }
            Err(err) => {
                self.backlinks.clear();
                self.backlinks_error = Some(format!("Could not search backlinks: {err}"));
            }
        }
        self.backlinks_loading = false;
        cx.notify();
    }

    fn close_tab(&mut self, tab: TabItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cb) = self.callbacks.on_close_tab.clone() {
            cb(tab, window, cx);
            return;
        }
        let Some(col_id) = self.active_collection_id.clone() else {
            return;
        };
        let is_active = is_same_tab_path(Some(&tab.path), self.open_file_path.as_deref());
        if !is_active {
            self.tabs.remove_tab(&col_id, &tab.path);
            cx.notify();
            return;
        }
        let next = self.tabs.get_next_tab_after_close(&col_id, &tab.path);
        self.tabs.remove_tab(&col_id, &tab.path);
        if let Some(next_tab) = next {
            self.open_file_path = Some(next_tab.path.clone());
            self.open_file_kind = DocumentFileKind::classify_path(&next_tab.path);
            self.selected_entry_id = Some(next_tab.entry_id.clone());
            if let Some(cb) = self.callbacks.on_open_file_path.clone() {
                cb(next_tab.entry_id, next_tab.path, window, cx);
            }
        } else {
            self.open_file_path = None;
            self.open_file_kind = None;
            self.selected_entry_id = None;
            self.outline_headings.clear();
            self.backlinks.clear();
        }
        cx.notify();
    }

    /// Refresh cached FolderRef directory listing for the parent directory of `file_path`.
    pub fn refresh_folder_cache_for_path(&mut self, file_path: &str, cx: &mut Context<Self>) {
        let Some(parent) = std::path::Path::new(file_path).parent() else {
            return;
        };
        let parent_norm = parent.to_string_lossy().replace('\\', "/").to_lowercase();
        let matching_keys: Vec<String> = self
            .folder_ref_children
            .keys()
            .filter(|k| k.replace('\\', "/").to_lowercase() == parent_norm)
            .cloned()
            .collect();
        for key in matching_keys {
            if let Ok(children) =
                services::read_folder_children(&self.runtime.services, key.clone())
            {
                self.folder_ref_children.insert(key, children);
            }
        }
        cx.notify();
    }

    fn schedule_hover_timer(
        &mut self,
        reveal: bool,
        viewport_h: f32,
        gap: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let generation = if reveal {
            self.hover_reveal.reveal_generation
        } else {
            self.hover_reveal.hide_generation
        };
        let delay = if reveal {
            HOVER_REVEAL_DELAY
        } else {
            HOVER_HIDE_DELAY
        };
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let live_pos = win_handle
                .update(cx, |_, window, _| {
                    let pos = window.mouse_position();
                    let vp = window.viewport_size();
                    (f32::from(pos.x), f32::from(pos.y), f32::from(vp.height))
                })
                .ok();
            let _ = this.update(cx, |view, cx| {
                let eff_vh = live_pos.map(|(_, _, h)| h).unwrap_or(viewport_h);
                if !reveal && let Some((mx, my, _)) = live_pos {
                    view.hover_reveal.last_pointer_x = mx;
                    view.hover_reveal.last_pointer_y = my;
                }
                let changed = if reveal {
                    view.hover_reveal.complete_reveal(generation, eff_vh)
                } else {
                    view.hover_reveal.complete_hide(
                        generation,
                        eff_vh,
                        view.sidebar_width + gap,
                        40.0 + gap,
                        (eff_vh - gap).max(40.0),
                    )
                };
                if changed {
                    view.sync_peek_animation(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn schedule_right_hover_timer(
        &mut self,
        reveal: bool,
        viewport_h: f32,
        gap: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let generation = if reveal {
            self.right_hover_reveal.reveal_generation
        } else {
            self.right_hover_reveal.hide_generation
        };
        let delay = if reveal {
            HOVER_REVEAL_DELAY
        } else {
            HOVER_HIDE_DELAY
        };
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let live_pos = win_handle
                .update(cx, |_, window, _| {
                    let pos = window.mouse_position();
                    let vp = window.viewport_size();
                    (
                        f32::from(pos.x),
                        f32::from(pos.y),
                        f32::from(vp.width),
                        f32::from(vp.height),
                    )
                })
                .ok();
            let _ = this.update(cx, |view, cx| {
                let eff_vh = live_pos.map(|(_, _, _, h)| h).unwrap_or(viewport_h);
                if !reveal && let Some((mx, my, vw, _)) = live_pos {
                    view.right_hover_reveal.last_pointer_x = (vw - mx).max(0.0);
                    view.right_hover_reveal.last_pointer_y = my;
                }
                let changed = if reveal {
                    view.right_hover_reveal.complete_reveal(generation, eff_vh)
                } else {
                    view.right_hover_reveal.complete_hide(
                        generation,
                        eff_vh,
                        REFERENCE_PANEL_WIDTH + gap,
                        40.0 + gap,
                        (eff_vh - gap).max(40.0),
                    )
                };
                if changed {
                    view.sync_right_peek_animation(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn handle_pointer_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let x: f32 = ev.position.x.into();
        let y: f32 = ev.position.y.into();

        if self.sidebar_resizing {
            let delta = x - self.resize_drag_start_x;
            self.sidebar_width = clamp_sidebar_width(self.resize_drag_start_width + delta);
            cx.notify();
            return;
        }

        let vw: f32 = window.viewport_size().width.into();
        let vh: f32 = window.viewport_size().height.into();
        let gap = island_gap_for_viewport(vw);
        if let Some(reveal) = self.hover_reveal.on_pointer_move(
            x,
            y,
            vh,
            self.sidebar_width + gap,
            40.0 + gap,
            vh - gap,
        ) {
            self.schedule_hover_timer(reveal, vh, gap, window, cx);
        }
        let mirrored_x = (vw - x).max(0.0);
        if let Some(reveal) = self.right_hover_reveal.on_pointer_move(
            mirrored_x,
            y,
            vh,
            REFERENCE_PANEL_WIDTH + gap,
            40.0 + gap,
            vh - gap,
        ) {
            self.schedule_right_hover_timer(reveal, vh, gap, window, cx);
        }
    }

    fn handle_pointer_up(&mut self, _ev: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.sidebar_resizing {
            self.sidebar_resizing = false;
            let mut ui = self.runtime.ui_state_store.load_ui_state();
            ui.sidebar_width = self.sidebar_width;
            let _ = self.runtime.ui_state_store.save_ui_state(&ui);
            cx.notify();
        }
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if key == "escape" {
            if self.collection_picker_open {
                self.collection_picker_open = false;
                self.hover_reveal.menu_open = false;
                cx.notify();
                return;
            }
            if self.inline_edit.is_some() {
                self.cancel_inline_edit(cx);
                return;
            }
            if !self.sidebar_open && self.hover_reveal.peeking {
                self.hover_reveal.force_hide();
                self.sync_peek_animation(cx);
                cx.notify();
                return;
            }
            if !self.reference_panel_open && self.right_hover_reveal.peeking {
                self.right_hover_reveal.force_hide();
                self.sync_right_peek_animation(cx);
                cx.notify();
                return;
            }
        }

        // Never intercept keyboard events while a modal or inline input is open, or while
        // a descendant view (like `EditorView` or a table cell input) owns keyboard focus.
        if self.hover_reveal.modal_open || self.inline_edit.is_some() {
            return;
        }
        let tree_or_shell_focused = self
            .tree_focus_handle
            .as_ref()
            .is_some_and(|fh| fh.is_focused(window))
            || self
                .focus_handle
                .as_ref()
                .is_some_and(|fh| fh.is_focused(window));
        if !tree_or_shell_focused {
            return;
        }

        if self.sidebar_open || self.hover_reveal.peeking {
            let rows = self.flatten_active_tree();
            if !rows.is_empty() {
                let action = handle_tree_key(&rows, self.focused_row_id.as_deref(), key);
                match action {
                    TreeKeyAction::FocusRow(id) => {
                        self.focused_row_id = Some(id);
                        self.hover_reveal.sidebar_keyboard_nav = true;
                        cx.notify();
                    }
                    TreeKeyAction::ToggleExpand(row_id) => {
                        if let Some(row) = rows.iter().find(|r| r.row_id == row_id) {
                            match &row.kind {
                                TreeRowKind::Group { entry_id, .. } => {
                                    if !self.expanded_ids.insert(entry_id.clone()) {
                                        self.expanded_ids.remove(entry_id);
                                    }
                                    cx.notify();
                                }
                                TreeRowKind::FolderRef { entry_id, path, .. } => {
                                    self.toggle_folder_ref(entry_id.clone(), path.clone(), cx);
                                }
                                TreeRowKind::FolderRefChildDir { path, .. } => {
                                    self.toggle_folder_ref_subdir(path.clone(), cx);
                                }
                                _ => {}
                            }
                        }
                    }
                    TreeKeyAction::OpenRow(row) => match row.kind {
                        TreeRowKind::File { entry_id, path } => {
                            if row.is_supported {
                                self.set_active_document(
                                    Some(entry_id.clone()),
                                    Some(path.clone()),
                                    self.editor_mode,
                                    SaveStatusKind::Saved,
                                    false,
                                    None,
                                    cx,
                                );
                                if let Some(cb) = self.callbacks.on_open_file_path.clone() {
                                    cb(entry_id, path, window, cx);
                                }
                            }
                        }
                        TreeRowKind::Group { entry_id, .. } => {
                            if !self.expanded_ids.insert(entry_id.clone()) {
                                self.expanded_ids.remove(&entry_id);
                            }
                            cx.notify();
                        }
                        TreeRowKind::FolderRef { entry_id, path, .. } => {
                            self.toggle_folder_ref(entry_id, path, cx);
                        }
                        TreeRowKind::FolderRefChildDir { path, .. } => {
                            self.toggle_folder_ref_subdir(path, cx);
                        }
                        TreeRowKind::FolderRefChildFile { path, .. } => {
                            if row.is_supported {
                                self.set_active_document(
                                    Some(path.clone()),
                                    Some(path.clone()),
                                    self.editor_mode,
                                    SaveStatusKind::Saved,
                                    false,
                                    None,
                                    cx,
                                );
                                if let Some(cb) = self.callbacks.on_open_file_path.clone() {
                                    cb(path.clone(), path, window, cx);
                                }
                            }
                        }
                    },
                    TreeKeyAction::RenameRow(row) => match row.kind {
                        TreeRowKind::Group { entry_id, name, .. } => {
                            self.start_inline_edit(
                                InlineTreeEdit::RenameGroup {
                                    entry_id,
                                    draft: name,
                                    error: None,
                                },
                                window,
                                cx,
                            );
                        }
                        TreeRowKind::File { entry_id, path } if !row.is_broken => {
                            if let Some(cb) = self.callbacks.on_rename_file.clone() {
                                cb(Some(entry_id), path, window, cx);
                            }
                        }
                        TreeRowKind::FolderRefChildFile { path, .. } if !row.is_broken => {
                            if let Some(cb) = self.callbacks.on_rename_file.clone() {
                                cb(None, path, window, cx);
                            }
                        }
                        _ => {}
                    },
                    TreeKeyAction::DeleteRow(row) => {
                        if let Some(col_id) = self.active_collection_id.clone() {
                            match row.kind {
                                TreeRowKind::File { entry_id, .. }
                                | TreeRowKind::FolderRef { entry_id, .. } => {
                                    if let Some(cb) = self.callbacks.on_remove_entry.clone() {
                                        cb(entry_id, window, cx);
                                    } else {
                                        let _ = services::remove_entry(
                                            &self.runtime.services,
                                            col_id,
                                            entry_id,
                                        );
                                        self.reload_collections(cx);
                                    }
                                }
                                TreeRowKind::Group { entry_id, name, .. } => {
                                    if let Some(cb) = self.callbacks.on_delete_group.clone() {
                                        cb(entry_id, name, window, cx);
                                    } else {
                                        let _ = services::delete_group_and_promote(
                                            &self.runtime.services,
                                            col_id,
                                            entry_id,
                                        );
                                        self.reload_collections(cx);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    TreeKeyAction::None => {
                        if ev.keystroke.modifiers.control
                            || ev.keystroke.modifiers.alt
                            || ev.keystroke.modifiers.platform
                        {
                            return;
                        }
                        if key.chars().count() == 1
                            && let Some(ch) = key.chars().next()
                        {
                            let now = Instant::now();
                            let cur_idx = self
                                .focused_row_id
                                .as_deref()
                                .and_then(|id| rows.iter().position(|r| r.row_id == id))
                                .unwrap_or(0);
                            self.typeahead.push(ch, now);
                            if let Some(matched) = self.typeahead.find_match(&rows, cur_idx) {
                                self.focused_row_id = Some(matched.row_id.clone());
                                cx.notify();
                            }
                        }
                    }
                }
            }
        }
    }

    fn handle_add_files(&mut self, cx: &mut Context<Self>) {
        let Some(col_id) = self.active_collection_id.clone() else {
            return;
        };
        let picked = rfd::FileDialog::new()
            .set_title("Select Markdown Notes")
            .pick_files();
        if let Some(files) = picked {
            let paths: Vec<String> = files
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            if let Err(err) = ensure_picked_markdown_files_exist(&paths) {
                self.sidebar_error = Some(SidebarActionError {
                    title: "Could not add files".into(),
                    message: "Check that the files are available, then try again.".into(),
                    details: err,
                });
                cx.notify();
                return;
            }
            if let Err(err) = services::add_file_entries(&self.runtime.services, col_id, paths) {
                self.sidebar_error = Some(SidebarActionError {
                    title: "Could not add files".into(),
                    message: err.clone(),
                    details: err,
                });
            } else {
                self.sidebar_error = None;
                self.reload_collections(cx);
            }
            cx.notify();
        }
    }

    fn handle_add_folder(&mut self, cx: &mut Context<Self>) {
        let Some(col_id) = self.active_collection_id.clone() else {
            return;
        };
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("Select Folder to Reference")
            .pick_folder()
        {
            let path = dir.to_string_lossy().into_owned();
            if let Err(err) = services::add_folder_ref(&self.runtime.services, col_id, path) {
                self.sidebar_error = Some(SidebarActionError {
                    title: "Could not add folder".into(),
                    message: err.clone(),
                    details: err,
                });
            } else {
                self.sidebar_error = None;
                self.reload_collections(cx);
            }
            cx.notify();
        }
    }

    fn build_tree_callbacks(&self, cx: &mut Context<Self>) -> TreeCallbacks {
        let view = cx.entity().downgrade();
        let make_view = || view.clone();
        TreeCallbacks {
            on_select_file: {
                let v = make_view();
                Rc::new(move |entry_id, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.focused_row_id = Some(format!("entry:{entry_id}"));
                        if let Some(fh) = &this.tree_focus_handle {
                            win.focus(fh, cx);
                        }
                        let path = this.find_entry_path_by_id(&entry_id);
                        this.hover_reveal.sidebar_keyboard_nav = false;
                        if let (Some(p), Some(cb)) =
                            (path.clone(), this.callbacks.on_open_file_path.clone())
                        {
                            cb(entry_id, p, win, cx);
                        } else {
                            this.set_active_document(
                                Some(entry_id),
                                path,
                                this.editor_mode,
                                SaveStatusKind::Saved,
                                false,
                                None,
                                cx,
                            );
                        }
                    });
                })
            },
            on_select_folder_ref_child: {
                let v = make_view();
                Rc::new(move |fr_id, _root, path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        let norm = path.replace('\\', "/");
                        this.focused_row_id = Some(format!("folderref:{fr_id}:{norm}"));
                        if let Some(fh) = &this.tree_focus_handle {
                            win.focus(fh, cx);
                        }
                        this.hover_reveal.sidebar_keyboard_nav = false;
                        if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                            cb(path.clone(), path, win, cx);
                        } else {
                            this.set_active_document(
                                Some(path.clone()),
                                Some(path),
                                this.editor_mode,
                                SaveStatusKind::Saved,
                                false,
                                None,
                                cx,
                            );
                        }
                    });
                })
            },
            on_retry_folder_ref_child: {
                let v = make_view();
                Rc::new(move |fr_id, path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_retry_folder_ref_child.clone() {
                            cb(fr_id, path, win, cx);
                        } else {
                            this.set_folder_ref_readiness(
                                path,
                                FolderRefChildReadiness::Checking,
                                None,
                                cx,
                            );
                        }
                    });
                })
            },
            on_toggle_group: {
                let v = make_view();
                Rc::new(move |entry_id, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.focused_row_id = Some(format!("entry:{entry_id}"));
                        if let Some(fh) = &this.tree_focus_handle {
                            win.focus(fh, cx);
                        }
                        if !this.expanded_ids.insert(entry_id.clone()) {
                            this.expanded_ids.remove(&entry_id);
                        }
                        cx.notify();
                    });
                })
            },
            on_toggle_folder_ref: {
                let v = make_view();
                Rc::new(move |entry_id, path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.focused_row_id = Some(format!("entry:{entry_id}"));
                        if let Some(fh) = &this.tree_focus_handle {
                            win.focus(fh, cx);
                        }
                        if let Some(cb) = this.callbacks.on_toggle_folder_ref.clone() {
                            cb(entry_id, path, win, cx);
                        } else {
                            this.toggle_folder_ref(entry_id, path, cx);
                        }
                    });
                })
            },
            on_toggle_folder_ref_subdir: {
                let v = make_view();
                Rc::new(move |path, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.toggle_folder_ref_subdir(path, cx);
                    });
                })
            },
            on_copy_path: Rc::new(move |path, _win, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(path));
            }),
            on_relink_entry: {
                let v = make_view();
                Rc::new(move |entry_id, is_dir, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_relink_entry.clone() {
                            cb(entry_id, is_dir, win, cx);
                            return;
                        }
                        let picked = if is_dir {
                            rfd::FileDialog::new()
                                .set_title("Relink Folder")
                                .pick_folder()
                        } else {
                            rfd::FileDialog::new().set_title("Relink File").pick_file()
                        };
                        if let Some(p) = picked {
                            let new_path = p.to_string_lossy().into_owned();
                            if let Some(col_id) = this.active_collection_id.clone()
                                && let Some(mut col) = this.active_collection().cloned()
                            {
                                fn update_path(entries: &mut [Entry], id: &str, new_path: &str) {
                                    for e in entries {
                                        match e {
                                            Entry::File { id: eid, path }
                                            | Entry::FolderRef { id: eid, path }
                                                if eid == id =>
                                            {
                                                *path = new_path.to_string();
                                            }
                                            Entry::Group { children, .. } => {
                                                update_path(children, id, new_path)
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                                update_path(&mut col.entries, &entry_id, &new_path);
                                let _ = services::update_collection(&this.runtime.services, col);
                                this.broken_ids.remove(&entry_id);
                                let _ = col_id;
                                this.reload_collections(cx);
                            }
                        }
                    });
                })
            },
            on_move_entry: {
                let v = make_view();
                Rc::new(move |entry_id, label, is_group, _path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_move_entry.clone() {
                            cb(entry_id, label, is_group, win, cx);
                        } else if let Some(col_id) = this.active_collection_id.clone() {
                            let _ = services::move_entry(
                                &this.runtime.services,
                                col_id,
                                entry_id,
                                Vec::new(),
                                0,
                            );
                            this.reload_collections(cx);
                        }
                    });
                })
            },
            on_remove_entry: {
                let v = make_view();
                Rc::new(move |entry_id, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_remove_entry.clone() {
                            cb(entry_id, win, cx);
                        } else if let Some(col_id) = this.active_collection_id.clone() {
                            let _ = services::remove_entry(
                                &this.runtime.services,
                                col_id,
                                entry_id.clone(),
                            );
                            if this.selected_entry_id.as_deref() == Some(entry_id.as_str()) {
                                this.selected_entry_id = None;
                                this.open_file_path = None;
                                this.open_file_kind = None;
                            }
                            this.reload_collections(cx);
                        }
                    });
                })
            },
            on_rename_file: {
                let v = make_view();
                Rc::new(move |entry_id, path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_rename_file.clone() {
                            cb(entry_id, path, win, cx);
                        }
                    });
                })
            },
            on_delete_file: {
                let v = make_view();
                Rc::new(move |entry_id, path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_delete_file.clone() {
                            cb(entry_id, path, win, cx);
                        }
                    });
                })
            },
            on_new_subgroup: {
                let v = make_view();
                Rc::new(move |parent_id, parent_path, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.start_inline_edit(
                            InlineTreeEdit::CreateSubGroup {
                                parent_id,
                                parent_path,
                                draft: String::new(),
                                error: None,
                            },
                            win,
                            cx,
                        );
                    });
                })
            },
            on_start_rename_group: {
                let v = make_view();
                Rc::new(move |entry_id, name, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.start_inline_edit(
                            InlineTreeEdit::RenameGroup {
                                entry_id,
                                draft: name,
                                error: None,
                            },
                            win,
                            cx,
                        );
                    });
                })
            },
            on_delete_group: {
                let v = make_view();
                Rc::new(move |entry_id, name, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_delete_group.clone() {
                            cb(entry_id, name, win, cx);
                        } else if let Some(col_id) = this.active_collection_id.clone() {
                            let _ = services::delete_group_and_promote(
                                &this.runtime.services,
                                col_id,
                                entry_id,
                            );
                            this.reload_collections(cx);
                        }
                    });
                })
            },
            on_inline_input_change: {
                let v = make_view();
                Rc::new(move |value, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(edit) = &mut this.inline_edit {
                            match edit {
                                InlineTreeEdit::CreateRootGroup { draft, .. }
                                | InlineTreeEdit::CreateSubGroup { draft, .. }
                                | InlineTreeEdit::RenameGroup { draft, .. } => {
                                    *draft = value;
                                }
                            }
                            cx.notify();
                        }
                    });
                })
            },
            on_inline_input_commit: {
                let v = make_view();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.commit_inline_edit(win, cx);
                    });
                })
            },
            on_inline_input_cancel: {
                let v = make_view();
                Rc::new(move |_ev, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.cancel_inline_edit(cx);
                    });
                })
            },
        }
    }
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn build_shell_topbar(
        &self,
        palette: ShellPalette,
        viewport_w: f32,
        is_maximized: bool,
        is_render_mode: bool,
        can_format: bool,
        is_markdown: bool,
        displayed_tabs: &[TabItem],
        cx: &Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        render_topbar(TopbarRenderProps {
            palette,
            sidebar_width: self.sidebar_width,
            sidebar_open: self.sidebar_open,
            is_maximized,
            is_render_mode,
            can_format,
            is_formatting: self.is_formatting,
            is_markdown,
            reference_panel_open: self.reference_panel_open,
            settings_open: self.settings_open,
            quick_notes_open: self.quick_notes_open,
            active_path: self.open_file_path.as_deref(),
            active_save_status: self.active_save_status,
            active_read_only: self.active_read_only,
            tabs: displayed_tabs,
            tab_width: self.theme_tokens.tab_width,
            tab_scroll_handle: &self.tab_scroll_handle,
            viewport_width: viewport_w,
            on_toggle_sidebar: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.toggle_sidebar(cx);
                        if let Some(cb) = this.callbacks.on_toggle_sidebar.clone() {
                            cb(this.sidebar_open, win, cx);
                        }
                    });
                })
            },
            on_refresh_render: {
                let cb = self.callbacks.on_refresh_render.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_select_tab: {
                let v = view.clone();
                Rc::new(move |tab: TabItem, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if !is_same_tab_path(Some(&tab.path), this.open_file_path.as_deref()) {
                            if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                cb(tab.entry_id, tab.path, win, cx);
                            } else {
                                this.set_active_document(
                                    Some(tab.entry_id),
                                    Some(tab.path),
                                    this.editor_mode,
                                    SaveStatusKind::Saved,
                                    false,
                                    None,
                                    cx,
                                );
                            }
                        }
                    });
                })
            },
            on_close_tab: {
                let v = view.clone();
                Rc::new(move |tab: TabItem, win, cx| {
                    let _ = v.update(cx, |this, cx| this.close_tab(tab, win, cx));
                })
            },
            on_format: {
                let cb = self.callbacks.on_format_document.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_open_quick_notes: {
                let cb = self.callbacks.on_open_quick_notes.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_toggle_reference_panel: {
                let v = view.clone();
                Rc::new(move |_ev, _win, cx| {
                    let _ = v.update(cx, |this, cx| this.toggle_reference_panel(cx));
                })
            },
            on_open_settings: {
                let cb = self.callbacks.on_open_settings.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_minimize: Rc::new(|_ev, win, _cx| win.minimize_window()),
            on_toggle_maximize: Rc::new(|_ev, win, _cx| win.zoom_window()),
            on_close_window: {
                let cb = self.callbacks.on_request_close_window.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    } else {
                        win.remove_window();
                    }
                })
            },
        })
    }

    #[inline(never)]
    fn build_shell_sidebar(
        &self,
        palette: ShellPalette,
        active_col_id: Option<&str>,
        active_col_name: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        let tree_rows = self.flatten_active_tree();
        let tree_callbacks = self.build_tree_callbacks(cx);
        let picker_callbacks = CollectionPickerCallbacks {
            on_toggle_open: {
                let v = view.clone();
                Rc::new(move |_ev, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = !this.collection_picker_open;
                        this.hover_reveal.menu_open = this.collection_picker_open;
                        cx.notify();
                    });
                })
            },
            on_switch: {
                let v = view.clone();
                Rc::new(move |id, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(cb) = this.callbacks.on_switch_collection.clone() {
                            cb(id, win, cx);
                        } else {
                            this.switch_collection(id, cx);
                        }
                    });
                })
            },
            on_start_rename: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let (Some(id), Some(cb)) = (
                            this.active_collection_id.clone(),
                            this.callbacks.on_rename_collection.clone(),
                        ) {
                            cb(id, win, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_relink_collection: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let (Some(id), Some(cb)) = (
                            this.active_collection_id.clone(),
                            this.callbacks.on_relink_collection.clone(),
                        ) {
                            cb(id, win, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_export_zip: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let (Some(id), Some(cb)) = (
                            this.active_collection_id.clone(),
                            this.callbacks.on_export_zip.clone(),
                        ) {
                            cb(id, win, cx);
                        } else if let Some(col) = this.active_collection().cloned()
                            && let Some(parent) = rfd::FileDialog::new()
                                .set_title("Export Collection ZIP")
                                .set_file_name(format!(
                                    "{}.zip",
                                    derive_collection_export_target("", &col.name)
                                        .trim_start_matches('/')
                                ))
                                .save_file()
                        {
                            let _ = services::export_collection_to_zip(
                                &this.runtime.services,
                                col.id,
                                parent.to_string_lossy().into_owned(),
                            );
                        }
                        cx.notify();
                    });
                })
            },
            on_close_collection: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(cb) = this.callbacks.on_close_collection.clone() {
                            cb(win, cx);
                        } else {
                            this.active_collection_id = None;
                            this.selected_entry_id = None;
                            this.open_file_path = None;
                            this.open_file_kind = None;
                            this.preload_status = CollectionPreloadStatus::default();
                        }
                        cx.notify();
                    });
                })
            },
            on_delete_collection: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(id) = this.active_collection_id.clone() {
                            if let Some(cb) = this.callbacks.on_delete_collection.clone() {
                                cb(id, win, cx);
                            } else {
                                let _ = services::delete_collection(&this.runtime.services, id);
                                this.reload_collections(cx);
                            }
                        }
                        cx.notify();
                    });
                })
            },
            on_new_collection: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(cb) = this.callbacks.on_new_collection.clone() {
                            cb(win, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_import_folder: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(cb) = this.callbacks.on_import_folder.clone() {
                            cb(win, cx);
                        }
                        cx.notify();
                    });
                })
            },
            on_import_zip: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        if let Some(cb) = this.callbacks.on_import_zip.clone() {
                            cb(win, cx);
                        }
                        cx.notify();
                    });
                })
            },
        };

        render_sidebar(SidebarRenderProps {
            palette,
            width: self.sidebar_width,
            is_resizing: self.sidebar_resizing,
            has_active_collection: self.active_collection().is_some(),
            active_collection_name: active_col_name,
            active_collection_id: active_col_id,
            collections: &self.collections,
            collection_picker_open: self.collection_picker_open,
            recovery_draft_count: self.recovery_draft_count,
            show_move_reminder: self.show_move_reminder,
            action_error: self.sidebar_error.as_ref(),
            inline_edit: self.inline_edit.as_ref(),
            inline_edit_input: self.inline_edit_input.as_ref(),
            file_search_input: self.file_search_input.as_ref(),
            file_search_query: &self.file_search_query,
            file_search_attention: self.left_search_attention.intensity,
            tree_focus_handle: self.tree_focus_handle.as_ref(),
            tree_rows,
            tree_scroll_handle: &self.tree_scroll_handle,
            on_new_note: {
                let cb = self.callbacks.on_new_note.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_clear_file_search: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| this.clear_file_search(win, cx));
                })
            },
            on_add_files: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_add_files.clone() {
                            cb(win, cx);
                        } else {
                            this.handle_add_files(cx);
                        }
                    });
                })
            },
            on_add_folder: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_add_folder.clone() {
                            cb(win, cx);
                        } else {
                            this.handle_add_folder(cx);
                        }
                    });
                })
            },
            on_create_group: {
                let v = view.clone();
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.start_inline_edit(
                            InlineTreeEdit::CreateRootGroup {
                                draft: String::new(),
                                error: None,
                            },
                            win,
                            cx,
                        );
                    });
                })
            },
            on_review_recovery: {
                let cb = self.callbacks.on_review_recovery.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_review_move_prompt: {
                let cb = self.callbacks.on_review_move_prompt.clone();
                Rc::new(move |_ev, win, cx| {
                    if let Some(f) = &cb {
                        f(win, cx);
                    }
                })
            },
            on_dismiss_error: {
                let v = view.clone();
                Rc::new(move |_ev, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.sidebar_error = None;
                        cx.notify();
                    });
                })
            },
            on_resize_mouse_down: {
                let v = view;
                Rc::new(move |ev: &MouseDownEvent, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.sidebar_resizing = true;
                        this.resize_drag_start_x = ev.position.x.into();
                        this.resize_drag_start_width = this.sidebar_width;
                        cx.notify();
                    });
                })
            },
            tree_callbacks,
            picker_callbacks,
        })
    }

    #[inline(never)]
    fn build_shell_workspace_body(
        &self,
        palette: ShellPalette,
        active_col_name: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        if self.active_collection().is_none() {
            if self.startup_progress.blocking_shell {
                render_startup_splash(&self.startup_progress, palette)
            } else {
                render_empty_workspace(
                    palette,
                    {
                        let cb = self.callbacks.on_new_collection.clone();
                        Rc::new(move |_ev, win, cx| {
                            if let Some(f) = &cb {
                                f(win, cx);
                            }
                        })
                    },
                    {
                        let cb = self.callbacks.on_import_folder.clone();
                        Rc::new(move |_ev, win, cx| {
                            if let Some(f) = &cb {
                                f(win, cx);
                            }
                        })
                    },
                    {
                        let cb = self.callbacks.on_import_zip.clone();
                        Rc::new(move |_ev, win, cx| {
                            if let Some(f) = &cb {
                                f(win, cx);
                            }
                        })
                    },
                )
            }
        } else if self.open_file_path.is_some() {
            if let Some(render_editor) = &self.callbacks.render_editor_slot {
                render_editor(window, cx)
            } else {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgb(palette.text_muted))
                    .child(SharedString::from(
                        self.open_file_path.clone().unwrap_or_default(),
                    ))
                    .into_any_element()
            }
        } else if let Some(overview) = self.selected_entry_overview() {
            render_selected_entry_overview(
                &overview,
                palette,
                {
                    let cb = self.callbacks.on_new_note.clone();
                    Rc::new(move |_ev, win, cx| {
                        if let Some(f) = &cb {
                            f(win, cx);
                        }
                    })
                },
                {
                    let v = view;
                    Rc::new(move |note: OverviewNoteRow, win, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.set_active_document(
                                Some(note.entry_id.clone()),
                                Some(note.path.clone()),
                                this.editor_mode,
                                SaveStatusKind::Saved,
                                false,
                                None,
                                cx,
                            );
                            if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                cb(note.entry_id, note.path, win, cx);
                            }
                        });
                    })
                },
            )
        } else {
            let notes = self.collection_overview_notes();
            render_workspace_home(
                active_col_name.unwrap_or("Your notes"),
                &notes,
                palette,
                {
                    let cb = self.callbacks.on_new_note.clone();
                    Rc::new(move |_ev, win, cx| {
                        if let Some(f) = &cb {
                            f(win, cx);
                        }
                    })
                },
                {
                    let cb = self.callbacks.on_quick_open.clone();
                    Rc::new(move |_ev, win, cx| {
                        if let Some(f) = &cb {
                            f(win, cx);
                        }
                    })
                },
                {
                    let v = view;
                    Rc::new(move |note: OverviewNoteRow, win, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.set_active_document(
                                Some(note.entry_id.clone()),
                                Some(note.path.clone()),
                                this.editor_mode,
                                SaveStatusKind::Saved,
                                false,
                                None,
                                cx,
                            );
                            if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                cb(note.entry_id, note.path, win, cx);
                            }
                        });
                    })
                },
            )
        }
    }

    #[inline(never)]
    fn build_shell_reference_panel(
        &self,
        overlay: bool,
        palette: ShellPalette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let view = cx.entity().downgrade();
        render_reference_panel(
            self.reference_tab,
            &self.outline_headings,
            &self.backlinks,
            self.backlinks_loading,
            self.backlinks_error.as_deref(),
            ReferencePanelSearchProps {
                doc_search_input: self.doc_search_input.as_ref(),
                doc_search_query: &self.doc_search_query,
                doc_search_matches: &self.doc_search_matches,
                doc_search_active_index: self.doc_search_active_index,
                doc_search_attention: self.right_search_attention.intensity,
                doc_replace_open: self.doc_replace_open,
                doc_replace_input: self.doc_replace_input.as_ref(),
                doc_replace_query: &self.doc_replace_query,
                doc_replace_status: self.doc_replace_status.as_deref(),
                can_replace: self.open_file_path.is_some(),
                is_read_only: self.active_read_only,
                on_toggle_replace: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.doc_replace_open = !this.doc_replace_open;
                            this.doc_replace_status = None;
                            if this.doc_replace_open {
                                this.ensure_search_inputs(win, cx);
                                if let Some(input) = this.doc_replace_input.clone() {
                                    input.update(cx, |s, cx| s.focus(win, cx));
                                }
                            }
                            cx.notify();
                        });
                    })
                },
                on_clear_doc_search: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.clear_doc_search(win, cx));
                    })
                },
                on_clear_doc_replace: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.clear_doc_replace(win, cx));
                    })
                },
                on_prev_search_match: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.step_doc_search_match(-1, win, cx));
                    })
                },
                on_next_search_match: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.step_doc_search_match(1, win, cx));
                    })
                },
                on_replace_current: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.replace_current_doc_match(win, cx));
                    })
                },
                on_replace_all: {
                    let v = view.clone();
                    Rc::new(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| this.replace_all_doc_matches(win, cx));
                    })
                },
                on_jump_search_match: {
                    let v = view.clone();
                    Rc::new(move |idx, item: DocumentSearchMatch, win, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.doc_search_active_index = idx;
                            if let Some(cb) = this.callbacks.on_jump_search_match.clone() {
                                cb(item.line, item.column_utf16, win, cx);
                            }
                            cx.notify();
                        });
                    })
                },
            },
            overlay,
            palette,
            {
                let v = view.clone();
                Rc::new(move |tab, _win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.reference_tab = tab;
                        if tab == ReferencePanelTab::Backlinks {
                            this.refresh_backlinks(cx);
                        }
                        cx.notify();
                    });
                })
            },
            {
                let cb = self.callbacks.on_jump_heading.clone();
                Rc::new(move |heading, win, cx| {
                    if let Some(f) = &cb {
                        f(heading, win, cx);
                    }
                })
            },
            {
                let v = view.clone();
                Rc::new(move |_ev, _win, cx| {
                    let _ = v.update(cx, |this, cx| this.refresh_backlinks(cx));
                })
            },
            {
                let v = view;
                Rc::new(move |item: BacklinkItem, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if let Some(cb) = this.callbacks.on_open_backlink.clone() {
                            cb(item, win, cx);
                        } else {
                            this.set_active_document(
                                Some(item.entry_id.clone()),
                                Some(item.path.clone()),
                                this.editor_mode,
                                SaveStatusKind::Saved,
                                false,
                                None,
                                cx,
                            );
                            if let Some(cb) = this.callbacks.on_open_file_path.clone() {
                                cb(item.entry_id, item.path, win, cx);
                            }
                        }
                    });
                })
            },
        )
    }

    #[inline(never)]
    fn attach_shell_actions(el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        el.on_action(cx.listener(|this, _: &ToggleSidebar, win, cx| {
            this.toggle_sidebar(cx);
            if let Some(cb) = this.callbacks.on_toggle_sidebar.clone() {
                cb(this.sidebar_open, win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &ToggleReferencePanel, _win, cx| {
            this.toggle_reference_panel(cx);
        }))
        .on_action(cx.listener(|this, _: &CloseActiveTab, win, cx| {
            if let Some(active) = this.open_file_path.clone() {
                let tab = TabItem {
                    entry_id: this
                        .selected_entry_id
                        .clone()
                        .unwrap_or_else(|| active.clone()),
                    label: tab_label_for_path(&active),
                    path: active,
                };
                this.close_tab(tab, win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NewNote, win, cx| {
            if let Some(cb) = &this.callbacks.on_new_note {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &QuickOpen, win, cx| {
            this.focus_file_search(win, cx);
        }))
        .on_action(cx.listener(|this, _: &ContentSearch, win, cx| {
            if let Some(cb) = &this.callbacks.on_content_search {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FindInDocument, win, cx| {
            this.focus_document_search(false, win, cx);
        }))
        .on_action(cx.listener(|this, _: &ReplaceInDocument, win, cx| {
            this.focus_document_search(true, win, cx);
        }))
        .on_action(cx.listener(|this, _: &OpenSettings, win, cx| {
            if let Some(cb) = &this.callbacks.on_open_settings {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &OpenQuickNotes, win, cx| {
            if let Some(cb) = &this.callbacks.on_open_quick_notes {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &RefreshRender, win, cx| {
            if let Some(cb) = &this.callbacks.on_refresh_render {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FormatDocument, win, cx| {
            if let Some(cb) = &this.callbacks.on_format_document {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NavigateBack, win, cx| {
            if let Some(cb) = &this.callbacks.on_navigate_back {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &NavigateForward, win, cx| {
            if let Some(cb) = &this.callbacks.on_navigate_forward {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &SaveDocument, win, cx| {
            if let Some(cb) = &this.callbacks.on_save_document {
                cb(win, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &Quit, win, cx| {
            if let Some(cb) = &this.callbacks.on_request_close_window {
                cb(win, cx);
            } else {
                win.remove_window();
            }
        }))
    }

    #[inline(never)]
    fn build_preload_floating_island(&self, palette: ShellPalette) -> AnyElement {
        let status = &self.preload_status;
        let pct = status.percent();
        let track_width = 96.0_f32;
        let fill_width = (track_width * (pct as f32 / 100.0)).clamp(0.0, track_width);

        let label = if status.discovering && status.total_files == 0 {
            "Indexing collection…".to_string()
        } else {
            let done = status.completed_files.min(status.total_files);
            format!("Loading files · {pct}% ({done}/{})", status.total_files)
        };

        let detail = if status.worker_threads > 0 {
            format!("{}t · {}", status.worker_threads, status.formatted_memory())
        } else {
            status.formatted_memory()
        };

        div()
            .id("collection-preload-floating-island")
            .h(px(32.0))
            .px(px(12.0))
            .rounded(px(999.0))
            .bg(rgb(palette.bg_secondary))
            .border_1()
            .border_color(rgb(palette.island_surface_edge))
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(9.0))
            .child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(rgb(palette.accent)),
            )
            .child(
                div()
                    .w(px(track_width))
                    .h(px(4.0))
                    .flex_shrink_0()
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
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.text_primary))
                    .whitespace_nowrap()
                    .child(SharedString::from(label)),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(rgb(palette.text_muted))
                    .whitespace_nowrap()
                    .child(SharedString::from(detail)),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn build_shell_notice(
        notice: &NoticeBanner,
        palette: ShellPalette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let border_color = match notice.severity {
            NoticeSeverity::Error => palette.danger,
            NoticeSeverity::Warning => palette.warning,
            NoticeSeverity::Info => palette.border,
        };
        let v = cx.entity().downgrade();
        div()
            .id("app-notice")
            .absolute()
            .top(px(54.0))
            .right(px(16.0))
            .w(px(380.0))
            .p(px(12.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(rgb(border_color))
            .bg(rgb(palette.bg_modal))
            .flex()
            .items_start()
            .gap(px(10.0))
            .child(ui_icon(UiIcon::Warning, 16.0, border_color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(palette.text_primary))
                            .child(SharedString::from(notice.title.clone())),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(palette.text_secondary))
                            .child(SharedString::from(notice.message.clone())),
                    ),
            )
            .child(
                div()
                    .id("app-notice-dismiss")
                    .cursor_pointer()
                    .on_click(move |_ev, win, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.notice = None;
                            if let Some(cb) = this.callbacks.on_dismiss_notice.clone() {
                                cb(win, cx);
                            }
                            cx.notify();
                        });
                    })
                    .child(ui_icon(UiIcon::Close, 14.0, palette.text_secondary)),
            )
            .into_any_element()
    }
}

impl Render for CollectivesShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_search_inputs(window, cx);
        let palette = ShellPalette::from_tokens(&self.theme_tokens);
        let viewport_w: f32 = window.viewport_size().width.into();
        let gap = island_gap_for_viewport(viewport_w);
        let is_maximized = window.is_maximized();
        let is_client_deco = matches!(window.window_decorations(), Decorations::Client { .. });
        let frame_radius = if is_maximized || !is_client_deco {
            0.0
        } else {
            8.0
        };

        let active_col_id = self.active_collection_id.clone();
        let active_col_name = self.active_collection().map(|c| c.name.clone());
        let displayed_tabs = self
            .tabs
            .display_tabs(active_col_id.as_deref(), self.open_file_path.as_deref());
        let is_markdown = self.open_file_kind == Some(DocumentFileKind::Markdown);
        let is_render_mode = self.open_file_path.is_some()
            && ((is_markdown && self.editor_mode != EditorMode::EditSource)
                || is_html_preview_mode(
                    self.open_file_kind,
                    self.open_file_path.as_deref(),
                    self.editor_mode,
                )
                || self.open_file_kind == Some(DocumentFileKind::Pdf));
        let can_format = self.open_file_kind == Some(DocumentFileKind::TextSource)
            && !self.active_read_only
            && !is_html_preview_mode(
                self.open_file_kind,
                self.open_file_path.as_deref(),
                self.editor_mode,
            )
            && self
                .open_file_path
                .as_deref()
                .is_some_and(can_format_document_path);

        let view = cx.entity().downgrade();
        let focus = self.focus_handle(cx);

        let topbar = self.build_shell_topbar(
            palette,
            viewport_w,
            is_maximized,
            is_render_mode,
            can_format,
            is_markdown,
            &displayed_tabs,
            cx,
        );
        let docked_visible = self.docked_sidebar_anim.is_visible();
        let peek_visible = !self.sidebar_open && self.peek_sidebar_anim.is_visible();
        let sidebar_element = if docked_visible || peek_visible {
            Some(self.build_shell_sidebar(
                palette,
                active_col_id.as_deref(),
                active_col_name.as_deref(),
                cx,
            ))
        } else {
            None
        };
        let workspace_body =
            self.build_shell_workspace_body(palette, active_col_name.as_deref(), window, cx);

        // Main island wrapper with optional FolderRef readiness notice
        let mut main_island = div()
            .id("app-shell-body")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(rgb(palette.island_edge))
            .bg(rgb(palette.bg_primary))
            .overflow_hidden()
            .flex()
            .flex_col()
            .on_scroll(|_, _, cx| cx.stop_propagation());

        if let Some(banner) = &self.active_folder_ref_banner {
            let v = view.clone();
            main_island = main_island.child(render_folder_ref_readiness_notice(
                banner,
                palette,
                Rc::new(move |_ev, win, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.active_folder_ref_banner = None;
                        if let Some((fr_id, path)) = this.active_folder_ref_retry_target.take()
                            && let Some(cb) = this.callbacks.on_retry_folder_ref_child.clone()
                        {
                            cb(fr_id, path, win, cx);
                        }
                        cx.notify();
                    });
                }),
            ));
            main_island =
                main_island.child(div().flex_1().min_h_0().w_full().child(workspace_body));
        } else {
            main_island = main_island.child(workspace_body);
        }

        // Auto-hiding floating preload island (only visible while active collection files load)
        if self.active_collection_id.is_some() && self.preload_status.active {
            main_island = main_island.child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .bottom(px(16.0))
                    .child(self.build_preload_floating_island(palette)),
            );
        }

        // Island row: [Animated Left Sidebar] + [Main Island] + [Animated Right Reference Panel]
        let mut workspace_row = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(gap))
            .gap_0()
            .bg(rgb(palette.outer_bg))
            .flex()
            .items_stretch();

        let mut floating_sidebar: Option<AnyElement> = None;
        if docked_visible {
            if let Some(sb) = sidebar_element {
                let p = self.docked_sidebar_anim.current.clamp(0.0, 1.0);
                let anim_w = (self.sidebar_width * p).max(0.0);
                workspace_row = workspace_row.child(
                    div()
                        .id("sidebar-docked-animated")
                        .w(px(anim_w))
                        .mr(px(gap * p))
                        .h_full()
                        .flex_shrink_0()
                        .overflow_hidden()
                        .opacity(p)
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(sb),
                );
            }
        } else if peek_visible {
            floating_sidebar = sidebar_element;
        }

        workspace_row = workspace_row.child(main_island);

        let docked_ref_visible = self.reference_panel_anim.is_visible();
        let peek_ref_visible = !self.reference_panel_open && self.peek_reference_anim.is_visible();

        if docked_ref_visible {
            let p = self.reference_panel_anim.current.clamp(0.0, 1.0);
            let overlay = viewport_w <= 680.0;
            let ref_panel = self.build_shell_reference_panel(overlay, palette, cx);
            if overlay {
                let slide_right = gap - (1.0 - p) * 296.0;
                workspace_row = workspace_row.child(
                    div()
                        .id("reference-panel-overlay-animated")
                        .occlude()
                        .absolute()
                        .top(px(gap))
                        .right(px(slide_right))
                        .bottom(px(gap))
                        .opacity(p)
                        .shadow_lg()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(ref_panel),
                );
            } else {
                workspace_row = workspace_row.child(
                    div()
                        .id("reference-panel-docked-animated")
                        .w(px((REFERENCE_PANEL_WIDTH * p).max(0.0)))
                        .ml(px(gap * p))
                        .h_full()
                        .flex_shrink_0()
                        .overflow_hidden()
                        .opacity(p)
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .child(ref_panel),
                );
            }
        }

        // Dynamic hover-reveal right sidebar edge trigger & peeking overlay (mirrors left sidebar)
        if !self.reference_panel_open {
            if self.right_hover_reveal.enabled() {
                workspace_row = workspace_row.child(
                    div()
                        .id("reference-hover-edge")
                        .absolute()
                        .right(px(0.0))
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .w(px(HOVER_EDGE_WIDTH))
                        .bg(transparent_black())
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            if !*hovered
                                || this.reference_panel_open
                                || !this.right_hover_reveal.enabled()
                            {
                                return;
                            }
                            let vh: f32 = window.viewport_size().height.into();
                            let gap = island_gap_for_viewport(window.viewport_size().width.into());
                            if let Some(reveal) = this.right_hover_reveal.on_pointer_move(
                                1.0,
                                (vh * 0.5).clamp(48.0, vh.max(48.0)),
                                vh,
                                REFERENCE_PANEL_WIDTH + gap,
                                40.0 + gap,
                                vh - gap,
                            ) {
                                this.schedule_right_hover_timer(reveal, vh, gap, window, cx);
                            }
                        }))
                        .on_mouse_move(cx.listener(Self::handle_pointer_move)),
                );
            }
            if peek_ref_visible {
                let p = self.peek_reference_anim.current.clamp(0.0, 1.0);
                let ref_panel = self.build_shell_reference_panel(false, palette, cx);
                let slide_right = gap - (1.0 - p) * (REFERENCE_PANEL_WIDTH + gap + 12.0);
                workspace_row = workspace_row.child(
                    div()
                        .id("reference-hover-overlay")
                        .occlude()
                        .absolute()
                        .right(px(slide_right))
                        .top(px(gap))
                        .bottom(px(gap))
                        .opacity(p)
                        .shadow_lg()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, ev, _win, cx| {
                                this.handle_pointer_up(ev, cx);
                            }),
                        )
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            if this.reference_panel_open {
                                return;
                            }
                            if *hovered {
                                this.right_hover_reveal.hide_generation =
                                    this.right_hover_reveal.hide_generation.wrapping_add(1);
                            } else if this.right_hover_reveal.peeking
                                && !this.right_hover_reveal.is_suppressed()
                            {
                                let vw: f32 = window.viewport_size().width.into();
                                let vh: f32 = window.viewport_size().height.into();
                                let gap = island_gap_for_viewport(vw);
                                let pos = window.mouse_position();
                                let mx: f32 = pos.x.into();
                                let my: f32 = pos.y.into();
                                let mirrored_x = (vw - mx).max(0.0);
                                if this.right_hover_reveal.is_inside_sidebar(
                                    mirrored_x,
                                    my,
                                    REFERENCE_PANEL_WIDTH + gap,
                                    40.0 + gap,
                                    vh - gap,
                                ) {
                                    this.right_hover_reveal.last_pointer_x = mirrored_x;
                                    this.right_hover_reveal.last_pointer_y = my;
                                    this.right_hover_reveal.hide_generation =
                                        this.right_hover_reveal.hide_generation.wrapping_add(1);
                                    return;
                                }
                                if let Some(reveal) = this.right_hover_reveal.on_pointer_move(
                                    mirrored_x,
                                    my,
                                    vh,
                                    REFERENCE_PANEL_WIDTH + gap,
                                    40.0 + gap,
                                    vh - gap,
                                ) {
                                    this.schedule_right_hover_timer(reveal, vh, gap, window, cx);
                                }
                            }
                        }))
                        .on_mouse_move(cx.listener(Self::handle_pointer_move))
                        .child(ref_panel),
                );
            }
        }

        // Render collapsed hover-reveal edge trigger and sliding peeking sidebar AFTER `main_island`
        // so both hit-test and paint ABOVE the editor / HTML preview surface.
        if !self.sidebar_open {
            if self.hover_reveal.enabled() {
                workspace_row = workspace_row.child(
                    div()
                        .id("sidebar-hover-edge")
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .w(px(HOVER_EDGE_WIDTH))
                        .bg(transparent_black())
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            if !*hovered || this.sidebar_open || !this.hover_reveal.enabled() {
                                return;
                            }
                            let vh: f32 = window.viewport_size().height.into();
                            let gap = island_gap_for_viewport(window.viewport_size().width.into());
                            if let Some(reveal) = this.hover_reveal.on_pointer_move(
                                1.0,
                                (vh * 0.5).clamp(48.0, vh.max(48.0)),
                                vh,
                                this.sidebar_width + gap,
                                40.0 + gap,
                                vh - gap,
                            ) {
                                this.schedule_hover_timer(reveal, vh, gap, window, cx);
                            }
                        }))
                        .on_mouse_move(cx.listener(Self::handle_pointer_move)),
                );
            }
            if let Some(peeking_sidebar) = floating_sidebar {
                let p = self.peek_sidebar_anim.current.clamp(0.0, 1.0);
                let slide_left = gap - (1.0 - p) * (self.sidebar_width + gap + 12.0);
                workspace_row = workspace_row.child(
                    div()
                        .id("sidebar-hover-overlay")
                        .occlude()
                        .absolute()
                        .left(px(slide_left))
                        .top(px(gap))
                        .bottom(px(gap))
                        .opacity(p)
                        .shadow_lg()
                        .on_scroll(|_, _, cx| cx.stop_propagation())
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, ev, _win, cx| {
                                this.handle_pointer_up(ev, cx);
                            }),
                        )
                        .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                            if this.sidebar_open {
                                return;
                            }
                            if *hovered {
                                this.hover_reveal.hide_generation =
                                    this.hover_reveal.hide_generation.wrapping_add(1);
                            } else if this.hover_reveal.peeking
                                && !this.hover_reveal.is_suppressed()
                            {
                                let vw: f32 = window.viewport_size().width.into();
                                let vh: f32 = window.viewport_size().height.into();
                                let gap = island_gap_for_viewport(vw);
                                // Check real window mouse coordinates first so moving onto a floating
                                // context menu or small popup inside the sidebar never collapses it.
                                let pos = window.mouse_position();
                                let mx: f32 = pos.x.into();
                                let my: f32 = pos.y.into();
                                if this.hover_reveal.is_inside_sidebar(
                                    mx,
                                    my,
                                    this.sidebar_width + gap,
                                    40.0 + gap,
                                    vh - gap,
                                ) {
                                    this.hover_reveal.last_pointer_x = mx;
                                    this.hover_reveal.last_pointer_y = my;
                                    this.hover_reveal.hide_generation =
                                        this.hover_reveal.hide_generation.wrapping_add(1);
                                    return;
                                }
                                if let Some(reveal) = this.hover_reveal.on_pointer_move(
                                    mx,
                                    my,
                                    vh,
                                    this.sidebar_width + gap,
                                    40.0 + gap,
                                    vh - gap,
                                ) {
                                    this.schedule_hover_timer(reveal, vh, gap, window, cx);
                                }
                            }
                        }))
                        .on_mouse_move(cx.listener(Self::handle_pointer_move))
                        .child(peeking_sidebar),
                );
            }
        }

        // Floating ActivityStatus pill during background hydration (hidden when preload island is shown)
        if !self.startup_progress.blocking_shell
            && self.startup_progress.stage == StartupStage::Hydrating
            && !(self.active_collection_id.is_some() && self.preload_status.active)
        {
            workspace_row =
                workspace_row.child(div().absolute().left(px(14.0)).bottom(px(14.0)).child(
                    render_activity_status_pill(
                        &ActivityStatusState {
                            label: self.startup_progress.label.clone(),
                            detail: None,
                            tone: ActivityTone::Accent,
                        },
                        palette,
                    ),
                ));
        }

        // Global notice toast layer (top-right offset 54px under custom 40px topbar)
        let root = div()
            .id("app-window-frame")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(frame_radius))
            .border_1()
            .border_color(rgb(palette.border))
            .bg(rgb(palette.bg_primary))
            .track_focus(&focus);
        let mut root = Self::attach_shell_actions(root, cx)
            .on_mouse_move(cx.listener(Self::handle_pointer_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev, _win, cx| {
                    this.handle_pointer_up(ev, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, win, cx| {
                    if this.collection_picker_open {
                        this.collection_picker_open = false;
                        this.hover_reveal.menu_open = false;
                        cx.notify();
                    }
                    let x: f32 = ev.position.x.into();
                    let vw: f32 = win.viewport_size().width.into();
                    if !this.sidebar_open
                        && this.hover_reveal.peeking
                        && x > this.sidebar_width + 20.0
                    {
                        this.hover_reveal.force_hide();
                        this.sync_peek_animation(cx);
                        cx.notify();
                    }
                    if !this.reference_panel_open
                        && this.right_hover_reveal.peeking
                        && x < vw - REFERENCE_PANEL_WIDTH - 20.0
                    {
                        this.right_hover_reveal.force_hide();
                        this.sync_right_peek_animation(cx);
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(topbar)
            .child(workspace_row);

        if let Some(notice) = &self.notice {
            root = root.child(Self::build_shell_notice(notice, palette, cx));
        }

        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_reveal_edge_trigger_debounce_suppression_and_retract() {
        let mut hr = HoverRevealState::new(true, true);
        assert!(hr.enabled());

        // Pointer inside 14px left edge schedules reveal.
        assert_eq!(
            hr.on_pointer_move(8.0, 200.0, 800.0, 292.0, 52.0, 788.0),
            Some(true)
        );
        let rev_gen = hr.reveal_generation;
        assert!(hr.complete_reveal(rev_gen, 800.0));
        assert!(hr.peeking);

        // Moving onto sidebar interior cancels hide.
        assert_eq!(
            hr.on_pointer_move(120.0, 200.0, 800.0, 292.0, 52.0, 788.0),
            None
        );
        assert!(hr.peeking);

        // Moving onto editor/HTML preview schedules hide.
        assert_eq!(
            hr.on_pointer_move(500.0, 200.0, 800.0, 292.0, 52.0, 788.0),
            Some(false)
        );
        let hide_gen = hr.hide_generation;

        // While a menu is open, hide is suppressed.
        hr.menu_open = true;
        assert!(!hr.complete_hide(hide_gen, 800.0, 292.0, 52.0, 788.0));
        assert!(hr.peeking);

        // Once menu closes, hide retracts cleanly.
        hr.menu_open = false;
        assert!(hr.complete_hide(hide_gen, 800.0, 292.0, 52.0, 788.0));
        assert!(!hr.peeking);
    }

    #[test]
    fn extract_outline_headings_supports_atx_setext_skips_fences_and_caps_500() {
        let md = "\
# Intro
```md
# Not a heading
```
## Section One ##
Title
===
Subtitle
---
###### Deep
";
        let headings = extract_outline_headings(md);
        assert_eq!(headings.len(), 5);
        assert_eq!(
            (
                headings[0].level,
                headings[0].text.as_str(),
                headings[0].line
            ),
            (1, "Intro", 1)
        );
        assert_eq!(
            (
                headings[1].level,
                headings[1].text.as_str(),
                headings[1].line
            ),
            (2, "Section One", 5)
        );
        assert_eq!((headings[2].level, headings[2].text.as_str()), (1, "Title"));
        assert_eq!(
            (headings[3].level, headings[3].text.as_str()),
            (2, "Subtitle")
        );
        assert_eq!((headings[4].level, headings[4].text.as_str()), (6, "Deep"));

        let huge = (0..600).map(|i| format!("## H{i}\n")).collect::<String>();
        assert_eq!(extract_outline_headings(&huge).len(), MAX_OUTLINE_HEADINGS);
    }

    #[test]
    fn filter_backlinks_excludes_self_case_insensitively_and_caps_100() {
        let mut items = vec![BacklinkItem {
            entry_id: "self".into(),
            display_name: "Self".into(),
            path: r"C:\Notes\Alpha.MD".into(),
            snippet: "[[Alpha]]".into(),
            line: 1,
        }];
        for i in 0..120 {
            items.push(BacklinkItem {
                entry_id: format!("e-{i}"),
                display_name: format!("Note {i}"),
                path: format!("c:/notes/other-{i}.md"),
                snippet: "[[Alpha]]".into(),
                line: i + 1,
            });
        }
        let filtered = filter_backlinks(items, Some("c:/notes/alpha.md"));
        assert_eq!(filtered.len(), MAX_BACKLINKS);
        assert!(!filtered.iter().any(|b| b.entry_id == "self"));
    }

    #[test]
    fn island_gap_responds_at_900px_breakpoint() {
        assert_eq!(island_gap_for_viewport(1200.0), 12.0);
        assert_eq!(island_gap_for_viewport(900.0), 8.0);
        assert_eq!(island_gap_for_viewport(640.0), 8.0);
    }

    #[test]
    fn search_in_document_handles_unicode_and_multiple_matches() {
        let doc = "Kiểm tra Outline ở đây\n  Another outline and OUTLINE line\nNo hit";
        let hits = search_in_document(doc, "outline");
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].line, 1);
        assert_eq!(&hits[0].snippet[hits[0].match_range.clone()], "Outline");
        assert_eq!(hits[1].line, 2);
        assert_eq!(&hits[1].snippet[hits[1].match_range.clone()], "outline");
        assert_eq!(hits[2].line, 2);
        assert_eq!(&hits[2].snippet[hits[2].match_range.clone()], "OUTLINE");

        let vn = search_in_document(doc, "kiểm");
        assert_eq!(vn.len(), 1);
        assert_eq!(&vn[0].snippet[vn[0].match_range.clone()], "Kiểm");

        assert!(search_in_document(doc, "   ").is_empty());
    }

    #[test]
    fn right_hover_reveal_mirrors_viewport_right_edge() {
        let mut right_hr = HoverRevealState::new(true, true);
        let vw = 1280.0_f32;
        let vh = 800.0_f32;
        // Pointer 6px from right edge triggers reveal
        assert_eq!(
            right_hr.on_pointer_move((vw - 1274.0).max(0.0), 240.0, vh, 272.0, 52.0, 788.0),
            Some(true)
        );
        let rev_gen = right_hr.reveal_generation;
        assert!(right_hr.complete_reveal(rev_gen, vh));
        assert!(right_hr.peeking);

        // Pointer inside right panel stays open
        assert_eq!(
            right_hr.on_pointer_move((vw - 1100.0).max(0.0), 240.0, vh, 272.0, 52.0, 788.0),
            None
        );

        // Pointer moving back to center schedules hide
        assert_eq!(
            right_hr.on_pointer_move((vw - 500.0).max(0.0), 240.0, vh, 272.0, 52.0, 788.0),
            Some(false)
        );
        let hide_gen = right_hr.hide_generation;
        assert!(right_hr.complete_hide(hide_gen, vh, 272.0, 52.0, 788.0));
        assert!(!right_hr.peeking);
    }

    #[test]
    fn hover_reveal_never_hides_when_live_pointer_remains_inside_sidebar_bounds() {
        let mut hr = HoverRevealState::new(true, true);
        let vh = 800.0_f32;
        assert_eq!(
            hr.on_pointer_move(4.0, 200.0, vh, 292.0, 52.0, 788.0),
            Some(true)
        );
        let rev = hr.reveal_generation;
        assert!(hr.complete_reveal(rev, vh));
        assert!(hr.peeking);

        // Even if a hide timer was somehow armed, updating last_pointer to an in-bounds coordinate
        // (such as moving over a context menu inside the sidebar) aborts hiding.
        assert_eq!(
            hr.on_pointer_move(400.0, 200.0, vh, 292.0, 52.0, 788.0),
            Some(false)
        );
        let hide_gen = hr.hide_generation;
        hr.last_pointer_x = 140.0;
        hr.last_pointer_y = 320.0;
        assert!(!hr.complete_hide(hide_gen, vh, 292.0, 52.0, 788.0));
        assert!(hr.peeking);
    }

    #[test]
    fn replace_document_match_handles_single_case_insensitive_unicode_and_crlf() {
        let doc = "Kiểm tra Alpha\r\nSecond ALPHA line\r\nThird alpha";
        // Replace second match (index 1)
        let (updated, cursor) = replace_document_match(doc, "alpha", "Beta", 1).unwrap();
        assert_eq!(updated, "Kiểm tra Alpha\r\nSecond Beta line\r\nThird alpha");
        assert_eq!(&updated[cursor - 4..cursor], "Beta");

        // Unicode case-insensitive match
        let (vn_updated, _) = replace_document_match(doc, "kiểm", "Duyệt", 0).unwrap();
        assert!(vn_updated.starts_with("Duyệt tra Alpha"));

        // Clamps out-of-range match_index to last match
        let (last_updated, _) = replace_document_match(doc, "alpha", "Omega", 99).unwrap();
        assert!(last_updated.ends_with("Third Omega"));

        // Empty or whitespace-only query guard
        assert!(replace_document_match(doc, "", "X", 0).is_none());
        assert!(replace_document_match(doc, "   ", "X", 0).is_none());
        // Missing match guard
        assert!(replace_document_match(doc, "nonexistent", "X", 0).is_none());
    }

    #[test]
    fn replace_all_document_matches_replaces_every_occurrence_safely() {
        let doc = "Foo foo FOO\nKiểm tra kiểm\nfoo";
        // Replacement contains the search term — must not loop infinitely
        let (updated, count) = replace_all_document_matches(doc, "foo", "foobar").unwrap();
        assert_eq!(count, 4);
        assert_eq!(updated, "foobar foobar foobar\nKiểm tra kiểm\nfoobar");

        // Unicode case-insensitive replace all
        let (vn, vn_count) = replace_all_document_matches(doc, "kiểm", "xem").unwrap();
        assert_eq!(vn_count, 2);
        assert!(vn.contains("xem tra xem"));

        // Delete matches with empty replacement
        let (stripped, strip_count) = replace_all_document_matches(doc, "foo", "").unwrap();
        assert_eq!(strip_count, 4);
        assert_eq!(stripped, "  \nKiểm tra kiểm\n");

        // Empty query & no-match guards
        assert!(replace_all_document_matches(doc, "", "X").is_none());
        assert!(replace_all_document_matches(doc, "   ", "X").is_none());
        assert!(replace_all_document_matches(doc, "missing", "X").is_none());
    }

    #[test]
    fn search_attention_pulse_transitions_smoothly_and_settles_at_zero() {
        let mut pulse = SearchAttentionPulse::default();
        assert!(!pulse.is_animating());
        assert_eq!(pulse.intensity, 0.0);

        let start = Instant::now();
        pulse.trigger(start);
        assert!(pulse.is_animating());
        assert_eq!(pulse.intensity, 1.0);

        // Mid-pulse remains active with positive intensity
        assert!(pulse.advance(start + Duration::from_millis(200)));
        assert!(pulse.intensity > 0.0 && pulse.intensity <= 1.0);
        assert!(pulse.advance(start + Duration::from_millis(500)));
        assert!(pulse.intensity > 0.5 && pulse.intensity <= 1.0);

        // Settles cleanly after full duration
        assert!(!pulse.advance(start + SEARCH_ATTENTION_DURATION + Duration::from_millis(10)));
        assert!(!pulse.is_animating());
        assert_eq!(pulse.intensity, 0.0);
    }
}
