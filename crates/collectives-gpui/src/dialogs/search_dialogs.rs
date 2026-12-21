use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, div, px,
};

pub const QUICK_OPEN_DEBOUNCE_MS: u64 = 140;
pub const QUICK_OPEN_LIMIT: usize = 40;
pub const CONTENT_SEARCH_DEBOUNCE_MS: u64 = 300;
pub const CONTENT_SEARCH_PAGE_SIZE: usize = 20;

/// Entry candidate displayed in `QuickOpenDialog` (`Ctrl+P`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickOpenCandidate {
    pub entry_id: String,
    pub display_name: String,
    pub path: String,
    pub entry_type: String, // "file" | "folder-ref"
}

/// Rank and cap Quick Open candidates (exact -> prefix -> substring -> fuzzy subsequence).
pub fn rank_quick_open_candidates(
    candidates: &[QuickOpenCandidate],
    query: &str,
    limit: usize,
) -> Vec<QuickOpenCandidate> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return candidates.iter().take(limit).cloned().collect();
    }
    let mut scored: Vec<(i32, usize, &QuickOpenCandidate)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let name = item.display_name.to_lowercase();
            let path = item.path.to_lowercase();
            let score = if name == q {
                0
            } else if name.starts_with(&q) {
                10
            } else if let Some(pos) = name.find(&q) {
                20 + pos as i32
            } else if let Some(pos) = path.find(&q) {
                100 + pos as i32
            } else {
                fuzzy_subsequence_score(&name, &q)? + 200
            };
            Some((score, idx, item))
        })
        .collect();
    scored.sort_by_key(|(score, idx, _)| (*score, *idx));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, item)| item.clone())
        .collect()
}

fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i32> {
    let mut hay = haystack.char_indices().peekable();
    let mut gaps = 0i32;
    let mut prev_pos: Option<usize> = None;
    for nc in needle.chars() {
        let mut found = None;
        for (idx, hc) in hay.by_ref() {
            if hc == nc {
                found = Some(idx);
                break;
            }
        }
        let pos = found?;
        if let Some(prev) = prev_pos {
            gaps += pos.saturating_sub(prev + 1) as i32;
        }
        prev_pos = Some(pos);
    }
    Some(gaps)
}

/// Content search match item displayed in `ContentSearchDialog` (`Ctrl+Shift+F`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSearchMatch {
    pub entry_id: String,
    pub display_name: String,
    pub path: String,
    pub line_number: usize,
    pub column_utf16: usize,
    pub snippet: String,
    pub match_start_utf16: usize,
    pub match_end_utf16: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentSearchPage {
    pub results: Vec<ContentSearchMatch>,
    pub offset: usize,
    pub total: usize,
    pub scanned_files: usize,
    pub skipped_files: usize,
    pub truncated: bool,
    pub has_more: bool,
}

/// Split a snippet into `(before, match, after)` using UTF-16 code-unit offsets safely.
pub fn split_utf16_snippet_highlight(
    snippet: &str,
    start_utf16: usize,
    end_utf16: usize,
) -> (String, String, String) {
    let units: Vec<u16> = snippet.encode_utf16().collect();
    let s = start_utf16.min(units.len());
    let e = end_utf16.clamp(s, units.len());
    let before = String::from_utf16_lossy(&units[..s]);
    let matched = String::from_utf16_lossy(&units[s..e]);
    let after = String::from_utf16_lossy(&units[e..]);
    (before, matched, after)
}

/// `QuickOpenDialog` (`Ctrl+P`, 140ms debounce, 40-result cap, keyboard Up/Down/Enter/Escape).
pub struct QuickOpenDialog {
    query: String,
    results: Vec<QuickOpenCandidate>,
    active_index: usize,
    loading: bool,
    opening: bool,
    error: Option<String>,
    generation: u64,
    _debounce_task: Option<Task<()>>,
    input: Entity<InputState>,
    search_fn: Rc<dyn Fn(&str) -> Result<Vec<QuickOpenCandidate>, String>>,
    on_open: Rc<dyn Fn(QuickOpenCandidate) -> Result<bool, String>>,
    on_close: Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>,
    _sub: Subscription,
}

impl QuickOpenDialog {
    pub fn new(
        search_fn: impl Fn(&str) -> Result<Vec<QuickOpenCandidate>, String> + 'static,
        on_open: impl Fn(QuickOpenCandidate) -> Result<bool, String> + 'static,
        on_close: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search note names…"));
        input.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && !this.opening {
                let value = input.read(cx).value().to_string();
                this.query = value;
                this.schedule_search(cx);
            }
        });
        let mut this = Self {
            query: String::new(),
            results: Vec::new(),
            active_index: 0,
            loading: false,
            opening: false,
            error: None,
            generation: 0,
            _debounce_task: None,
            input,
            search_fn: Rc::new(search_fn),
            on_open: Rc::new(on_open),
            on_close: Rc::new(on_close),
            _sub: sub,
        };
        this.run_search_now();
        this
    }

    fn schedule_search(&mut self, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.loading = true;
        self.results.clear();
        self.active_index = 0;
        self.error = None;
        cx.notify();

        self._debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(QUICK_OPEN_DEBOUNCE_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.run_search_now();
                    cx.notify();
                }
            });
        }));
    }

    fn run_search_now(&mut self) {
        self.loading = false;
        match (self.search_fn)(self.query.trim()) {
            Ok(matches) => {
                self.results = rank_quick_open_candidates(&matches, &self.query, QUICK_OPEN_LIMIT);
                self.active_index = 0;
                self.error = None;
            }
            Err(err) => {
                self.results.clear();
                self.error = Some(if err.is_empty() {
                    "Quick Open could not search this collection.".into()
                } else {
                    err
                });
            }
        }
    }

    fn select_active(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening || self.loading {
            return;
        }
        let Some(candidate) = self.results.get(index).cloned() else {
            return;
        };
        self.opening = true;
        self.error = None;
        cx.notify();
        match (self.on_open)(candidate) {
            Ok(true) => {
                let on_close = self.on_close.clone();
                window.defer(cx, move |window, cx| on_close(window, cx));
            }
            Ok(false) => {
                self.error = Some(
                    "The current draft could not be saved, so this note stayed closed.".into(),
                );
            }
            Err(err) => {
                self.error = Some(if err.is_empty() {
                    "Could not open this note.".into()
                } else {
                    err
                });
            }
        }
        self.opening = false;
        cx.notify();
    }
}

impl Render for QuickOpenDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count_label = if self.loading {
            "Searching…".to_string()
        } else {
            format!("{} notes", self.results.len())
        };
        let heading_label = if self.query.trim().is_empty() {
            "Notes in this collection"
        } else {
            "Matching notes"
        };

        div()
            .w_full()
            .max_w(px(680.0))
            .h(px(540.0))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if this.opening {
                    if matches!(key, "escape" | "enter" | "up" | "down") {
                        cx.stop_propagation();
                    }
                    return;
                }
                match key {
                    "down" => {
                        cx.stop_propagation();
                        if !this.results.is_empty() {
                            this.active_index = (this.active_index + 1).min(this.results.len() - 1);
                            cx.notify();
                        }
                    }
                    "up" => {
                        cx.stop_propagation();
                        this.active_index = this.active_index.saturating_sub(1);
                        cx.notify();
                    }
                    "enter" => {
                        cx.stop_propagation();
                        this.select_active(this.active_index, window, cx);
                    }
                    "escape" => {
                        cx.stop_propagation();
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                    _ => {}
                }
            }))
            // Header
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Quick Open"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Find a note by its name in this collection."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Ctrl P"),
                            )
                            .child(
                                Button::new("qo-close")
                                    .ghost()
                                    .small()
                                    .icon(IconName::X)
                                    .disabled(self.opening)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if !this.opening {
                                            let on_close = this.on_close.clone();
                                            window
                                                .defer(cx, move |window, cx| on_close(window, cx));
                                        }
                                    })),
                            ),
                    ),
            )
            // Query input
            .child(
                Input::new(&self.input)
                    .prefix(Icon::new(IconName::Search).text_color(theme.muted_foreground))
                    .cleanable(true)
                    .disabled(self.opening),
            )
            // Label row
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(heading_label)
                    .child(count_label),
            )
            // Results
            .child(
                div()
                    .id("search-results-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.results.iter().enumerate().map(|(ix, item)| {
                        let active = ix == self.active_index;
                        let icon = if item.entry_type == "folder-ref" {
                            IconName::Folder
                        } else {
                            IconName::FileText
                        };
                        div()
                            .id(SharedString::from(format!("qo-row-{ix}")))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .min_h(px(54.0))
                            .rounded_md()
                            .border_1()
                            .border_color(if active {
                                theme.border
                            } else {
                                theme.background
                            })
                            .when(active, |row| row.bg(theme.accent))
                            .hover(|s| s.bg(theme.list_hover))
                            .cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if !this.opening && this.active_index != ix {
                                    this.active_index = ix;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_active(ix, window, cx);
                            }))
                            .child(
                                Icon::new(icon)
                                    .size(px(14.0))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(SharedString::from(item.display_name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(SharedString::from(item.path.clone())),
                                    ),
                            )
                            .when(active, |row| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("↵"),
                                )
                            })
                    }))
                    .when(self.loading, |list| {
                        list.child(
                            div()
                                .p_3()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Searching names…"),
                        )
                    })
                    .when(
                        !self.loading && self.error.is_none() && self.results.is_empty(),
                        |list| {
                            let msg = if self.query.trim().is_empty() {
                                "No notes in this collection yet."
                            } else {
                                "No matching notes."
                            };
                            list.child(
                                div()
                                    .p_3()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(msg),
                            )
                        },
                    ),
            )
            .when_some(self.error.clone(), |this, err| {
                this.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.danger)
                        .text_xs()
                        .text_color(theme.danger)
                        .child(err),
                )
            })
            .when(self.opening, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Saving current draft and opening note…"),
                )
            })
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .gap_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("↑ ↓ Navigate")
                    .child("Enter Open note")
                    .child("Esc Close"),
            )
    }
}

/// `ContentSearchDialog` (`Ctrl+Shift+F`, 300ms debounce, page size 20, snippet highlighting, pagination).
pub struct ContentSearchDialog {
    query: String,
    page: Option<ContentSearchPage>,
    offset: usize,
    active_index: usize,
    loading: bool,
    opening: bool,
    error: Option<String>,
    generation: u64,
    _debounce_task: Option<Task<()>>,
    input: Entity<InputState>,
    search_fn: Rc<dyn Fn(&str, usize, usize) -> Result<ContentSearchPage, String>>,
    on_open: Rc<dyn Fn(ContentSearchMatch) -> Result<bool, String>>,
    on_close: Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>,
    _sub: Subscription,
}

impl ContentSearchDialog {
    pub fn new(
        initial_query: Option<String>,
        search_fn: impl Fn(&str, usize, usize) -> Result<ContentSearchPage, String> + 'static,
        on_open: impl Fn(ContentSearchMatch) -> Result<bool, String> + 'static,
        on_close: impl Fn(&mut Window, &mut gpui_kit::App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = initial_query.unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search note contents…")
                .default_value(initial.clone())
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        let sub = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && !this.opening {
                this.query = input.read(cx).value().to_string();
                this.offset = 0;
                this.schedule_search(0, cx);
            }
        });
        let mut this = Self {
            query: initial.clone(),
            page: None,
            offset: 0,
            active_index: 0,
            loading: false,
            opening: false,
            error: None,
            generation: 0,
            _debounce_task: None,
            input,
            search_fn: Rc::new(search_fn),
            on_open: Rc::new(on_open),
            on_close: Rc::new(on_close),
            _sub: sub,
        };
        if !initial.trim().is_empty() {
            this.run_search_now(0);
        }
        this
    }

    fn schedule_search(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.page = None;
        self.active_index = 0;
        self.error = None;
        if self.query.trim().is_empty() {
            self.loading = false;
            cx.notify();
            return;
        }
        self.loading = true;
        cx.notify();
        self._debounce_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(CONTENT_SEARCH_DEBOUNCE_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.run_search_now(offset);
                    cx.notify();
                }
            });
        }));
    }

    fn run_search_now(&mut self, offset: usize) {
        self.loading = false;
        let q = self.query.trim();
        if q.is_empty() {
            self.page = None;
            return;
        }
        match (self.search_fn)(q, offset, CONTENT_SEARCH_PAGE_SIZE) {
            Ok(page) => {
                self.offset = page.offset;
                self.page = Some(page);
                self.active_index = 0;
                self.error = None;
            }
            Err(err) => {
                self.page = None;
                self.error = Some(if err.is_empty() {
                    "Content search is unavailable.".into()
                } else {
                    err
                });
            }
        }
    }

    fn change_page(&mut self, next_offset: usize, cx: &mut Context<Self>) {
        if self.opening || self.loading || self.query.trim().is_empty() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.page = None;
        self.loading = true;
        self.run_search_now(next_offset);
        cx.notify();
    }

    fn select_active(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening || self.loading {
            return;
        }
        let Some(item) = self
            .page
            .as_ref()
            .and_then(|p| p.results.get(index))
            .cloned()
        else {
            return;
        };
        self.opening = true;
        self.error = None;
        cx.notify();
        match (self.on_open)(item) {
            Ok(true) => {
                let on_close = self.on_close.clone();
                window.defer(cx, move |window, cx| on_close(window, cx));
            }
            Ok(false) => {
                self.error = Some(
                    "The current draft could not be saved, so this result stayed closed.".into(),
                );
            }
            Err(err) => {
                self.error = Some(if err.is_empty() {
                    "Could not open this note.".into()
                } else {
                    err
                });
            }
        }
        self.opening = false;
        cx.notify();
    }
}

impl Render for ContentSearchDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let results = self
            .page
            .as_ref()
            .map(|p| p.results.as_slice())
            .unwrap_or(&[]);

        div()
            .w_full()
            .max_w(px(820.0))
            .h(px(720.0))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if this.opening {
                    if matches!(key, "escape" | "enter" | "up" | "down") {
                        cx.stop_propagation();
                    }
                    return;
                }
                let count = this.page.as_ref().map(|p| p.results.len()).unwrap_or(0);
                match key {
                    "down" => {
                        cx.stop_propagation();
                        if count > 0 {
                            this.active_index = (this.active_index + 1).min(count - 1);
                            cx.notify();
                        }
                    }
                    "up" => {
                        cx.stop_propagation();
                        this.active_index = this.active_index.saturating_sub(1);
                        cx.notify();
                    }
                    "enter" => {
                        cx.stop_propagation();
                        this.select_active(this.active_index, window, cx);
                    }
                    "escape" => {
                        cx.stop_propagation();
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                    _ => {}
                }
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Search note contents"),
                            )
                            .child(
                                div().text_xs().text_color(theme.muted_foreground).child(
                                    "Find a word or phrase across notes in this collection.",
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Ctrl Shift F"),
                            )
                            .child(
                                Button::new("cs-close")
                                    .ghost()
                                    .small()
                                    .icon(IconName::X)
                                    .disabled(self.opening)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if !this.opening {
                                            let on_close = this.on_close.clone();
                                            window
                                                .defer(cx, move |window, cx| on_close(window, cx));
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                Input::new(&self.input)
                    .prefix(Icon::new(IconName::Search).text_color(theme.muted_foreground))
                    .cleanable(true)
                    .disabled(self.opening),
            )
            .child(
                div()
                    .id("search-results-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(results.iter().enumerate().map(|(ix, item)| {
                        let active = ix == self.active_index;
                        let (before, matched, after) = split_utf16_snippet_highlight(
                            &item.snippet,
                            item.match_start_utf16,
                            item.match_end_utf16,
                        );
                        div()
                            .id(SharedString::from(format!("cs-row-{ix}")))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .border_1()
                            .border_color(if active {
                                theme.border
                            } else {
                                theme.background
                            })
                            .when(active, |row| row.bg(theme.accent))
                            .hover(|s| s.bg(theme.list_hover))
                            .cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if !this.opening && this.active_index != ix {
                                    this.active_index = ix;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_active(ix, window, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(SharedString::from(item.display_name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("line {}", item.line_number)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(SharedString::from(item.path.clone())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(before)
                                    .child(
                                        div()
                                            .bg(theme.primary.alpha(0.26))
                                            .text_color(theme.foreground)
                                            .rounded_sm()
                                            .child(matched),
                                    )
                                    .child(after),
                            )
                    }))
                    .when(self.loading, |list| {
                        list.child(
                            div()
                                .p_3()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Searching note files in the background…"),
                        )
                    })
                    .when(
                        !self.loading
                            && self.error.is_none()
                            && !self.query.trim().is_empty()
                            && results.is_empty(),
                        |list| {
                            list.child(
                                div()
                                    .p_3()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("No matches in the searched notes."),
                            )
                        },
                    )
                    .when(!self.loading && self.query.trim().is_empty(), |list| {
                        list.child(
                            div()
                                .p_3()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Type a phrase to search note contents."),
                        )
                    }),
            )
            .when_some(self.page.clone(), |this, page| {
                let mut status = format!("Searched {} Markdown files", page.scanned_files);
                if page.skipped_files > 0 {
                    status.push_str(&format!(
                        "; {} unavailable or too large",
                        page.skipped_files
                    ));
                }
                if page.truncated {
                    status.push_str("; the scan reached its safety limit");
                }
                status.push_str(&format!(". {} matches.", page.total));
                this.child(
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(status),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    Button::new("cs-prev")
                                        .ghost()
                                        .small()
                                        .label("Previous")
                                        .disabled(self.opening || self.loading || self.offset == 0)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.change_page(
                                                this.offset
                                                    .saturating_sub(CONTENT_SEARCH_PAGE_SIZE),
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("cs-next")
                                        .ghost()
                                        .small()
                                        .label("Next")
                                        .disabled(self.opening || self.loading || !page.has_more)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.change_page(
                                                this.offset + CONTENT_SEARCH_PAGE_SIZE,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
            })
            .when_some(self.error.clone(), |this, err| {
                this.child(
                    div()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.danger)
                        .text_xs()
                        .text_color(theme.danger)
                        .child(err),
                )
            })
            .when(self.opening, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Saving current draft and opening note…"),
                )
            })
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .gap_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("↑ ↓ Navigate")
                    .child("Enter Open result")
                    .child("Esc Close"),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, name: &str, path: &str) -> QuickOpenCandidate {
        QuickOpenCandidate {
            entry_id: id.into(),
            display_name: name.into(),
            path: path.into(),
            entry_type: "file".into(),
        }
    }

    #[test]
    fn quick_open_ranks_exact_prefix_substring_and_fuzzy() {
        let items = vec![
            cand("1", "Notes About Design", "/a/notes-design.md"),
            cand("2", "Design", "/b/design.md"),
            cand("3", "Designer Guide", "/c/guide.md"),
            cand("4", "D_s_g_n", "/d/dsgn.md"),
        ];
        let ranked = rank_quick_open_candidates(&items, "design", QUICK_OPEN_LIMIT);
        assert_eq!(ranked[0].entry_id, "2");
        assert_eq!(ranked[1].entry_id, "3");
        assert_eq!(ranked[2].entry_id, "1");
    }

    #[test]
    fn quick_open_respects_limit() {
        let items: Vec<_> = (0..60)
            .map(|i| cand(&i.to_string(), &format!("Note {i}"), &format!("/{i}.md")))
            .collect();
        let ranked = rank_quick_open_candidates(&items, "", QUICK_OPEN_LIMIT);
        assert_eq!(ranked.len(), 40);
    }

    #[test]
    fn utf16_snippet_highlight_handles_ascii_and_unicode() {
        let (b, m, a) = split_utf16_snippet_highlight("Hello 😀 world", 9, 14);
        assert_eq!(b, "Hello 😀 ");
        assert_eq!(m, "world");
        assert_eq!(a, "");

        let (b2, m2, a2) = split_utf16_snippet_highlight("short", 99, 120);
        assert_eq!((b2.as_str(), m2.as_str(), a2.as_str()), ("short", "", ""));
    }
}
