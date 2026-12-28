use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{
    Input, InputEvent, InputState, NumberInput, NumberInputEvent, StepAction, Textarea,
    TextareaState,
};
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};
use tauri_app_lib::settings::{CustomFont, CustomTheme, Settings, ThemePalette};
use tauri_app_lib::theme_io::ImportedThemeFont;

use super::engine::{
    DEFAULT_BODY_FONTS, DEFAULT_DARK_ACCENT, DEFAULT_FONT_SCALE, DEFAULT_LIGHT_ACCENT,
    DEFAULT_LINE_HEIGHT, DEFAULT_MONO_FONTS, DEFAULT_SIZE_H1, DEFAULT_SIZE_H2, DEFAULT_SIZE_H3,
    DEFAULT_SIZE_H4, MAX_NOTE_WIDTH, MAX_TAB_WIDTH, MIN_FONT_SCALE, MIN_LINE_HEIGHT,
    MIN_NOTE_WIDTH, MIN_TAB_WIDTH, STEP_FONT_SCALE, STEP_LINE_HEIGHT, STEP_NOTE_WIDTH,
    STEP_TAB_WIDTH, apply_palette, builtin_themes, capture_theme, clamp_note_width,
    clamp_tab_width, effective_is_dark, find_duplicate_themes, hsla_from_css,
    normalize_accent_color, reset_settings_preserving_library, stable_settings_key,
    step_setting_value, use_default_theme, validate_settings,
};

/// Curated one-click accent presets shown in Settings → Theme & Colors.
const QUICK_ACCENT_SWATCHES: &[(&str, &str)] = &[
    ("Indigo", "#6366f1"),
    ("Blue", "#3b82f6"),
    ("Cyan", "#06b6d4"),
    ("Emerald", "#10b981"),
    ("Amber", "#f59e0b"),
    ("Coral", "#f97316"),
    ("Rose", "#f43f5e"),
    ("Violet", "#8b5cf6"),
];

/// Top-level Settings categories. Intentionally excludes Shortcuts per `TASK-004`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Behavior,
    Templates,
}

impl SettingsTab {
    pub const ALL: &'static [SettingsTab] = &[
        SettingsTab::Appearance,
        SettingsTab::Behavior,
        SettingsTab::Templates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Behavior => "Behavior",
            SettingsTab::Templates => "Templates",
        }
    }
}

/// Sub-sections within the `Appearance` tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppearanceSection {
    #[default]
    Theme,
    Typography,
}

impl AppearanceSection {
    pub fn label(self) -> &'static str {
        match self {
            AppearanceSection::Theme => "Theme",
            AppearanceSection::Typography => "Typography",
        }
    }
}

/// Selectable theme item with color swatches for GPUI `Select`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeOptionItem {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub swatches: Vec<String>,
}

impl SearchableListItem for ThemeOptionItem {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.name.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.id
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(SharedString::from(self.name.clone()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(SharedString::from(self.detail.clone())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(self.swatches.iter().map(|hex| {
                        let color = hsla_from_css(hex, cx.theme().primary);
                        div()
                            .size(px(11.0))
                            .rounded_full()
                            .bg(color)
                            .border_1()
                            .border_color(border)
                    })),
            )
    }
}

/// Simple string select item for fonts, layout, weight, style, and replacement target pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimpleOption {
    pub value: String,
    pub label: String,
}

impl SearchableListItem for SimpleOption {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.label.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

/// Global custom template record with revision-CAS tracking (`TASK-118`/`TASK-120`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomTemplateRecord {
    pub id: String,
    pub name: String,
    pub content: String,
    pub revision: u64,
}

/// Result kinds returned by template CRUD operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateOpOutcome {
    Created(CustomTemplateRecord),
    Updated(CustomTemplateRecord),
    Renamed(CustomTemplateRecord),
    Replaced(CustomTemplateRecord),
    Deleted {
        id: String,
    },
    ConflictCreate {
        existing: CustomTemplateRecord,
    },
    ConflictRename {
        source: CustomTemplateRecord,
        target: CustomTemplateRecord,
    },
    Stale,
}

/// Pending confirmation prompt capturing the exact revisions reviewed by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateConfirmation {
    Overwrite {
        target: CustomTemplateRecord,
        content: String,
    },
    RenameReplace {
        source: CustomTemplateRecord,
        target: CustomTemplateRecord,
    },
    Delete {
        target: CustomTemplateRecord,
    },
}

impl TemplateConfirmation {
    pub fn title(&self) -> &'static str {
        match self {
            TemplateConfirmation::Delete { .. } => "Delete template permanently?",
            TemplateConfirmation::Overwrite { .. } | TemplateConfirmation::RenameReplace { .. } => {
                "Replace existing template?"
            }
        }
    }

    pub fn confirm_label(&self) -> &'static str {
        match self {
            TemplateConfirmation::Delete { .. } => "Delete permanently",
            TemplateConfirmation::Overwrite { .. } | TemplateConfirmation::RenameReplace { .. } => {
                "Confirm replacement"
            }
        }
    }

    pub fn body(&self) -> String {
        match self {
            TemplateConfirmation::Delete { target } => format!(
                "Permanently delete “{}”? This cannot be undone.",
                target.name
            ),
            TemplateConfirmation::Overwrite { target, .. } => format!(
                "Replace “{}” with the selected Markdown source?",
                target.name
            ),
            TemplateConfirmation::RenameReplace { source, target } => format!(
                "Replace “{}” with “{}” and remove the original?",
                target.name, source.name
            ),
        }
    }

    pub fn preview_content(&self) -> &str {
        match self {
            TemplateConfirmation::Delete { target }
            | TemplateConfirmation::Overwrite { target, .. }
            | TemplateConfirmation::RenameReplace { target, .. } => &target.content,
        }
    }
}

/// Pure state machine for immediate-save custom templates (unit-testable without a window).
#[derive(Debug, Clone, Default)]
pub struct TemplateManagerState {
    pub templates: Vec<CustomTemplateRecord>,
    pub selected_id: Option<String>,
    pub name: String,
    pub content: String,
    pub pending: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub confirmation: Option<TemplateConfirmation>,
    pub selection_mode: bool,
}

impl TemplateManagerState {
    pub fn selected(&self) -> Option<&CustomTemplateRecord> {
        let id = self.selected_id.as_deref()?;
        self.templates.iter().find(|t| t.id == id)
    }

    pub fn choose(&mut self, template: Option<CustomTemplateRecord>) {
        if let Some(t) = template {
            self.selected_id = Some(t.id);
            self.name = t.name;
            self.content = t.content;
        } else {
            self.selected_id = None;
            self.name.clear();
            if !self.selection_mode {
                self.content.clear();
            }
        }
        self.error = None;
        self.notice = None;
    }

    pub fn mark_stale(&mut self) {
        self.confirmation = None;
        self.error = Some(
            "This template changed or was deleted. Review the latest version before trying again. Your draft is kept."
                .into(),
        );
    }

    pub fn apply_outcome(&mut self, outcome: TemplateOpOutcome) {
        self.pending = false;
        match outcome {
            TemplateOpOutcome::Created(record) | TemplateOpOutcome::Replaced(record) => {
                self.upsert_local(record);
                self.confirmation = None;
                self.choose(None);
                self.notice = Some("Template saved.".into());
            }
            TemplateOpOutcome::Updated(record) => {
                let id = record.id.clone();
                self.upsert_local(record);
                self.selected_id = Some(id);
                self.notice = Some("Template saved.".into());
            }
            TemplateOpOutcome::Renamed(record) => {
                let id = record.id.clone();
                self.upsert_local(record);
                self.selected_id = Some(id);
                self.notice = Some("Template renamed.".into());
            }
            TemplateOpOutcome::Deleted { id } => {
                self.templates.retain(|t| t.id != id);
                self.confirmation = None;
                self.choose(None);
                self.notice = Some("Template saved.".into());
            }
            TemplateOpOutcome::ConflictCreate { existing } => {
                self.confirmation = Some(TemplateConfirmation::Overwrite {
                    target: existing,
                    content: self.content.clone(),
                });
            }
            TemplateOpOutcome::ConflictRename { source, target } => {
                self.confirmation = Some(TemplateConfirmation::RenameReplace { source, target });
            }
            TemplateOpOutcome::Stale => self.mark_stale(),
        }
    }

    pub fn take_confirmation(&mut self) -> Option<TemplateConfirmation> {
        // Always consume the prompt before dispatch; retries require a fresh review.
        self.confirmation.take()
    }

    fn upsert_local(&mut self, record: CustomTemplateRecord) {
        if let Some(existing) = self.templates.iter_mut().find(|t| t.id == record.id) {
            *existing = record;
        } else {
            self.templates.push(record);
        }
        self.templates.sort_by_key(|a| a.name.to_lowercase());
    }
}

/// Callback hooks allowing the shell/application layer to wire template persistence.
#[derive(Clone, Default)]
pub struct TemplateCallbacks {
    pub on_list: Option<Rc<dyn Fn() -> Result<Vec<CustomTemplateRecord>, String>>>,
    pub on_create: Option<Rc<dyn Fn(String, String) -> Result<TemplateOpOutcome, String>>>,
    pub on_update: Option<Rc<dyn Fn(String, u64, String) -> Result<TemplateOpOutcome, String>>>,
    pub on_overwrite:
        Option<Rc<dyn Fn(String, u64, String, bool) -> Result<TemplateOpOutcome, String>>>,
    pub on_rename: Option<Rc<dyn Fn(String, u64, String) -> Result<TemplateOpOutcome, String>>>,
    pub on_replace_from_rename: Option<
        Rc<dyn Fn(String, u64, String, u64, String, bool) -> Result<TemplateOpOutcome, String>>,
    >,
    pub on_delete: Option<Rc<dyn Fn(String, u64, bool) -> Result<TemplateOpOutcome, String>>>,
}

/// Immediate-save global custom templates manager view (used inside `SettingsView` and `SaveSelectionTemplateDialog`).
pub struct TemplateManagerView {
    pub state: TemplateManagerState,
    callbacks: TemplateCallbacks,
    name_input: Entity<InputState>,
    content_input: Entity<TextareaState>,
    on_close_after_selection: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    on_pending_change: Option<Rc<dyn Fn(bool, &mut App)>>,
    _subs: Vec<Subscription>,
}

impl TemplateManagerView {
    pub fn new(
        selection_content: Option<String>,
        callbacks: TemplateCallbacks,
        on_close_after_selection: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
        on_pending_change: Option<Rc<dyn Fn(bool, &mut App)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selection_mode = selection_content.is_some();
        let initial_content = selection_content.unwrap_or_default();
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Template name"));
        let content_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Markdown template source…")
                .default_value(initial_content.clone())
        });

        let name_sub = cx.subscribe(&name_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.state.name = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        let content_sub = cx.subscribe(&content_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.state.content = input.read(cx).value().to_string();
                cx.notify();
            }
        });

        let mut state = TemplateManagerState {
            content: initial_content,
            selection_mode,
            ..Default::default()
        };
        if let Some(list_fn) = &callbacks.on_list {
            match list_fn() {
                Ok(items) => state.templates = items,
                Err(err) => state.error = Some(err),
            }
        }

        Self {
            state,
            callbacks,
            name_input,
            content_input,
            on_close_after_selection,
            on_pending_change,
            _subs: vec![name_sub, content_sub],
        }
    }

    fn set_pending(&mut self, pending: bool, cx: &mut Context<Self>) {
        self.state.pending = pending;
        if let Some(cb) = &self.on_pending_change {
            cb(pending, cx);
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(list_fn) = self.callbacks.on_list.clone() else {
            return;
        };
        self.set_pending(true, cx);
        match list_fn() {
            Ok(items) => {
                self.state.templates = items;
                self.state.error = None;
            }
            Err(err) => self.state.error = Some(err),
        }
        self.set_pending(false, cx);
    }

    fn apply_and_sync_inputs(
        &mut self,
        outcome: TemplateOpOutcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_success = matches!(
            outcome,
            TemplateOpOutcome::Created(_)
                | TemplateOpOutcome::Updated(_)
                | TemplateOpOutcome::Renamed(_)
                | TemplateOpOutcome::Replaced(_)
                | TemplateOpOutcome::Deleted { .. }
        );
        let is_stale = matches!(outcome, TemplateOpOutcome::Stale);
        self.state.apply_outcome(outcome);
        if is_stale && let Some(list_fn) = self.callbacks.on_list.clone() {
            // Per spec §2.4: refresh library on stale revision while keeping user's draft intact.
            if let Ok(items) = list_fn() {
                self.state.templates = items;
            }
        }
        let name_val = self.state.name.clone();
        let content_val = self.state.content.clone();
        self.name_input
            .update(cx, |s, cx| s.set_value(name_val, window, cx));
        if !self.state.selection_mode {
            self.content_input
                .update(cx, |s, cx| s.set_value(content_val, window, cx));
        }
        if is_success
            && self.state.selection_mode
            && let Some(cb) = self.on_close_after_selection.clone()
        {
            window.defer(cx, move |window, cx| cb(window, cx));
        }
        cx.notify();
    }

    fn run_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirmation) = self.state.take_confirmation() else {
            return;
        };
        self.set_pending(true, cx);
        let result = match confirmation {
            TemplateConfirmation::Delete { target } => self
                .callbacks
                .on_delete
                .as_ref()
                .map(|cb| cb(target.id, target.revision, true)),
            TemplateConfirmation::Overwrite { target, content } => self
                .callbacks
                .on_overwrite
                .as_ref()
                .map(|cb| cb(target.id, target.revision, content, true)),
            TemplateConfirmation::RenameReplace { source, target } => {
                self.callbacks.on_replace_from_rename.as_ref().map(|cb| {
                    cb(
                        source.id,
                        source.revision,
                        target.id,
                        target.revision,
                        target.name,
                        true,
                    )
                })
            }
        };
        match result {
            Some(Ok(outcome)) => self.apply_and_sync_inputs(outcome, window, cx),
            Some(Err(err)) => self.state.error = Some(err),
            None => {
                self.state.error = Some("Template persistence handler is not connected.".into())
            }
        }
        self.set_pending(false, cx);
    }
}

impl Render for TemplateManagerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let locked = self.state.pending || self.state.confirmation.is_some();
        let has_selected = self.state.selected().is_some();
        let name_empty = self.state.name.trim().is_empty();
        let template_count = self.state.templates.len();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Global templates are shared across every collection and save immediately. Insert anywhere with /name or /template:name."),
            )
            .when_some(self.state.error.clone(), |this, err| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.danger)
                        .bg(theme.danger.alpha(0.12))
                        .text_xs()
                        .text_color(theme.danger)
                        .child(err),
                )
            })
            .when_some(self.state.notice.clone(), |this, notice| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(theme.success.alpha(0.4))
                        .bg(theme.success.alpha(0.1))
                        .text_xs()
                        .text_color(theme.success)
                        .child(notice),
                )
            })
            .when(!self.state.selection_mode, |this| {
                this.child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                .child("Saved Templates"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(1.0))
                                                .rounded_full()
                                                .bg(theme.background)
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(SharedString::from(format!("{template_count}"))),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new("tpl-refresh")
                                                .ghost()
                                                .small()
                                                .icon(IconName::RefreshCw)
                                                .tooltip("Refresh library")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                                        )
                                        .child(
                                            Button::new("tpl-new")
                                                .outline()
                                                .small()
                                                .icon(IconName::Plus)
                                                .label("New")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.state.choose(None);
                                                    this.name_input.update(cx, |s, cx| s.set_value("", window, cx));
                                                    this.content_input.update(cx, |s, cx| s.set_value("", window, cx));
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("tpl-list")
                                .flex()
                                .flex_col()
                                .gap_1()
                                .max_h(px(164.0))
                                .overflow_y_scroll()
                                .p_1()
                                .rounded_lg()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .when(self.state.templates.is_empty(), |list| {
                                    list.child(
                                        div()
                                            .py_4()
                                            .text_center()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("No custom templates yet. Create one below."),
                                    )
                                })
                                .children(self.state.templates.iter().map(|tpl| {
                                    let is_active =
                                        self.state.selected_id.as_deref() == Some(tpl.id.as_str());
                                    let cloned = tpl.clone();
                                    Button::new(SharedString::from(format!("tpl-item-{}", tpl.id)))
                                        .ghost()
                                        .small()
                                        .w_full()
                                        .label(tpl.name.clone())
                                        .disabled(locked)
                                        .when(is_active, |b| {
                                            b.bg(theme.accent).text_color(theme.accent_foreground)
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.state.choose(Some(cloned.clone()));
                                            let n = this.state.name.clone();
                                            let c = this.state.content.clone();
                                            this.name_input
                                                .update(cx, |s, cx| s.set_value(n, window, cx));
                                            this.content_input
                                                .update(cx, |s, cx| s.set_value(c, window, cx));
                                            cx.notify();
                                        }))
                                })),
                        ),
                )
            })
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(if has_selected {
                                "Edit Template"
                            } else {
                                "Create Template"
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Template name"),
                            )
                            .child(Input::new(&self.name_input).disabled(locked)),
                    )
                    .child(if self.state.selection_mode {
                        div()
                            .id("tpl-preview")
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .max_h(px(220.0))
                            .overflow_y_scroll()
                            .font_family(theme.mono_font_family.clone())
                            .text_xs()
                            .child(SharedString::from(self.state.content.clone()))
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Markdown source"),
                            )
                            .child(Textarea::new(&self.content_input).h(px(176.0)).disabled(locked))
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .pt_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(!has_selected, |row| {
                                        row.child(
                                            Button::new("tpl-save")
                                                .primary()
                                                .small()
                                                .label("Save template")
                                                .disabled(locked || name_empty)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let Some(cb) = this.callbacks.on_create.clone()
                                                    else {
                                                        this.state.error = Some(
                                                            "Template persistence handler is not connected."
                                                                .into(),
                                                        );
                                                        cx.notify();
                                                        return;
                                                    };
                                                    this.set_pending(true, cx);
                                                    match cb(
                                                        this.state.name.clone(),
                                                        this.state.content.clone(),
                                                    ) {
                                                        Ok(outcome) => this
                                                            .apply_and_sync_inputs(
                                                                outcome, window, cx,
                                                            ),
                                                        Err(err) => this.state.error = Some(err),
                                                    }
                                                    this.set_pending(false, cx);
                                                })),
                                        )
                                    })
                                    .when(has_selected, |row| {
                                        row.child(
                                            Button::new("tpl-save-content")
                                                .primary()
                                                .small()
                                                .label("Save content")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let Some(tpl) = this.state.selected().cloned()
                                                    else {
                                                        return;
                                                    };
                                                    let Some(cb) = this.callbacks.on_update.clone()
                                                    else {
                                                        this.state.error = Some(
                                                            "Template persistence handler is not connected."
                                                                .into(),
                                                        );
                                                        cx.notify();
                                                        return;
                                                    };
                                                    this.set_pending(true, cx);
                                                    match cb(
                                                        tpl.id,
                                                        tpl.revision,
                                                        this.state.content.clone(),
                                                    ) {
                                                        Ok(outcome) => this
                                                            .apply_and_sync_inputs(
                                                                outcome, window, cx,
                                                            ),
                                                        Err(err) => this.state.error = Some(err),
                                                    }
                                                    this.set_pending(false, cx);
                                                })),
                                        )
                                        .child(
                                            Button::new("tpl-rename")
                                                .outline()
                                                .small()
                                                .label("Rename")
                                                .disabled(locked || name_empty)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let Some(tpl) = this.state.selected().cloned()
                                                    else {
                                                        return;
                                                    };
                                                    let Some(cb) = this.callbacks.on_rename.clone()
                                                    else {
                                                        this.state.error = Some(
                                                            "Template persistence handler is not connected."
                                                                .into(),
                                                        );
                                                        cx.notify();
                                                        return;
                                                    };
                                                    this.set_pending(true, cx);
                                                    match cb(
                                                        tpl.id,
                                                        tpl.revision,
                                                        this.state.name.clone(),
                                                    ) {
                                                        Ok(outcome) => this
                                                            .apply_and_sync_inputs(
                                                                outcome, window, cx,
                                                            ),
                                                        Err(err) => this.state.error = Some(err),
                                                    }
                                                    this.set_pending(false, cx);
                                                })),
                                        )
                                    }),
                            )
                            .when(has_selected, |row| {
                                row.child(
                                    Button::new("tpl-delete")
                                        .danger()
                                        .small()
                                        .icon(IconName::Trash)
                                        .label("Delete")
                                        .disabled(locked)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(target) = this.state.selected().cloned() {
                                                this.state.confirmation =
                                                    Some(TemplateConfirmation::Delete { target });
                                                cx.notify();
                                            }
                                        })),
                                )
                            }),
                    ),
            )
            .when_some(self.state.confirmation.clone(), |this, confirm| {
                this.child(
                    div()
                        .p_4()
                        .rounded_xl()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(confirm.title()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(confirm.body()),
                        )
                        .child(
                            div()
                                .id("tpl-confirm-preview")
                                .p_2()
                                .max_h(px(160.0))
                                .overflow_y_scroll()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .font_family(theme.mono_font_family.clone())
                                .text_xs()
                                .child(SharedString::from(confirm.preview_content().to_string())),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    Button::new("tpl-confirm-cancel")
                                        .outline()
                                        .small()
                                        .label("Cancel")
                                        .disabled(self.state.pending)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.state.confirmation = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("tpl-confirm-ok")
                                        .primary()
                                        .small()
                                        .label(confirm.confirm_label())
                                        .disabled(self.state.pending)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.run_confirmed(window, cx);
                                        })),
                                ),
                        ),
                )
            })
    }
}

/// Callback hooks for applying settings, managing fonts, and importing/exporting themes.
#[derive(Clone, Default)]
pub struct SettingsCallbacks {
    pub on_apply: Option<
        Rc<
            dyn Fn(
                Settings,
                HashMap<String, PathBuf>,
                HashMap<String, ImportedThemeFont>,
            ) -> Result<Settings, String>,
        >,
    >,
    pub on_applied: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_pending_change: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    pub on_close: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    pub on_pick_font: Option<Rc<dyn Fn() -> Option<PathBuf>>>,
    pub on_export_theme: Option<Rc<dyn Fn(&Settings) -> Result<(), String>>>,
    pub on_import_theme:
        Option<Rc<dyn Fn() -> Result<Option<(Settings, Vec<ImportedThemeFont>)>, String>>>,
    pub templates: TemplateCallbacks,
}

/// Pending duplicate-color or replace-target modal state inside `ThemeManager`.
#[derive(Debug, Clone)]
enum ThemeModalState {
    Replace {
        target_id: String,
    },
    Duplicate {
        name: String,
        palette: Box<ThemePalette>,
        matches: Vec<(String, String)>,
        target_id: String,
    },
}

/// Slide-over Settings drawer view (`Appearance`, `Behavior`, `Templates`; NO Shortcuts tab).
pub struct SettingsView {
    pub active_tab: SettingsTab,
    pub appearance_section: AppearanceSection,
    pub baseline: Settings,
    pub draft: Settings,
    pub system_is_dark: bool,
    pub editing_colors: bool,
    pub is_applying: bool,
    pub is_long_op_pending: bool,
    pub apply_error: Option<String>,
    pub theme_message: Option<String>,
    theme_modal: Option<ThemeModalState>,

    // Staged fonts committed only on Apply
    pending_font_sources: HashMap<String, PathBuf>,
    pending_theme_fonts: HashMap<String, ImportedThemeFont>,
    importing_font: bool,
    import_font_path: Option<PathBuf>,
    import_font_error: Option<String>,
    import_font_weight: String,
    import_font_style: String,

    callbacks: SettingsCallbacks,
    theme_select: Entity<SelectState<SearchableVec<ThemeOptionItem>>>,
    body_font_select: Entity<SelectState<SearchableVec<SimpleOption>>>,
    mono_font_select: Entity<SelectState<SearchableVec<SimpleOption>>>,
    line_height_input: Entity<InputState>,
    font_scale_input: Entity<InputState>,
    note_width_slider: Entity<SliderState>,
    note_width_input: Entity<InputState>,
    tab_width_slider: Entity<SliderState>,
    tab_width_input: Entity<InputState>,
    syncing_controls: bool,
    accent_input: Entity<InputState>,
    theme_name_input: Entity<InputState>,
    font_family_input: Entity<InputState>,
    h1_input: Entity<InputState>,
    h2_input: Entity<InputState>,
    h3_input: Entity<InputState>,
    h4_input: Entity<InputState>,
    templates_view: Entity<TemplateManagerView>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        initial: Settings,
        system_is_dark: bool,
        callbacks: SettingsCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme_items = build_theme_options(&initial);
        let selected_theme_ix = initial
            .active_theme_id
            .as_deref()
            .and_then(|id| theme_items.iter().position(|t| t.id == id))
            .map(|row| gpui_kit::component::IndexPath::default().row(row));
        let theme_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(theme_items),
                selected_theme_ix,
                window,
                cx,
            )
        });

        let body_opts = build_font_options(
            DEFAULT_BODY_FONTS,
            &initial,
            initial.font_body.as_deref(),
            "System default",
        );
        let body_ix = initial
            .font_body
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|cur| body_opts.iter().position(|o| o.value == cur))
            .unwrap_or(0);
        let body_font_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(body_opts),
                Some(gpui_kit::component::IndexPath::default().row(body_ix)),
                window,
                cx,
            )
        });
        let mono_opts = build_font_options(
            DEFAULT_MONO_FONTS,
            &initial,
            initial.font_mono.as_deref(),
            "System monospace",
        );
        let mono_ix = initial
            .font_mono
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|cur| mono_opts.iter().position(|o| o.value == cur))
            .unwrap_or(0);
        let mono_font_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(mono_opts),
                Some(gpui_kit::component::IndexPath::default().row(mono_ix)),
                window,
                cx,
            )
        });

        let lh = initial.line_height.unwrap_or(DEFAULT_LINE_HEIGHT);
        let fs = if initial.font_scale.is_finite() && initial.font_scale > 0.0 {
            initial.font_scale
        } else {
            DEFAULT_FONT_SCALE
        };
        let nw = clamp_note_width(initial.note_width);
        let tw = clamp_tab_width(initial.tab_width);

        let line_height_input =
            cx.new(|cx| InputState::new(window, cx).default_value(format!("{lh}")));
        let font_scale_input =
            cx.new(|cx| InputState::new(window, cx).default_value(format!("{fs}")));
        let note_width_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_NOTE_WIDTH)
                .max(MAX_NOTE_WIDTH)
                .step(STEP_NOTE_WIDTH)
                .default_value(nw)
        });
        let note_width_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.0}–{:.0}", MIN_NOTE_WIDTH, MAX_NOTE_WIDTH))
                .default_value(format!("{nw:.0}"))
        });
        let tab_width_slider = cx.new(|_| {
            SliderState::new()
                .min(MIN_TAB_WIDTH)
                .max(MAX_TAB_WIDTH)
                .step(STEP_TAB_WIDTH)
                .default_value(tw)
        });
        let tab_width_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.0}–{:.0}", MIN_TAB_WIDTH, MAX_TAB_WIDTH))
                .default_value(format!("{tw:.0}"))
        });
        let accent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(if effective_is_dark(&initial, system_is_dark) {
                    DEFAULT_DARK_ACCENT
                } else {
                    DEFAULT_LIGHT_ACCENT
                })
                .default_value(initial.color_accent.clone().unwrap_or_default())
        });
        let theme_name_input = cx.new(|cx| InputState::new(window, cx).placeholder("My theme"));
        let font_family_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Fira Sans"));
        let h1_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.2}", DEFAULT_SIZE_H1 * fs))
                .default_value(initial.size_h1.map(|v| format!("{v}")).unwrap_or_default())
        });
        let h2_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.2}", DEFAULT_SIZE_H2 * fs))
                .default_value(initial.size_h2.map(|v| format!("{v}")).unwrap_or_default())
        });
        let h3_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.2}", DEFAULT_SIZE_H3 * fs))
                .default_value(initial.size_h3.map(|v| format!("{v}")).unwrap_or_default())
        });
        let h4_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("{:.2}", DEFAULT_SIZE_H4 * fs))
                .default_value(initial.size_h4.map(|v| format!("{v}")).unwrap_or_default())
        });

        let weak_self = cx.entity().downgrade();
        let on_pending_outer = callbacks.on_pending_change.clone();
        let templates_view = cx.new(|cx| {
            TemplateManagerView::new(
                None,
                callbacks.templates.clone(),
                None,
                Some(Rc::new(move |pending, cx| {
                    let _ = weak_self.update(cx, |this, cx| {
                        this.is_long_op_pending = pending;
                        cx.notify();
                    });
                    let _ = &on_pending_outer;
                })),
                window,
                cx,
            )
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &theme_select,
            window,
            |this, _, event: &SelectEvent<_>, window, cx| {
                if this.syncing_controls {
                    return;
                }
                let SelectEvent::Confirm(Some(id)) = event else {
                    return;
                };
                this.select_theme_id(id, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &body_font_select,
            window,
            |this, _, event: &SelectEvent<_>, window, cx| {
                if this.syncing_controls {
                    return;
                }
                let SelectEvent::Confirm(Some(val)) = event else {
                    return;
                };
                this.draft.font_body = (!val.is_empty()).then(|| val.clone());
                this.maybe_auto_apply(false, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &mono_font_select,
            window,
            |this, _, event: &SelectEvent<_>, window, cx| {
                if this.syncing_controls {
                    return;
                }
                let SelectEvent::Confirm(Some(val)) = event else {
                    return;
                };
                this.draft.font_mono = (!val.is_empty()).then(|| val.clone());
                this.maybe_auto_apply(false, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &line_height_input,
            window,
            |this, input, event: &NumberInputEvent, window, cx| {
                let current = this.draft.line_height.unwrap_or(DEFAULT_LINE_HEIGHT);
                let dir = match event {
                    NumberInputEvent::Step(StepAction::Increment) => 1,
                    NumberInputEvent::Step(StepAction::Decrement) => -1,
                };
                let next = step_setting_value(
                    current,
                    DEFAULT_LINE_HEIGHT,
                    MIN_LINE_HEIGHT,
                    STEP_LINE_HEIGHT,
                    dir,
                );
                this.draft.line_height = Some(next);
                this.with_syncing_controls(|_| {
                    input.update(cx, |s, cx| s.set_value(format!("{next}"), window, cx));
                });
                this.maybe_auto_apply(false, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &line_height_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.line_height = None;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.line_height = Some(v);
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &font_scale_input,
            window,
            |this, input, event: &NumberInputEvent, window, cx| {
                let current = this.draft.font_scale;
                let dir = match event {
                    NumberInputEvent::Step(StepAction::Increment) => 1,
                    NumberInputEvent::Step(StepAction::Decrement) => -1,
                };
                let next = step_setting_value(
                    current,
                    DEFAULT_FONT_SCALE,
                    MIN_FONT_SCALE,
                    STEP_FONT_SCALE,
                    dir,
                );
                this.draft.font_scale = next;
                this.with_syncing_controls(|_| {
                    input.update(cx, |s, cx| s.set_value(format!("{next}"), window, cx));
                });
                this.maybe_auto_apply(false, window, cx);
            },
        ));
        subs.push(cx.subscribe_in(
            &font_scale_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.font_scale = DEFAULT_FONT_SCALE;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.font_scale = v;
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &note_width_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                match event {
                    SliderEvent::Change(val) => {
                        let v = slider_scalar(val)
                            .clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH)
                            .round();
                        this.draft.note_width = Some(v);
                        this.with_syncing_controls(|this| {
                            this.note_width_input
                                .update(cx, |s, cx| s.set_value(format!("{v:.0}"), window, cx));
                        });
                        cx.notify();
                    }
                    SliderEvent::Release(val) => {
                        let v = slider_scalar(val)
                            .clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH)
                            .round();
                        this.draft.note_width = Some(v);
                        this.with_syncing_controls(|this| {
                            this.note_width_input
                                .update(cx, |s, cx| s.set_value(format!("{v:.0}"), window, cx));
                        });
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &note_width_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let raw = input.read(cx).value().to_string();
                        if let Some(v) = parse_px_input(&raw)
                            && (MIN_NOTE_WIDTH..=MAX_NOTE_WIDTH).contains(&v)
                        {
                            let rounded = v.round();
                            this.draft.note_width = Some(rounded);
                            this.with_syncing_controls(|this| {
                                this.note_width_slider
                                    .update(cx, |s, cx| s.set_value(rounded, window, cx));
                            });
                            this.maybe_auto_apply(false, window, cx);
                        }
                    }
                    InputEvent::Blur | InputEvent::PressEnter { .. } => {
                        let raw = input.read(cx).value().to_string();
                        let next = parse_px_input(&raw)
                            .map(|v| v.clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH).round())
                            .unwrap_or_else(|| clamp_note_width(this.draft.note_width).round());
                        this.draft.note_width = Some(next);
                        this.with_syncing_controls(|this| {
                            this.note_width_slider
                                .update(cx, |s, cx| s.set_value(next, window, cx));
                            input.update(cx, |s, cx| s.set_value(format!("{next:.0}"), window, cx));
                        });
                        this.maybe_auto_apply(false, window, cx);
                    }
                    InputEvent::Focus => {}
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &tab_width_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                match event {
                    SliderEvent::Change(val) => {
                        let v = slider_scalar(val)
                            .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
                            .round();
                        this.draft.tab_width = Some(v);
                        this.with_syncing_controls(|this| {
                            this.tab_width_input
                                .update(cx, |s, cx| s.set_value(format!("{v:.0}"), window, cx));
                        });
                        cx.notify();
                    }
                    SliderEvent::Release(val) => {
                        let v = slider_scalar(val)
                            .clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
                            .round();
                        this.draft.tab_width = Some(v);
                        this.with_syncing_controls(|this| {
                            this.tab_width_input
                                .update(cx, |s, cx| s.set_value(format!("{v:.0}"), window, cx));
                        });
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &tab_width_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        let raw = input.read(cx).value().to_string();
                        if let Some(v) = parse_px_input(&raw)
                            && (MIN_TAB_WIDTH..=MAX_TAB_WIDTH).contains(&v)
                        {
                            let rounded = v.round();
                            this.draft.tab_width = Some(rounded);
                            this.with_syncing_controls(|this| {
                                this.tab_width_slider
                                    .update(cx, |s, cx| s.set_value(rounded, window, cx));
                            });
                            this.maybe_auto_apply(false, window, cx);
                        }
                    }
                    InputEvent::Blur | InputEvent::PressEnter { .. } => {
                        let raw = input.read(cx).value().to_string();
                        let next = parse_px_input(&raw)
                            .map(|v| v.clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH).round())
                            .unwrap_or_else(|| clamp_tab_width(this.draft.tab_width).round());
                        this.draft.tab_width = Some(next);
                        this.with_syncing_controls(|this| {
                            this.tab_width_slider
                                .update(cx, |s, cx| s.set_value(next, window, cx));
                            input.update(cx, |s, cx| s.set_value(format!("{next:.0}"), window, cx));
                        });
                        this.maybe_auto_apply(false, window, cx);
                    }
                    InputEvent::Focus => {}
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &accent_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().trim().to_string();
                    this.draft.color_accent = (!raw.is_empty()).then_some(raw);
                    this.maybe_auto_apply(false, window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &h1_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.size_h1 = None;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.size_h1 = Some(v);
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &h2_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.size_h2 = None;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.size_h2 = Some(v);
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &h3_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.size_h3 = None;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.size_h3 = Some(v);
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &h4_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.syncing_controls {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    let raw = input.read(cx).value().to_string();
                    if raw.trim().is_empty() {
                        this.draft.size_h4 = None;
                        this.maybe_auto_apply(false, window, cx);
                    } else if let Some(v) = parse_size_input(&raw) {
                        this.draft.size_h4 = Some(v);
                        this.maybe_auto_apply(false, window, cx);
                    }
                }
            },
        ));

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        Self {
            active_tab: SettingsTab::Appearance,
            appearance_section: AppearanceSection::Theme,
            baseline: initial.clone(),
            draft: initial,
            system_is_dark,
            editing_colors: false,
            is_applying: false,
            is_long_op_pending: false,
            apply_error: None,
            theme_message: None,
            theme_modal: None,
            pending_font_sources: HashMap::new(),
            pending_theme_fonts: HashMap::new(),
            importing_font: false,
            import_font_path: None,
            import_font_error: None,
            import_font_weight: "400".into(),
            import_font_style: "normal".into(),
            callbacks,
            theme_select,
            body_font_select,
            mono_font_select,
            line_height_input,
            font_scale_input,
            note_width_slider,
            note_width_input,
            tab_width_slider,
            tab_width_input,
            syncing_controls: false,
            accent_input,
            theme_name_input,
            font_family_input,
            h1_input,
            h2_input,
            h3_input,
            h4_input,
            templates_view,
            focus_handle,
            _subs: subs,
        }
    }

    pub fn is_dirty(&self) -> bool {
        is_settings_dirty(&self.baseline, &self.draft)
    }

    pub fn validation_error(&self) -> Option<String> {
        validate_settings(&self.draft).err()
    }

    pub fn is_locked(&self) -> bool {
        self.is_applying || self.is_long_op_pending
    }

    pub fn is_auto_apply(&self) -> bool {
        self.draft.effective_settings_auto_apply()
    }

    pub fn can_apply(&self) -> bool {
        can_apply_settings(&self.baseline, &self.draft, self.is_locked())
    }

    fn with_syncing_controls(&mut self, f: impl FnOnce(&mut Self)) {
        let prev = self.syncing_controls;
        self.syncing_controls = true;
        f(self);
        self.syncing_controls = prev;
    }

    fn custom_themes(&self) -> Vec<CustomTheme> {
        self.draft
            .custom_themes
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter(|t| !t.id.starts_with("default:"))
            .collect()
    }

    fn select_theme_id(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mode) = id.strip_prefix("default:") {
            if matches!(mode, "dark" | "light" | "system") {
                self.draft = use_default_theme(&self.draft, mode);
            } else if let Some(builtin) = builtin_themes().into_iter().find(|t| t.id == id)
                && let Some(palette) = builtin.palette
            {
                self.draft = apply_palette(&self.draft, &palette, id);
            }
        } else if let Some(custom) = self.custom_themes().into_iter().find(|t| t.id == id) {
            self.draft = apply_palette(&self.draft, &custom.palette, id);
        }
        let accent = self.draft.color_accent.clone().unwrap_or_default();
        self.with_syncing_controls(|this| {
            this.accent_input
                .update(cx, |s, cx| s.set_value(accent, window, cx));
        });
        self.theme_message = None;
        self.maybe_auto_apply(false, window, cx);
    }

    fn active_theme_label(&self) -> String {
        if let Some(id) = self.draft.active_theme_id.as_deref() {
            if let Some(builtin) = builtin_themes().into_iter().find(|t| t.id == id) {
                return builtin.name;
            }
            if let Some(custom) = self.custom_themes().into_iter().find(|t| t.id == id) {
                return custom.name;
            }
        }
        "Current colors".to_string()
    }

    fn refresh_theme_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = build_theme_options(&self.draft);
        let selected_ix = self
            .draft
            .active_theme_id
            .as_deref()
            .and_then(|id| items.iter().position(|t| t.id == id))
            .map(|row| gpui_kit::component::IndexPath::default().row(row));
        self.with_syncing_controls(|this| {
            this.theme_select.update(cx, |s, cx| {
                s.set_items(SearchableVec::new(items), window, cx);
                s.set_selected_index(selected_ix, window, cx);
            });
        });
    }

    fn refresh_font_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let body_opts = build_font_options(
            DEFAULT_BODY_FONTS,
            &self.draft,
            self.draft.font_body.as_deref(),
            "System default",
        );
        let body_ix = self
            .draft
            .font_body
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|cur| body_opts.iter().position(|o| o.value == cur))
            .unwrap_or(0);
        let mono_opts = build_font_options(
            DEFAULT_MONO_FONTS,
            &self.draft,
            self.draft.font_mono.as_deref(),
            "System monospace",
        );
        let mono_ix = self
            .draft
            .font_mono
            .as_deref()
            .filter(|s| !s.is_empty())
            .and_then(|cur| mono_opts.iter().position(|o| o.value == cur))
            .unwrap_or(0);
        self.with_syncing_controls(|this| {
            this.body_font_select.update(cx, |s, cx| {
                s.set_items(SearchableVec::new(body_opts), window, cx);
                s.set_selected_index(
                    Some(gpui_kit::component::IndexPath::default().row(body_ix)),
                    window,
                    cx,
                );
            });
            this.mono_font_select.update(cx, |s, cx| {
                s.set_items(SearchableVec::new(mono_opts), window, cx);
                s.set_selected_index(
                    Some(gpui_kit::component::IndexPath::default().row(mono_ix)),
                    window,
                    cx,
                );
            });
        });
    }

    fn sync_controls_from_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_theme_select(window, cx);
        self.refresh_font_selects(window, cx);
        let nw = clamp_note_width(self.draft.note_width);
        let tw = clamp_tab_width(self.draft.tab_width);
        let lh = self.draft.line_height.unwrap_or(DEFAULT_LINE_HEIGHT);
        let fs = if self.draft.font_scale.is_finite() && self.draft.font_scale > 0.0 {
            self.draft.font_scale
        } else {
            DEFAULT_FONT_SCALE
        };
        let accent = self.draft.color_accent.clone().unwrap_or_default();
        let h1 = self
            .draft
            .size_h1
            .map(|v| format!("{v}"))
            .unwrap_or_default();
        let h2 = self
            .draft
            .size_h2
            .map(|v| format!("{v}"))
            .unwrap_or_default();
        let h3 = self
            .draft
            .size_h3
            .map(|v| format!("{v}"))
            .unwrap_or_default();
        let h4 = self
            .draft
            .size_h4
            .map(|v| format!("{v}"))
            .unwrap_or_default();
        self.with_syncing_controls(|this| {
            this.note_width_slider
                .update(cx, |s, cx| s.set_value(nw, window, cx));
            this.note_width_input
                .update(cx, |s, cx| s.set_value(format!("{nw:.0}"), window, cx));
            this.tab_width_slider
                .update(cx, |s, cx| s.set_value(tw, window, cx));
            this.tab_width_input
                .update(cx, |s, cx| s.set_value(format!("{tw:.0}"), window, cx));
            this.line_height_input
                .update(cx, |s, cx| s.set_value(format!("{lh}"), window, cx));
            this.font_scale_input
                .update(cx, |s, cx| s.set_value(format!("{fs}"), window, cx));
            this.accent_input
                .update(cx, |s, cx| s.set_value(accent, window, cx));
            this.h1_input
                .update(cx, |s, cx| s.set_value(h1, window, cx));
            this.h2_input
                .update(cx, |s, cx| s.set_value(h2, window, cx));
            this.h3_input
                .update(cx, |s, cx| s.set_value(h3, window, cx));
            this.h4_input
                .update(cx, |s, cx| s.set_value(h4, window, cx));
        });
    }

    fn save_custom_theme(
        &mut self,
        palette: ThemePalette,
        new_name: &str,
        replace_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(err) = self.validation_error() {
            self.theme_message = Some(err);
            cx.notify();
            return;
        }
        let mut custom = self.custom_themes();
        let saved_name = new_name.trim().chars().take(64).collect::<String>();
        let saved = if let Some(rid) = replace_id {
            let Some(pos) = custom.iter().position(|t| t.id == rid) else {
                return;
            };
            custom[pos].palette = palette;
            custom[pos].clone()
        } else {
            let item = CustomTheme {
                id: uuid::Uuid::new_v4().to_string(),
                name: saved_name,
                palette,
            };
            custom.push(item.clone());
            item
        };
        self.draft.active_theme_id = Some(saved.id);
        self.draft.custom_themes = Some(custom);
        self.refresh_theme_select(window, cx);
        self.theme_message = Some(if replace_id.is_some() {
            "Theme replaced.".into()
        } else {
            "Theme added.".into()
        });
        self.theme_modal = None;
        self.maybe_auto_apply(false, window, cx);
    }

    fn apply_draft(
        &mut self,
        sync_controls: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.can_apply() {
            return false;
        }
        self.is_applying = true;
        self.apply_error = None;
        if let Some(cb) = self.callbacks.on_pending_change.clone() {
            window.defer(cx, move |w, cx| cb(true, w, cx));
        }
        let had_pending_fonts =
            !self.pending_font_sources.is_empty() || !self.pending_theme_fonts.is_empty();
        let pending_font_sources = self.pending_font_sources.clone();
        let pending_theme_fonts = self.pending_theme_fonts.clone();
        let on_apply = self.callbacks.on_apply.clone();
        let did_apply = commit_settings_draft(
            &mut self.baseline,
            &mut self.draft,
            &mut self.apply_error,
            false,
            move |next| {
                if let Some(cb) = on_apply {
                    cb(next, pending_font_sources, pending_theme_fonts)
                } else {
                    Ok(next)
                }
            },
        );
        if did_apply {
            self.pending_font_sources.clear();
            self.pending_theme_fonts.clear();
            if sync_controls || had_pending_fonts {
                self.sync_controls_from_draft(window, cx);
            }
        }
        self.is_applying = false;
        if let Some(cb) = self.callbacks.on_pending_change.clone() {
            window.defer(cx, move |w, cx| cb(false, w, cx));
        }
        if did_apply && let Some(cb) = self.callbacks.on_applied.clone() {
            window.defer(cx, move |w, cx| cb(w, cx));
        }
        cx.notify();
        did_apply
    }

    fn handle_apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_draft(true, window, cx);
    }

    fn maybe_auto_apply(
        &mut self,
        sync_controls: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_auto_apply() {
            if !self.apply_draft(sync_controls, window, cx) {
                cx.notify();
            }
        } else {
            cx.notify();
        }
    }

    fn set_save_mode(&mut self, auto_apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_locked()
            || !should_commit_save_mode_change(&self.baseline, &self.draft, auto_apply)
        {
            return;
        }
        self.draft.set_settings_auto_apply(auto_apply);
        if !self.apply_draft(true, window, cx) {
            cx.notify();
        }
    }

    fn handle_reset_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_locked() {
            return;
        }
        let was_auto_apply = self.is_auto_apply();
        self.draft = reset_settings_preserving_library(&self.draft);
        self.sync_controls_from_draft(window, cx);
        if was_auto_apply {
            if !self.apply_draft(true, window, cx) {
                cx.notify();
            }
        } else {
            cx.notify();
        }
    }
}

pub(crate) fn apply_button_label(is_applying: bool) -> &'static str {
    if is_applying { "Applying…" } else { "Apply" }
}

pub(crate) fn is_settings_dirty(baseline: &Settings, draft: &Settings) -> bool {
    stable_settings_key(draft) != stable_settings_key(baseline)
}

pub(crate) fn can_apply_settings(baseline: &Settings, draft: &Settings, locked: bool) -> bool {
    !locked && is_settings_dirty(baseline, draft) && validate_settings(draft).is_ok()
}

pub(crate) fn commit_settings_draft<F>(
    baseline: &mut Settings,
    draft: &mut Settings,
    apply_error: &mut Option<String>,
    locked: bool,
    persist: F,
) -> bool
where
    F: FnOnce(Settings) -> Result<Settings, String>,
{
    if !can_apply_settings(baseline, draft, locked) {
        return false;
    }
    *apply_error = None;
    match persist(draft.clone()) {
        Ok(saved) => {
            *baseline = saved.clone();
            *draft = saved;
            true
        }
        Err(err) => {
            *apply_error = Some(format!("Could not apply settings: {err}"));
            false
        }
    }
}

#[cfg(test)]
pub(crate) fn maybe_auto_apply_draft<F>(
    baseline: &mut Settings,
    draft: &mut Settings,
    apply_error: &mut Option<String>,
    locked: bool,
    persist: F,
) -> bool
where
    F: FnOnce(Settings) -> Result<Settings, String>,
{
    if draft.effective_settings_auto_apply() {
        commit_settings_draft(baseline, draft, apply_error, locked, persist)
    } else {
        false
    }
}

pub(crate) fn should_commit_save_mode_change(
    baseline: &Settings,
    draft: &Settings,
    auto_apply: bool,
) -> bool {
    let was_auto_apply = draft.effective_settings_auto_apply();
    was_auto_apply || auto_apply || baseline.effective_settings_auto_apply()
}

#[cfg(test)]
pub(crate) fn transition_settings_save_mode<F>(
    baseline: &mut Settings,
    draft: &mut Settings,
    apply_error: &mut Option<String>,
    locked: bool,
    auto_apply: bool,
    persist: F,
) -> bool
where
    F: FnOnce(Settings) -> Result<Settings, String>,
{
    if locked || !should_commit_save_mode_change(baseline, draft, auto_apply) {
        return false;
    }
    draft.set_settings_auto_apply(auto_apply);
    commit_settings_draft(baseline, draft, apply_error, locked, persist)
}

fn slider_scalar(val: &SliderValue) -> f32 {
    match val {
        SliderValue::Single(v) => *v,
        SliderValue::Range(_, end) => *end,
    }
}

fn parse_size_input(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Parse a manual pixel width input (accepting optional trailing `px`, e.g. `"800"` or `"800px"`).
fn parse_px_input(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    let without_unit = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed);
    parse_size_input(without_unit)
}

fn build_theme_options(settings: &Settings) -> Vec<ThemeOptionItem> {
    let mut items = Vec::new();
    for builtin in builtin_themes() {
        let (detail, swatches) = if let Some(p) = &builtin.palette {
            (
                if p.mode == "dark" { "Dark" } else { "Light" },
                vec![
                    p.interface.background.clone().unwrap_or_default(),
                    p.interface.surface.clone().unwrap_or_default(),
                    p.accent.clone(),
                ],
            )
        } else {
            ("Auto", Vec::new())
        };
        items.push(ThemeOptionItem {
            id: builtin.id,
            name: builtin.name,
            detail: detail.into(),
            swatches,
        });
    }
    for custom in settings.custom_themes.clone().unwrap_or_default() {
        if custom.id.starts_with("default:") {
            continue;
        }
        items.push(ThemeOptionItem {
            id: custom.id,
            name: custom.name,
            detail: if custom.palette.mode == "dark" {
                "Dark".into()
            } else {
                "Light".into()
            },
            swatches: vec![
                custom.palette.interface.background.unwrap_or_default(),
                custom.palette.interface.surface.unwrap_or_default(),
                custom.palette.accent,
            ],
        });
    }
    items
}

fn build_font_options(
    defaults: &[&str],
    settings: &Settings,
    current: Option<&str>,
    default_label: &str,
) -> Vec<SimpleOption> {
    let mut seen = Vec::<String>::new();
    let mut opts = vec![SimpleOption {
        value: String::new(),
        label: default_label.into(),
    }];
    let mut push_unique = |name: &str| {
        if !name.is_empty() && !seen.iter().any(|s| s == name) {
            seen.push(name.to_string());
            opts.push(SimpleOption {
                value: name.to_string(),
                label: name.to_string(),
            });
        }
    };
    for f in defaults {
        push_unique(f);
    }
    for f in settings.custom_fonts.as_deref().unwrap_or(&[]) {
        push_unique(&f.family);
    }
    if let Some(c) = current {
        push_unique(c);
    }
    opts
}

impl SettingsView {
    #[inline(never)]
    fn render_nav_rail(
        &self,
        locked: bool,
        is_dirty: bool,
        auto_apply: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let active_is_theme = self.active_tab == SettingsTab::Appearance
            && self.appearance_section == AppearanceSection::Theme;
        let active_is_typo = self.active_tab == SettingsTab::Appearance
            && self.appearance_section == AppearanceSection::Typography;
        let active_is_behavior = self.active_tab == SettingsTab::Behavior;
        let active_is_templates = self.active_tab == SettingsTab::Templates;

        let nav_item = |id: &'static str,
                        label: &'static str,
                        icon: IconName,
                        active: bool,
                        target_tab: SettingsTab,
                        target_sec: Option<AppearanceSection>,
                        cx: &mut Context<Self>| {
            let mut item = div()
                .id(id)
                .w_full()
                .px_2p5()
                .py_2()
                .rounded_lg()
                .flex()
                .items_center()
                .gap_2p5()
                .text_xs()
                .font_weight(if active {
                    gpui_kit::FontWeight::SEMIBOLD
                } else {
                    gpui_kit::FontWeight::MEDIUM
                })
                .when(active, |el| {
                    el.bg(theme.background)
                        .text_color(theme.foreground)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                })
                .when(!active, |el| {
                    el.border_1()
                        .border_color(theme.secondary)
                        .text_color(theme.muted_foreground)
                        .when(!locked, |el| {
                            el.cursor_pointer()
                                .hover(|s| s.bg(theme.list_hover).text_color(theme.foreground))
                        })
                })
                .child(Icon::new(icon).xsmall().text_color(if active {
                    theme.primary
                } else {
                    theme.muted_foreground
                }))
                .child(div().flex_1().min_w_0().truncate().child(label));

            if !locked {
                item = item.on_click(cx.listener(move |this, _, _, cx| {
                    this.active_tab = target_tab;
                    if let Some(sec) = target_sec {
                        this.appearance_section = sec;
                    }
                    cx.notify();
                }));
            }
            item
        };

        let group_label = |text: &'static str| {
            div()
                .px_2p5()
                .pt_2()
                .pb_1()
                .text_size(px(10.5))
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(theme.muted_foreground)
                .child(text)
        };

        div()
            .w(px(188.0))
            .flex_shrink_0()
            .h_full()
            .bg(theme.secondary)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .pt_1()
                            .pb_3()
                            .mb_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                Icon::new(IconName::Settings)
                                    .small()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Settings"),
                            ),
                    )
                    .child(group_label("APPEARANCE"))
                    .child(nav_item(
                        "settings-nav-theme",
                        "Theme & Colors",
                        IconName::Palette,
                        active_is_theme,
                        SettingsTab::Appearance,
                        Some(AppearanceSection::Theme),
                        cx,
                    ))
                    .child(nav_item(
                        "settings-nav-typography",
                        "Typography",
                        IconName::Type,
                        active_is_typo,
                        SettingsTab::Appearance,
                        Some(AppearanceSection::Typography),
                        cx,
                    ))
                    .child(group_label("WORKSPACE"))
                    .child(nav_item(
                        "settings-nav-behavior",
                        "Behavior & Layout",
                        IconName::SlidersHorizontal,
                        active_is_behavior,
                        SettingsTab::Behavior,
                        None,
                        cx,
                    ))
                    .child(group_label("LIBRARY"))
                    .child(nav_item(
                        "settings-nav-templates",
                        "Templates",
                        IconName::LayoutTemplate,
                        active_is_templates,
                        SettingsTab::Templates,
                        None,
                        cx,
                    )),
            )
            .child(
                div()
                    .px_3()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().size(px(7.0)).rounded_full().bg(if is_dirty {
                                theme.primary
                            } else {
                                theme.success
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if is_dirty {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(if is_dirty {
                                        "Unsaved changes"
                                    } else if auto_apply {
                                        "Auto-save on"
                                    } else {
                                        "All changes saved"
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn render_theme_panel(
        &self,
        locked: bool,
        is_dark: bool,
        preview: &ThemePalette,
        custom_themes: &[CustomTheme],
        validation_err: &Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let is_default_preset = self
            .draft
            .active_theme_id
            .as_deref()
            .is_some_and(|id| id.starts_with("default:"));
        let show_custom_section =
            self.editing_colors || self.theme_message.is_some() || self.theme_modal.is_some();

        let pv_bg = hsla_from_css(
            preview.interface.background.as_deref().unwrap_or("#191816"),
            theme.background,
        );
        let pv_surface = hsla_from_css(
            preview.interface.surface.as_deref().unwrap_or("#23211e"),
            theme.secondary,
        );
        let pv_border = hsla_from_css(
            preview.interface.border.as_deref().unwrap_or("#33312e"),
            theme.border,
        );
        let pv_text = hsla_from_css(
            preview.interface.text.as_deref().unwrap_or("#e6e3dd"),
            theme.foreground,
        );
        let pv_muted = hsla_from_css(
            preview
                .interface
                .secondary_text
                .as_deref()
                .unwrap_or("#a8a29e"),
            theme.muted_foreground,
        );
        let pv_accent = hsla_from_css(&preview.accent, theme.primary);
        let pv_code_bg = hsla_from_css(
            preview.code.background.as_deref().unwrap_or("#141311"),
            theme.secondary,
        );
        let pv_code_str = hsla_from_css(
            preview.code.string.as_deref().unwrap_or("#98c379"),
            theme.success,
        );
        let pv_h1 = preview
            .note
            .get("colorH1")
            .map(|c| hsla_from_css(c, pv_text))
            .unwrap_or(pv_text);

        let swatches = [
            preview.interface.background.clone().unwrap_or_default(),
            preview.interface.surface.clone().unwrap_or_default(),
            preview.accent.clone(),
            preview.code.r#type.clone().unwrap_or_default(),
            preview.code.string.clone().unwrap_or_default(),
        ];

        let current_accent_hex = self
            .draft
            .color_accent
            .as_deref()
            .and_then(normalize_accent_color)
            .unwrap_or_else(|| {
                if is_dark {
                    DEFAULT_DARK_ACCENT.to_string()
                } else {
                    DEFAULT_LIGHT_ACCENT.to_string()
                }
            });

        div()
            .flex()
            .flex_col()
            .gap_4()
            // 1. Live Mini-Workspace Preview Card
            .child(
                div()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(116.0))
                            .p_2p5()
                            .bg(pv_bg)
                            .flex()
                            .gap_2p5()
                            // Mini sidebar
                            .child(
                                div()
                                    .w(px(110.0))
                                    .h_full()
                                    .rounded_lg()
                                    .bg(pv_surface)
                                    .border_1()
                                    .border_color(pv_border)
                                    .p_2()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_size(px(9.0))
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .text_color(pv_muted)
                                            .child("FILES"),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py(px(2.0))
                                            .rounded_sm()
                                            .bg(pv_accent.alpha(0.18))
                                            .text_size(px(10.5))
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .text_color(pv_accent)
                                            .truncate()
                                            .child("Roadmap"),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .text_size(px(10.5))
                                            .text_color(pv_muted)
                                            .truncate()
                                            .child("Design Spec"),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .text_size(px(10.5))
                                            .text_color(pv_muted)
                                            .truncate()
                                            .child("Journal"),
                                    ),
                            )
                            // Mini editor canvas
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .rounded_lg()
                                    .bg(pv_bg)
                                    .border_1()
                                    .border_color(pv_border)
                                    .px_3()
                                    .py_2()
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                                    .text_color(pv_h1)
                                                    .truncate()
                                                    .child("Project Roadmap"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(pv_text)
                                                    .truncate()
                                                    .child("Crisp readability for notes & code."),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded_sm()
                                                    .bg(pv_code_bg)
                                                    .border_1()
                                                    .border_color(pv_border)
                                                    .font_family(theme.mono_font_family.clone())
                                                    .text_size(px(10.0))
                                                    .text_color(pv_code_str)
                                                    .child("\"ready\""),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded_full()
                                                    .bg(pv_accent)
                                                    .text_size(px(10.0))
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .text_color(if preview.mode == "dark" {
                                                        pv_bg
                                                    } else {
                                                        gpui_kit::white()
                                                    })
                                                    .child("+ Note"),
                                            ),
                                    ),
                            ),
                    )
                    // Preview footer metadata + swatches
                    .child(
                        div()
                            .px_4()
                            .py_2p5()
                            .border_t_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(self.active_theme_label()),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.0))
                                            .rounded_full()
                                            .bg(theme.background)
                                            .border_1()
                                            .border_color(theme.border)
                                            .text_size(px(10.5))
                                            .text_color(theme.muted_foreground)
                                            .child(if preview.mode == "dark" {
                                                "Dark"
                                            } else {
                                                "Light"
                                            }),
                                    ),
                            )
                            .child(div().flex().items_center().gap_1p5().children(
                                swatches.into_iter().map(|hex| {
                                    div()
                                        .size(px(14.0))
                                        .rounded_full()
                                        .bg(hsla_from_css(&hex, theme.primary))
                                        .border_1()
                                        .border_color(theme.border)
                                }),
                            )),
                    ),
            )
            // 2. Theme Preset & Color Mode Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_4()
                    // Preset row
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Theme preset"),
                                    )
                                    .when(is_default_preset, |row| {
                                        row.child(
                                            Button::new("theme-reset-preset")
                                                .ghost()
                                                .xsmall()
                                                .label("Reset preset")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    if let Some(id) =
                                                        this.draft.active_theme_id.clone()
                                                    {
                                                        this.select_theme_id(&id, window, cx);
                                                    }
                                                })),
                                        )
                                    }),
                            )
                            .child(Select::new(&self.theme_select).disabled(locked)),
                    )
                    .child(div().h(px(1.0)).w_full().bg(theme.border))
                    // Color mode row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Color mode"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Switch between light, dark, or OS appearance."),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .p_1()
                                    .rounded_lg()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .children(
                                        [
                                            ("light", "Light", IconName::Sun),
                                            ("dark", "Dark", IconName::Moon),
                                            ("system", "Auto", IconName::Monitor),
                                        ]
                                        .into_iter()
                                        .map(|(mode, label, icon)| {
                                            let active = self.draft.theme == mode;
                                            Button::new(SharedString::from(format!("mode-{mode}")))
                                                .ghost()
                                                .xsmall()
                                                .icon(icon)
                                                .label(label)
                                                .disabled(locked)
                                                .when(active, |b| {
                                                    b.bg(theme.secondary)
                                                        .text_color(theme.foreground)
                                                        .border_1()
                                                        .border_color(theme.border)
                                                })
                                                .when(!active, |b| {
                                                    b.text_color(theme.muted_foreground)
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.draft.theme = mode.to_string();
                                                        this.maybe_auto_apply(false, window, cx);
                                                    },
                                                ))
                                        }),
                                    ),
                            ),
                    )
                    .child(div().h(px(1.0)).w_full().bg(theme.border))
                    // Accent color row with quick-pick swatches
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Accent color"),
                                    )
                                    .child(
                                        Button::new("accent-default")
                                            .ghost()
                                            .xsmall()
                                            .label("Use theme default")
                                            .disabled(locked || self.draft.color_accent.is_none())
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.draft.color_accent = None;
                                                this.with_syncing_controls(|this| {
                                                    this.accent_input.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                });
                                                this.maybe_auto_apply(false, window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .children(QUICK_ACCENT_SWATCHES.iter().map(|(name, hex)| {
                                        let selected = current_accent_hex.eq_ignore_ascii_case(hex);
                                        let hex_owned = (*hex).to_string();
                                        let mut dot = div()
                                            .id(SharedString::from(format!("accent-swatch-{name}")))
                                            .size(px(22.0))
                                            .rounded_full()
                                            .bg(hsla_from_css(hex, theme.primary))
                                            .border_2()
                                            .border_color(if selected {
                                                theme.foreground
                                            } else {
                                                theme.background
                                            });
                                        if !locked {
                                            dot = dot.cursor_pointer().on_click(cx.listener(
                                                move |this, _, window, cx| {
                                                    this.draft.color_accent =
                                                        Some(hex_owned.clone());
                                                    this.with_syncing_controls(|this| {
                                                        this.accent_input.update(cx, |s, cx| {
                                                            s.set_value(
                                                                hex_owned.clone(),
                                                                window,
                                                                cx,
                                                            )
                                                        });
                                                    });
                                                    this.maybe_auto_apply(false, window, cx);
                                                },
                                            ));
                                        }
                                        dot
                                    }))
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .w(px(128.0))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .size(px(22.0))
                                                    .flex_shrink_0()
                                                    .rounded_sm()
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .bg(hsla_from_css(
                                                        &current_accent_hex,
                                                        theme.primary,
                                                    )),
                                            )
                                            .child(
                                                div().flex_1().min_w_0().child(
                                                    Input::new(&self.accent_input)
                                                        .small()
                                                        .disabled(locked),
                                                ),
                                            ),
                                    ),
                            ),
                    ),
            )
            // 3. Collapsible Custom Themes & JSON Bundle Card
            .child(
                div()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("theme-custom-toggle")
                            .px_4()
                            .py_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .when(!locked, |el| {
                                el.cursor_pointer().hover(|s| s.bg(theme.list_hover))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.is_locked() {
                                    this.editing_colors = !this.editing_colors;
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Custom Themes & Sharing"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Save palette presets locally or import/export JSON bundles."),
                                    ),
                            )
                            .child(
                                Icon::new(if show_custom_section {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .xsmall()
                                .text_color(theme.muted_foreground),
                            ),
                    )
                    .when(show_custom_section, |card| {
                        card.child(
                            div()
                                .px_4()
                                .pb_4()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div().flex_1().min_w_0().child(
                                                Input::new(&self.theme_name_input).disabled(locked),
                                            ),
                                        )
                                        .child(
                                            Button::new("theme-save-new")
                                                .primary()
                                                .small()
                                                .label("Save new")
                                                .disabled(locked || validation_err.is_some())
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let name = this
                                                        .theme_name_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    if name.is_empty() {
                                                        this.theme_message =
                                                            Some("Enter a theme name.".into());
                                                        cx.notify();
                                                        return;
                                                    }
                                                    let pal = capture_theme(
                                                        &this.draft,
                                                        effective_is_dark(
                                                            &this.draft,
                                                            this.system_is_dark,
                                                        ),
                                                    );
                                                    let matches = find_duplicate_themes(
                                                        &pal,
                                                        &this.custom_themes(),
                                                    );
                                                    if !matches.is_empty() {
                                                        let target_id = matches
                                                            .iter()
                                                            .find(|(id, _)| {
                                                                !id.starts_with("default:")
                                                            })
                                                            .map(|(id, _)| id.clone())
                                                            .unwrap_or_default();
                                                        this.theme_modal =
                                                            Some(ThemeModalState::Duplicate {
                                                                name,
                                                                palette: Box::new(pal),
                                                                matches,
                                                                target_id,
                                                            });
                                                        cx.notify();
                                                    } else {
                                                        this.save_custom_theme(
                                                            pal, &name, None, window, cx,
                                                        );
                                                    }
                                                })),
                                        )
                                        .child(
                                            Button::new("theme-replace")
                                                .outline()
                                                .small()
                                                .label("Replace")
                                                .disabled(
                                                    locked
                                                        || custom_themes.is_empty()
                                                        || validation_err.is_some(),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let custom = this.custom_themes();
                                                    let target_id = custom
                                                        .iter()
                                                        .find(|t| {
                                                            Some(t.id.as_str())
                                                                == this
                                                                    .draft
                                                                    .active_theme_id
                                                                    .as_deref()
                                                        })
                                                        .or_else(|| custom.first())
                                                        .map(|t| t.id.clone())
                                                        .unwrap_or_default();
                                                    this.theme_modal =
                                                        Some(ThemeModalState::Replace {
                                                            target_id,
                                                        });
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .when_some(self.theme_message.clone(), |this, msg| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(msg),
                                    )
                                })
                                .when_some(self.theme_modal.clone(), |this, modal| {
                                    this.child(match modal {
                                        ThemeModalState::Replace { target_id } => div()
                                            .p_3()
                                            .rounded_lg()
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(theme.popover)
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                    .child("Replace custom theme?"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap_2()
                                                    .justify_end()
                                                    .child(
                                                        Button::new("tr-cancel")
                                                            .outline()
                                                            .small()
                                                            .label("Cancel")
                                                            .disabled(locked)
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.theme_modal = None;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("tr-confirm")
                                                            .primary()
                                                            .small()
                                                            .label("Replace")
                                                            .disabled(locked)
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    let pal = capture_theme(
                                                                        &this.draft,
                                                                        effective_is_dark(
                                                                            &this.draft,
                                                                            this.system_is_dark,
                                                                        ),
                                                                    );
                                                                    this.save_custom_theme(
                                                                        pal,
                                                                        "",
                                                                        Some(&target_id),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                            ),
                                        ThemeModalState::Duplicate {
                                            name,
                                            palette,
                                            matches,
                                            target_id,
                                        } => {
                                            let names = matches
                                                .iter()
                                                .map(|(_, n)| format!("“{n}”"))
                                                .collect::<Vec<_>>()
                                                .join(", ");
                                            let can_replace = !target_id.is_empty();
                                            div()
                                                .p_3()
                                                .rounded_lg()
                                                .border_1()
                                                .border_color(theme.warning)
                                                .bg(theme.warning.alpha(0.12))
                                                .flex()
                                                .flex_col()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                        .child("Matching colors"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .child(format!("Same colors as {names}.")),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .gap_2()
                                                        .justify_end()
                                                        .child(
                                                            Button::new("td-cancel")
                                                                .outline()
                                                                .small()
                                                                .label("Cancel")
                                                                .disabled(locked)
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.theme_modal = None;
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                        .when(can_replace, |row| {
                                                            let pal = (*palette).clone();
                                                            let tid = target_id.clone();
                                                            let nm = name.clone();
                                                            row.child(
                                                                Button::new("td-replace")
                                                                    .outline()
                                                                    .small()
                                                                    .label("Replace existing")
                                                                    .disabled(locked)
                                                                    .on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            this.save_custom_theme(
                                                                                pal.clone(),
                                                                                &nm,
                                                                                Some(&tid),
                                                                                window,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            )
                                                        })
                                                        .child(
                                                            Button::new("td-save")
                                                                .primary()
                                                                .small()
                                                                .label("Save anyway")
                                                                .disabled(locked)
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.save_custom_theme(
                                                                            (*palette).clone(),
                                                                            &name,
                                                                            None,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                        ),
                                                )
                                        }
                                    })
                                })
                                .child(div().h(px(1.0)).w_full().bg(theme.border))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child("Share or back up as JSON"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    Button::new("theme-import")
                                                        .outline()
                                                        .small()
                                                        .icon(IconName::Upload)
                                                        .label("Import")
                                                        .disabled(locked)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                if let Some(cb) = this
                                                                    .callbacks
                                                                    .on_import_theme
                                                                    .clone()
                                                                {
                                                                    this.is_long_op_pending = true;
                                                                    cx.notify();
                                                                    match cb() {
                                                                        Ok(Some((
                                                                            imported,
                                                                            fonts,
                                                                        ))) => {
                                                                            this.pending_font_sources
                                                                                .clear();
                                                                            this.pending_theme_fonts
                                                                                .clear();
                                                                            for f in fonts {
                                                                                this.pending_theme_fonts
                                                                                    .insert(
                                                                                        f.file_name
                                                                                            .clone(),
                                                                                        f,
                                                                                    );
                                                                            }
                                                                            let mut merged =
                                                                                this.custom_themes();
                                                                            for t in imported
                                                                                .custom_themes
                                                                                .clone()
                                                                                .unwrap_or_default()
                                                                            {
                                                                                if !merged
                                                                                    .iter()
                                                                                    .any(|e| {
                                                                                        e.id == t.id
                                                                                    })
                                                                                {
                                                                                    merged.push(t);
                                                                                }
                                                                            }
                                                                            this.draft = imported;
                                                                            this.draft
                                                                                .custom_themes =
                                                                                (!merged.is_empty())
                                                                                    .then_some(
                                                                                        merged,
                                                                                    );
                                                                            this.sync_controls_from_draft(
                                                                                window, cx,
                                                                            );
                                                                            this.is_long_op_pending =
                                                                                false;
                                                                            if this.is_auto_apply()
                                                                            {
                                                                                this.apply_draft(
                                                                                    true, window,
                                                                                    cx,
                                                                                );
                                                                                if this
                                                                                    .apply_error
                                                                                    .is_none()
                                                                                {
                                                                                    this.theme_message = Some(
                                                                                        "Theme imported and saved."
                                                                                            .into(),
                                                                                    );
                                                                                }
                                                                            } else {
                                                                                this.theme_message = Some(
                                                                                    "Theme imported into draft. Click Apply to save."
                                                                                        .into(),
                                                                                );
                                                                            }
                                                                        }
                                                                        Ok(None) => {
                                                                            this.is_long_op_pending =
                                                                                false;
                                                                        }
                                                                        Err(err) => {
                                                                            this.is_long_op_pending =
                                                                                false;
                                                                            this.theme_message =
                                                                                Some(format!(
                                                                                    "Import failed: {err}"
                                                                                ));
                                                                        }
                                                                    }
                                                                    cx.notify();
                                                                }
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    Button::new("theme-export")
                                                        .outline()
                                                        .small()
                                                        .icon(IconName::Download)
                                                        .label("Export")
                                                        .disabled(locked)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            if let Some(cb) = this
                                                                .callbacks
                                                                .on_export_theme
                                                                .clone()
                                                            {
                                                                this.is_long_op_pending = true;
                                                                cx.notify();
                                                                match cb(&this.baseline) {
                                                                    Ok(()) => {
                                                                        this.theme_message = Some(
                                                                            "Theme exported successfully!"
                                                                                .into(),
                                                                        );
                                                                    }
                                                                    Err(err) => {
                                                                        this.theme_message =
                                                                            Some(format!(
                                                                                "Export failed: {err}"
                                                                            ));
                                                                    }
                                                                }
                                                                this.is_long_op_pending = false;
                                                                cx.notify();
                                                            }
                                                        })),
                                                ),
                                        ),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn render_typography_panel(&self, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let fonts = self.draft.custom_fonts.clone().unwrap_or_default();
        let fs = if self.draft.font_scale.is_finite() && self.draft.font_scale > 0.0 {
            self.draft.font_scale.clamp(0.7, 1.8)
        } else {
            DEFAULT_FONT_SCALE
        };
        let h1_mult = self
            .draft
            .size_h1
            .unwrap_or(DEFAULT_SIZE_H1)
            .clamp(1.0, 3.0);
        let h2_mult = self
            .draft
            .size_h2
            .unwrap_or(DEFAULT_SIZE_H2)
            .clamp(1.0, 2.5);
        let sample_body_font = self
            .draft
            .font_body
            .clone()
            .filter(|s| !s.is_empty())
            .map(SharedString::from)
            .unwrap_or_else(|| theme.font_family.clone());
        let sample_mono_font = self
            .draft
            .font_mono
            .clone()
            .filter(|s| !s.is_empty())
            .map(SharedString::from)
            .unwrap_or_else(|| theme.mono_font_family.clone());

        div()
            .flex()
            .flex_col()
            .gap_4()
            // 1. Live Typography Sample Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child("LIVE PREVIEW"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(SharedString::from(format!(
                                        "{:.0}% · LH {:.2}",
                                        fs * 100.0,
                                        self.draft.line_height.unwrap_or(DEFAULT_LINE_HEIGHT)
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded_lg()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .font_family(sample_body_font)
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_size(px((13.5 * fs * h1_mult).clamp(16.0, 32.0)))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .truncate()
                                    .child("Heading 1 — Field Notes"),
                            )
                            .child(
                                div()
                                    .text_size(px((13.5 * fs * h2_mult).clamp(14.0, 26.0)))
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child("Section Heading"),
                            )
                            .child(
                                div()
                                    .text_size(px((13.5 * fs).clamp(11.0, 22.0)))
                                    .text_color(theme.muted_foreground)
                                    .child("Clear spacing and rhythm make long notes effortless to scan."),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(theme.secondary)
                                    .font_family(sample_mono_font)
                                    .text_size(px((12.0 * fs).clamp(10.0, 19.0)))
                                    .child("fn render_note(scale: f32) -> &str"),
                            ),
                    ),
            )
            // 2. Font Families Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Font Families"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Body font"),
                                    )
                                    .child(Select::new(&self.body_font_select).disabled(locked)),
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
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Code font"),
                                    )
                                    .child(Select::new(&self.mono_font_select).disabled(locked)),
                            ),
                    ),
            )
            // 3. Scale & Headings Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Sizing & Heading Scale"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Font scale"),
                                    )
                                    .child(NumberInput::new(&self.font_scale_input).disabled(locked)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Line height"),
                                    )
                                    .child(NumberInput::new(&self.line_height_input).disabled(locked)),
                            ),
                    )
                    .child(div().h(px(1.0)).w_full().bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("H1 (em)"),
                                    )
                                    .child(Input::new(&self.h1_input).small().disabled(locked)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("H2 (em)"),
                                    )
                                    .child(Input::new(&self.h2_input).small().disabled(locked)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("H3 (em)"),
                                    )
                                    .child(Input::new(&self.h3_input).small().disabled(locked)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("H4 (em)"),
                                    )
                                    .child(Input::new(&self.h4_input).small().disabled(locked)),
                            ),
                    ),
            )
            // 4. Custom Fonts Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Custom Fonts"),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.0))
                                            .rounded_full()
                                            .bg(theme.background)
                                            .border_1()
                                            .border_color(theme.border)
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(SharedString::from(format!("{}", fonts.len()))),
                                    ),
                            )
                            .child(
                                Button::new("font-add-toggle")
                                    .outline()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label(if self.importing_font { "Cancel" } else { "Add font" })
                                    .disabled(locked)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.importing_font = !this.importing_font;
                                        this.import_font_error = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(self.importing_font, |col| {
                        let file_label = self
                            .import_font_path
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Select .ttf, .otf, .woff, .woff2".into());
                        col.child(
                            div()
                                .p_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .flex()
                                .flex_col()
                                .gap_2()
                                .when_some(self.import_font_error.clone(), |box_, e| {
                                    box_.child(div().text_xs().text_color(theme.danger).child(e))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .truncate()
                                                .child(file_label),
                                        )
                                        .child(
                                            Button::new("font-browse")
                                                .outline()
                                                .small()
                                                .label("Browse")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    if let Some(pick) = &this.callbacks.on_pick_font
                                                        && let Some(path) = pick()
                                                    {
                                                        let stem = path
                                                            .file_stem()
                                                            .map(|s| {
                                                                s.to_string_lossy()
                                                                    .replace(['_', '-'], " ")
                                                            })
                                                            .unwrap_or_else(|| "CustomFont".into());
                                                        let first = stem
                                                            .split_whitespace()
                                                            .next()
                                                            .unwrap_or("CustomFont")
                                                            .to_string();
                                                        this.import_font_path = Some(path);
                                                        this.font_family_input.update(cx, |s, cx| {
                                                            s.set_value(first, window, cx)
                                                        });
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                )
                                .child(Input::new(&self.font_family_input).small().disabled(locked))
                                .child(div().flex().flex_wrap().gap_1().children(
                                    [
                                        ("300", "300 Light"),
                                        ("400", "400 Regular"),
                                        ("700", "700 Bold"),
                                        ("900", "900 Black"),
                                    ]
                                    .into_iter()
                                    .map(|(w, label)| {
                                        let active = self.import_font_weight == w;
                                        Button::new(SharedString::from(format!("font-w-{w}")))
                                            .outline()
                                            .xsmall()
                                            .label(label)
                                            .disabled(locked)
                                            .when(active, |b| b.bg(theme.secondary))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.import_font_weight = w.into();
                                                cx.notify();
                                            }))
                                    }),
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(div().flex().gap_1().children(
                                            ["normal", "italic"].into_iter().map(|st| {
                                                let active = self.import_font_style == st;
                                                Button::new(SharedString::from(format!(
                                                    "font-st-{st}"
                                                )))
                                                .outline()
                                                .xsmall()
                                                .label(st)
                                                .disabled(locked)
                                                .when(active, |b| b.bg(theme.secondary))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.import_font_style = st.into();
                                                    cx.notify();
                                                }))
                                            }),
                                        ))
                                        .child(
                                            Button::new("font-import-confirm")
                                                .primary()
                                                .small()
                                                .label("Import font")
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    let Some(src) = this.import_font_path.clone()
                                                    else {
                                                        this.import_font_error =
                                                            Some("Please select a font file".into());
                                                        cx.notify();
                                                        return;
                                                    };
                                                    let fam = this
                                                        .font_family_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    if fam.is_empty() {
                                                        this.import_font_error = Some(
                                                            "Family name cannot be empty".into(),
                                                        );
                                                        cx.notify();
                                                        return;
                                                    }
                                                    let ext = src
                                                        .extension()
                                                        .and_then(|e| e.to_str())
                                                        .unwrap_or("ttf")
                                                        .to_ascii_lowercase();
                                                    let pending_name = format!(
                                                        "pending-{}.{}",
                                                        uuid::Uuid::new_v4(),
                                                        ext
                                                    );
                                                    this.pending_font_sources
                                                        .insert(pending_name.clone(), src);
                                                    let list = this
                                                        .draft
                                                        .custom_fonts
                                                        .get_or_insert_with(Vec::new);
                                                    list.push(CustomFont {
                                                        family: fam,
                                                        file_name: pending_name,
                                                        weight: this.import_font_weight.clone(),
                                                        style: this.import_font_style.clone(),
                                                    });
                                                    this.importing_font = false;
                                                    this.import_font_path = None;
                                                    this.import_font_error = None;
                                                    this.font_family_input.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                    this.refresh_font_selects(window, cx);
                                                    this.maybe_auto_apply(true, window, cx);
                                                })),
                                        ),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("fonts-list")
                            .max_h(px(148.0))
                            .overflow_y_scroll()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .when(fonts.is_empty(), |box_| {
                                box_.child(
                                    div()
                                        .p_3()
                                        .text_center()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("No custom fonts imported."),
                                )
                            })
                            .children(fonts.into_iter().map(|font| {
                                let fname = font.file_name.clone();
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_3()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                    .child(font.family),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(format!(
                                                        "{} / {}",
                                                        font.weight, font.style
                                                    )),
                                            ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("font-del-{fname}")))
                                            .ghost()
                                            .small()
                                            .icon(Icon::new(IconName::Trash))
                                            .disabled(locked)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.pending_font_sources.remove(&fname);
                                                if let Some(list) = &mut this.draft.custom_fonts {
                                                    list.retain(|item| item.file_name != fname);
                                                }
                                                this.refresh_font_selects(window, cx);
                                                this.maybe_auto_apply(true, window, cx);
                                            })),
                                    )
                            })),
                    ),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn render_behavior_panel(&self, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let centered = self.draft.note_layout.as_deref() != Some("wide");
        let (hover_reveal_left, hover_reveal_right) = self.draft.effective_sidebar_hover_reveal();
        let hover_reveal = hover_reveal_left || hover_reveal_right;
        let hl_code = self.draft.highlight_code_occurrences.unwrap_or(true);
        let hl_md = self.draft.highlight_markdown_occurrences.unwrap_or(true);
        let auto_apply = self.is_auto_apply();

        div()
            .flex()
            .flex_col()
            .gap_4()
            // 1. Editor Layout Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Editor Layout"),
                    )
                    // Segmented Layout Mode row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child("Reading width"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Center prose in a readable column or span full width."),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .p_1()
                                    .rounded_lg()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(
                                        Button::new("layout-centered")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Columns2)
                                            .label("Centered")
                                            .disabled(locked)
                                            .when(centered, |b| {
                                                b.bg(theme.secondary)
                                                    .text_color(theme.foreground)
                                                    .border_1()
                                                    .border_color(theme.border)
                                            })
                                            .when(!centered, |b| {
                                                b.text_color(theme.muted_foreground)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.draft.note_layout = Some("centered".into());
                                                this.maybe_auto_apply(false, window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("layout-wide")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Maximize2)
                                            .label("Full width")
                                            .disabled(locked)
                                            .when(!centered, |b| {
                                                b.bg(theme.secondary)
                                                    .text_color(theme.foreground)
                                                    .border_1()
                                                    .border_color(theme.border)
                                            })
                                            .when(centered, |b| {
                                                b.text_color(theme.muted_foreground)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.draft.note_layout = Some("wide".into());
                                                this.maybe_auto_apply(false, window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .when(centered, |col| {
                        col.child(div().h(px(1.0)).w_full().bg(theme.border)).child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .child("Centered column width"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child("480 – 1200 px"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w(px(92.0))
                                                .h(px(28.0))
                                                .px_2()
                                                .rounded_md()
                                                .bg(theme.background)
                                                .border_1()
                                                .border_color(theme.border)
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(div().flex_1().min_w_0().child(
                                                    Input::new(&self.note_width_input)
                                                        .xsmall()
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .disabled(locked),
                                                ))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child("px"),
                                                ),
                                        ),
                                )
                                .child(Slider::new(&self.note_width_slider).disabled(locked)),
                        )
                    })
                    .child(div().h(px(1.0)).w_full().bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                    .child("Open tab width"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child("100 – 280 px"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(92.0))
                                            .h(px(28.0))
                                            .px_2()
                                            .rounded_md()
                                            .bg(theme.background)
                                            .border_1()
                                            .border_color(theme.border)
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(div().flex_1().min_w_0().child(
                                                Input::new(&self.tab_width_input)
                                                    .xsmall()
                                                    .appearance(false)
                                                    .bordered(false)
                                                    .disabled(locked),
                                            ))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child("px"),
                                            ),
                                    ),
                            )
                            .child(Slider::new(&self.tab_width_slider).disabled(locked)),
                    ),
            )
            // 2. Navigation & Sidebars Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Navigation & Sidebars"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child("Dynamic hover-reveal sidebars"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Move to the left or right edge to peek collapsed sidebars."),
                                    ),
                            )
                            .child(
                                Switch::new("sidebar-hover-reveal")
                                    .checked(hover_reveal)
                                    .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                        if !this.is_locked() {
                                            this.draft.set_sidebar_hover_reveal(*checked);
                                            this.maybe_auto_apply(false, window, cx);
                                        }
                                    })),
                            ),
                    )
                    .when(hover_reveal, |card| {
                        card.child(
                            div()
                                .ml_1()
                                .pl_3()
                                .border_l_2()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .child("Left sidebar"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child("Move to the left edge to peek the file tree."),
                                                ),
                                        )
                                        .child(
                                            Switch::new("sidebar-hover-reveal-left")
                                                .checked(hover_reveal_left)
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, window, cx| {
                                                        if !this.is_locked() {
                                                            this.draft
                                                                .set_sidebar_hover_reveal_side(
                                                                    true, *checked,
                                                                );
                                                            this.maybe_auto_apply(
                                                                false, window, cx,
                                                            );
                                                        }
                                                    },
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                                        .child("Right sidebar"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child("Move to the right edge to peek Outline and Backlinks."),
                                                ),
                                        )
                                        .child(
                                            Switch::new("sidebar-hover-reveal-right")
                                                .checked(hover_reveal_right)
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, window, cx| {
                                                        if !this.is_locked() {
                                                            this.draft
                                                                .set_sidebar_hover_reveal_side(
                                                                    false, *checked,
                                                                );
                                                            this.maybe_auto_apply(
                                                                false, window, cx,
                                                            );
                                                        }
                                                    },
                                                )),
                                        ),
                                ),
                        )
                    }),
            )
            // 3. Editor Highlights Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3p5()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Editor Highlights"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child("Highlight code occurrences"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Highlight matching whole words under the cursor in code files."),
                                    ),
                            )
                            .child(Switch::new("hl-code").checked(hl_code).on_change(
                                cx.listener(|this, checked: &bool, window, cx| {
                                    if !this.is_locked() {
                                        this.draft.highlight_code_occurrences = Some(*checked);
                                        this.maybe_auto_apply(false, window, cx);
                                    }
                                }),
                            )),
                    )
                    .child(div().h(px(1.0)).w_full().bg(theme.border))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child("Highlight Markdown occurrences"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Highlight matching whole words under the cursor in Markdown notes."),
                                    ),
                            )
                            .child(Switch::new("hl-md").checked(hl_md).on_change(
                                cx.listener(|this, checked: &bool, window, cx| {
                                    if !this.is_locked() {
                                        this.draft.highlight_markdown_occurrences = Some(*checked);
                                        this.maybe_auto_apply(false, window, cx);
                                    }
                                }),
                            )),
                    ),
            )
            // 4. Settings Saving Card
            .child(
                div()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child("Settings Saving"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child("Settings save mode"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Save changes immediately as you edit, or review and click Apply."),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .p_1()
                                    .rounded_lg()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(
                                        Button::new("settings-save-mode-manual")
                                            .ghost()
                                            .xsmall()
                                            .label("Manual Apply")
                                            .disabled(locked)
                                            .when(!auto_apply, |b| {
                                                b.bg(theme.secondary)
                                                    .text_color(theme.foreground)
                                                    .border_1()
                                                    .border_color(theme.border)
                                            })
                                            .when(auto_apply, |b| {
                                                b.text_color(theme.muted_foreground)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_save_mode(false, window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("settings-save-mode-instant")
                                            .ghost()
                                            .xsmall()
                                            .label("Save immediately")
                                            .disabled(locked)
                                            .when(auto_apply, |b| {
                                                b.bg(theme.secondary)
                                                    .text_color(theme.foreground)
                                                    .border_1()
                                                    .border_color(theme.border)
                                            })
                                            .when(!auto_apply, |b| {
                                                b.text_color(theme.muted_foreground)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_save_mode(true, window, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let locked = self.is_locked();
        let is_dark = effective_is_dark(&self.draft, self.system_is_dark);
        let preview = capture_theme(&self.draft, is_dark);
        let custom_themes = self.custom_themes();
        let can_apply = self.can_apply();
        let validation_err = self.validation_error();
        let is_dirty = self.is_dirty();
        let auto_apply = self.is_auto_apply();

        let (page_title, page_subtitle) = match (self.active_tab, self.appearance_section) {
            (SettingsTab::Appearance, AppearanceSection::Theme) => (
                "Theme & Colors",
                "Pick a workspace palette, color mode, and accent color.",
            ),
            (SettingsTab::Appearance, AppearanceSection::Typography) => (
                "Typography",
                "Tune fonts, reading scale, line rhythm, and heading sizes.",
            ),
            (SettingsTab::Behavior, _) => (
                "Behavior & Layout",
                "Configure reading width, tab sizing, sidebars, highlights, and saving.",
            ),
            (SettingsTab::Templates, _) => (
                "Templates",
                "Manage reusable Markdown snippets triggered with slash commands.",
            ),
        };

        let nav_rail = self.render_nav_rail(locked, is_dirty, auto_apply, cx);
        let active_body: AnyElement = match self.active_tab {
            SettingsTab::Appearance => match self.appearance_section {
                AppearanceSection::Theme => self.render_theme_panel(
                    locked,
                    is_dark,
                    &preview,
                    &custom_themes,
                    &validation_err,
                    cx,
                ),
                AppearanceSection::Typography => self.render_typography_panel(locked, cx),
            },
            SettingsTab::Behavior => self.render_behavior_panel(locked, cx),
            SettingsTab::Templates => self.templates_view.clone().into_any_element(),
        };

        div()
            .flex()
            .w_full()
            .h_full()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .rounded_xl()
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.is_locked()
                        && let Some(cb) = this.callbacks.on_close.clone()
                    {
                        window.defer(cx, move |window, cx| cb(window, cx));
                    }
                }
            }))
            // Left Category Navigation Rail
            .child(nav_rail)
            // Right Content Column (Header + Scrollable Body + Sticky Footer)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    // Content Header
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_3()
                            .px_6()
                            .py_4()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(page_title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(page_subtitle),
                                    ),
                            )
                            .child(
                                div().flex_shrink_0().child(
                                    Button::new("settings-close")
                                        .ghost()
                                        .small()
                                        .icon(IconName::X)
                                        .tooltip("Close settings")
                                        .disabled(locked)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            if !this.is_locked()
                                                && let Some(cb) = this.callbacks.on_close.clone()
                                            {
                                                window.defer(cx, move |window, cx| cb(window, cx));
                                            }
                                        })),
                                ),
                            ),
                    )
                    // Scrollable Body
                    .child(
                        div()
                            .id("settings-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_6()
                            .py_5()
                            .child(active_body),
                    )
                    // Sticky Footer
                    .child(
                        div()
                            .px_6()
                            .py_3()
                            .border_t_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .when_some(self.apply_error.clone(), |f, err| {
                                f.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(theme.danger)
                                        .bg(theme.danger.alpha(0.12))
                                        .text_xs()
                                        .text_color(theme.danger)
                                        .child(err),
                                )
                            })
                            .when(validation_err.is_some() && is_dirty, |f| {
                                f.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_lg()
                                        .border_1()
                                        .border_color(theme.danger)
                                        .bg(theme.danger.alpha(0.12))
                                        .text_xs()
                                        .text_color(theme.danger)
                                        .child(validation_err.clone().unwrap_or_default()),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(div().child(
                                        if self.active_tab != SettingsTab::Templates {
                                            Button::new("settings-reset-all")
                                                .ghost()
                                                .small()
                                                .icon(IconName::RotateCcw)
                                                .label("Reset defaults")
                                                .text_color(theme.muted_foreground)
                                                .disabled(locked)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.handle_reset_defaults(window, cx);
                                                }))
                                                .into_any_element()
                                        } else {
                                            div().into_any_element()
                                        },
                                    ))
                                    .child(if auto_apply {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(theme.secondary)
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .child(div().size(px(6.0)).rounded_full().bg(
                                                        if is_dirty {
                                                            theme.primary
                                                        } else {
                                                            theme.success
                                                        },
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .child(if self.is_applying {
                                                                "Saving…"
                                                            } else if is_dirty {
                                                                "Unsaved changes"
                                                            } else {
                                                                "Auto-save on"
                                                            }),
                                                    ),
                                            )
                                            .when(self.apply_error.is_some() && can_apply, |row| {
                                                row.child(
                                                    Button::new("settings-retry-save")
                                                        .primary()
                                                        .small()
                                                        .label("Retry")
                                                        .disabled(locked)
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.handle_apply(window, cx);
                                                            },
                                                        )),
                                                )
                                            })
                                            .child(
                                                Button::new("settings-cancel")
                                                    .outline()
                                                    .small()
                                                    .label("Close")
                                                    .disabled(locked)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            if !this.is_locked()
                                                                && let Some(cb) =
                                                                    this.callbacks.on_close.clone()
                                                            {
                                                                window.defer(
                                                                    cx,
                                                                    move |window, cx| {
                                                                        cb(window, cx)
                                                                    },
                                                                );
                                                            }
                                                        },
                                                    )),
                                            )
                                            .into_any_element()
                                    } else {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                Button::new("settings-cancel")
                                                    .outline()
                                                    .small()
                                                    .label("Cancel")
                                                    .disabled(locked)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            if !this.is_locked()
                                                                && let Some(cb) =
                                                                    this.callbacks.on_close.clone()
                                                            {
                                                                window.defer(
                                                                    cx,
                                                                    move |window, cx| {
                                                                        cb(window, cx)
                                                                    },
                                                                );
                                                            }
                                                        },
                                                    )),
                                            )
                                            .child(
                                                Button::new("settings-apply")
                                                    .primary()
                                                    .small()
                                                    .label(apply_button_label(self.is_applying))
                                                    .disabled(!can_apply)
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.handle_apply(window, cx);
                                                        },
                                                    )),
                                            )
                                            .into_any_element()
                                    }),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_tabs_exclude_shortcuts() {
        let labels: Vec<&str> = SettingsTab::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(labels, vec!["Appearance", "Behavior", "Templates"]);
        assert!(!labels.iter().any(|l| l.eq_ignore_ascii_case("shortcuts")));
    }

    #[test]
    fn template_manager_state_handles_cas_overwrite_rename_delete_and_stale() {
        let mut state = TemplateManagerState::default();
        let existing = CustomTemplateRecord {
            id: "t1".into(),
            name: "Meeting".into(),
            content: "# Old".into(),
            revision: 3,
        };
        state.name = "Meeting".into();
        state.content = "# New".into();

        // Create conflict captures exact revision shown to user.
        state.apply_outcome(TemplateOpOutcome::ConflictCreate {
            existing: existing.clone(),
        });
        assert!(matches!(
            &state.confirmation,
            Some(TemplateConfirmation::Overwrite { target, .. }) if target.revision == 3
        ));

        // Consuming prompt before IPC clears it.
        let taken = state.take_confirmation();
        assert!(taken.is_some());
        assert!(state.confirmation.is_none());

        // Stale response keeps user draft intact.
        state.apply_outcome(TemplateOpOutcome::Stale);
        assert_eq!(state.content, "# New");
        assert!(
            state
                .error
                .as_deref()
                .unwrap()
                .contains("Your draft is kept")
        );

        // Overwrite success clears selection and shows notice.
        state.apply_outcome(TemplateOpOutcome::Replaced(CustomTemplateRecord {
            id: "t1".into(),
            name: "Meeting".into(),
            content: "# New".into(),
            revision: 4,
        }));
        assert_eq!(state.templates.len(), 1);
        assert_eq!(state.templates[0].revision, 4);
        assert_eq!(state.notice.as_deref(), Some("Template saved."));

        // Delete removes item.
        state.apply_outcome(TemplateOpOutcome::Deleted { id: "t1".into() });
        assert!(state.templates.is_empty());
    }

    #[test]
    fn build_theme_options_includes_all_builtins_and_custom_themes() {
        let mut s = Settings::default();
        s.custom_themes = Some(vec![CustomTheme {
            id: "custom-1".into(),
            name: "Solar".into(),
            palette: capture_theme(&s, true),
        }]);
        let opts = build_theme_options(&s);
        assert_eq!(opts.len(), super::super::engine::BUILTIN_THEME_COUNT + 1);
        assert_eq!(opts.last().unwrap().name, "Solar");
    }

    #[test]
    fn parse_size_input_accepts_comma_and_dot() {
        assert_eq!(parse_size_input("1,65"), Some(1.65));
        assert_eq!(parse_size_input("2.2"), Some(2.2));
        assert_eq!(parse_size_input("  "), None);
        assert_eq!(parse_size_input("abc"), None);
        assert_eq!(parse_px_input("840"), Some(840.0));
        assert_eq!(parse_px_input(" 180px "), Some(180.0));
        assert_eq!(parse_px_input("200PX"), Some(200.0));
        assert_eq!(parse_px_input("px"), None);
    }

    #[test]
    fn apply_button_uses_concise_apply_label() {
        assert_eq!(apply_button_label(false), "Apply");
        assert_eq!(apply_button_label(true), "Applying…");
    }

    #[test]
    fn manual_mode_stages_edits_until_explicit_apply() {
        let mut baseline = Settings::default();
        let mut draft = baseline.clone();
        let mut error = None;
        let mut saves = 0usize;

        assert!(!draft.effective_settings_auto_apply());

        // Edit in Manual Apply mode does not auto-save.
        draft.theme = "light".into();
        let applied = maybe_auto_apply_draft(&mut baseline, &mut draft, &mut error, false, |s| {
            saves += 1;
            Ok(s)
        });
        assert!(!applied);
        assert_eq!(saves, 0);
        assert!(is_settings_dirty(&baseline, &draft));
        assert!(can_apply_settings(&baseline, &draft, false));

        // Clicking already-active Manual Apply does not apply unrelated staged edits.
        let mode_applied = transition_settings_save_mode(
            &mut baseline,
            &mut draft,
            &mut error,
            false,
            false,
            |s| {
                saves += 1;
                Ok(s)
            },
        );
        assert!(!mode_applied);
        assert_eq!(saves, 0);
        assert_eq!(baseline.theme, "dark");

        // Explicit Apply commits the staged draft and clears dirty state.
        let committed = commit_settings_draft(&mut baseline, &mut draft, &mut error, false, |s| {
            saves += 1;
            Ok(s)
        });
        assert!(committed);
        assert_eq!(saves, 1);
        assert_eq!(baseline.theme, "light");
        assert!(!is_settings_dirty(&baseline, &draft));
        assert!(error.is_none());
    }

    #[test]
    fn instant_save_mode_commits_mode_switches_and_edits_immediately() {
        let mut baseline = Settings::default();
        let mut draft = baseline.clone();
        let mut error = None;
        let mut saves = 0usize;

        // Pending draft edit before enabling instant save.
        draft.note_layout = Some("wide".into());
        assert!(is_settings_dirty(&baseline, &draft));

        // Switching Manual -> Instant immediately saves both pending edits and the new mode.
        let switched_on = transition_settings_save_mode(
            &mut baseline,
            &mut draft,
            &mut error,
            false,
            true,
            |s| {
                saves += 1;
                Ok(s)
            },
        );
        assert!(switched_on);
        assert_eq!(saves, 1);
        assert!(baseline.effective_settings_auto_apply());
        assert_eq!(baseline.note_layout.as_deref(), Some("wide"));
        assert!(!is_settings_dirty(&baseline, &draft));

        // Subsequent edits save immediately and keep dirty synced with saved.
        draft.highlight_code_occurrences = Some(false);
        let auto_saved =
            maybe_auto_apply_draft(&mut baseline, &mut draft, &mut error, false, |s| {
                saves += 1;
                Ok(s)
            });
        assert!(auto_saved);
        assert_eq!(saves, 2);
        assert_eq!(baseline.highlight_code_occurrences, Some(false));
        assert!(!is_settings_dirty(&baseline, &draft));

        // Invalid draft values do not trigger persistence until corrected.
        draft.color_accent = Some("not-a-color".into());
        let invalid_saved =
            maybe_auto_apply_draft(&mut baseline, &mut draft, &mut error, false, |s| {
                saves += 1;
                Ok(s)
            });
        assert!(!invalid_saved);
        assert_eq!(saves, 2);
        assert!(is_settings_dirty(&baseline, &draft));

        // Fixing the invalid value immediately persists it.
        draft.color_accent = Some("#6366f1".into());
        let fixed_saved =
            maybe_auto_apply_draft(&mut baseline, &mut draft, &mut error, false, |s| {
                saves += 1;
                Ok(s)
            });
        assert!(fixed_saved);
        assert_eq!(saves, 3);
        assert_eq!(baseline.color_accent.as_deref(), Some("#6366f1"));
        assert!(!is_settings_dirty(&baseline, &draft));

        // Switching Instant -> Manual immediately persists the mode switch so user does not need to click Apply.
        let switched_off = transition_settings_save_mode(
            &mut baseline,
            &mut draft,
            &mut error,
            false,
            false,
            |s| {
                saves += 1;
                Ok(s)
            },
        );
        assert!(switched_off);
        assert_eq!(saves, 4);
        assert!(!baseline.effective_settings_auto_apply());
        assert_eq!(baseline.settings_auto_apply, Some(false));
        assert!(!is_settings_dirty(&baseline, &draft));

        // Further edits now stay staged until explicit Apply.
        draft.theme = "light".into();
        let after_manual =
            maybe_auto_apply_draft(&mut baseline, &mut draft, &mut error, false, |s| {
                saves += 1;
                Ok(s)
            });
        assert!(!after_manual);
        assert_eq!(saves, 4);
        assert!(is_settings_dirty(&baseline, &draft));
    }
}
