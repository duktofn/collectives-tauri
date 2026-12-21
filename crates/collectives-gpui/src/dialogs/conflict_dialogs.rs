use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};

use crate::theme::SimpleOption;

/// Maximum preview characters rendered in `RecoveryDialog` before truncation.
pub const RECOVERY_PREVIEW_MAX_CHARS: usize = 12_000;

/// Ambiguous WikiLink target candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLinkCandidateItem {
    pub entry_id: String,
    pub display_name: String,
    pub path: String,
    pub entry_type: String,
}

/// `NoteLinkCandidatesDialog` for ambiguous `[[noteName]]` targets.
pub struct NoteLinkCandidatesDialog {
    pub note_name: String,
    pub candidates: Vec<NoteLinkCandidateItem>,
    pub active_index: usize,
    pub pending: bool,
    focus_handle: Option<FocusHandle>,
    on_select: Rc<dyn Fn(NoteLinkCandidateItem, &mut Window, &mut App)>,
    on_cancel: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl NoteLinkCandidatesDialog {
    pub fn new(
        note_name: impl Into<String>,
        candidates: Vec<NoteLinkCandidateItem>,
        on_select: impl Fn(NoteLinkCandidateItem, &mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            note_name: note_name.into(),
            candidates,
            active_index: 0,
            pending: false,
            focus_handle: None,
            on_select: Rc::new(on_select),
            on_cancel: Rc::new(on_cancel),
        }
    }
}

impl Render for NoteLinkCandidatesDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus_handle = match &self.focus_handle {
            Some(fh) => fh.clone(),
            None => {
                let fh = cx.focus_handle();
                fh.focus(window, cx);
                self.focus_handle = Some(fh.clone());
                fh
            }
        };
        div()
            .w_full()
            .max_w(px(520.0))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .track_focus(&focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if this.pending {
                    if matches!(key, "escape" | "enter" | "up" | "down" | "home" | "end") {
                        cx.stop_propagation();
                    }
                    return;
                }
                let len = this.candidates.len();
                match key {
                    "down" if len > 0 => {
                        cx.stop_propagation();
                        this.active_index = (this.active_index + 1).min(len - 1);
                        cx.notify();
                    }
                    "up" => {
                        cx.stop_propagation();
                        this.active_index = this.active_index.saturating_sub(1);
                        cx.notify();
                    }
                    "home" => {
                        cx.stop_propagation();
                        this.active_index = 0;
                        cx.notify();
                    }
                    "end" if len > 0 => {
                        cx.stop_propagation();
                        this.active_index = len - 1;
                        cx.notify();
                    }
                    "enter" => {
                        cx.stop_propagation();
                        if let Some(c) = this.candidates.get(this.active_index).cloned() {
                            let on_select = this.on_select.clone();
                            window.defer(cx, move |window, cx| on_select(c, window, cx));
                        }
                    }
                    "escape" => {
                        cx.stop_propagation();
                        let on_cancel = this.on_cancel.clone();
                        window.defer(cx, move |window, cx| on_cancel(window, cx));
                    }
                    _ => {}
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(format!("Choose a note for [[{}]]", self.note_name)),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child(
                        "More than one note has this name. Choose the path you want to open.",
                    )),
            )
            .child(
                div()
                    .id("nlc-list")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(px(320.0))
                    .overflow_y_scroll()
                    .children(self.candidates.iter().enumerate().map(|(ix, cand)| {
                        let active = ix == self.active_index;
                        let item = cand.clone();
                        div()
                            .id(SharedString::from(format!("nlc-row-{ix}")))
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
                            .cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.active_index != ix {
                                    this.active_index = ix;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if !this.pending {
                                    let on_select = this.on_select.clone();
                                    let chosen = item.clone();
                                    window.defer(cx, move |window, cx| {
                                        on_select(chosen, window, cx);
                                    });
                                }
                            }))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(SharedString::from(cand.display_name.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .truncate()
                                    .child(SharedString::from(cand.path.clone())),
                            )
                    })),
            )
            .when(self.pending, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Opening the selected note…"),
                )
            })
            .child(
                div().flex().justify_end().child(
                    Button::new("nlc-cancel")
                        .ghost()
                        .label("Cancel")
                        .disabled(self.pending)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !this.pending {
                                let on_cancel = this.on_cancel.clone();
                                window.defer(cx, move |window, cx| on_cancel(window, cx));
                            }
                        })),
                ),
            )
    }
}

/// Recovery draft record displayed in `RecoveryDialog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryDraftItem {
    pub id: String,
    pub path: String,
    pub content: String,
    pub updated_at_label: String,
}

/// Truncate recovery preview text to 12,000 characters safely on UTF-8 boundaries.
pub fn truncate_recovery_preview(content: &str) -> (String, bool) {
    let mut chars = content.char_indices();
    if let Some((byte_idx, _)) = chars.nth(RECOVERY_PREVIEW_MAX_CHARS) {
        (content[..byte_idx].to_string(), true)
    } else {
        (content.to_string(), false)
    }
}

/// `RecoveryDialog` comparing/reviewing unconfirmed local drafts.
pub struct RecoveryDialog {
    pub drafts: Vec<RecoveryDraftItem>,
    pub active_id: String,
    pub pending: bool,
    pub error: Option<String>,
    picker: Entity<SelectState<SearchableVec<SimpleOption>>>,
    focus_handle: FocusHandle,
    on_restore: Rc<dyn Fn(RecoveryDraftItem) -> Result<(), String>>,
    on_discard: Rc<dyn Fn(RecoveryDraftItem, &mut Window, &mut App)>,
    on_later: Rc<dyn Fn(&mut Window, &mut App)>,
    _sub: Subscription,
}

impl RecoveryDialog {
    pub fn new(
        drafts: Vec<RecoveryDraftItem>,
        on_restore: impl Fn(RecoveryDraftItem) -> Result<(), String> + 'static,
        on_discard: impl Fn(RecoveryDraftItem, &mut Window, &mut App) + 'static,
        on_later: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let active_id = drafts.first().map(|d| d.id.clone()).unwrap_or_default();
        let options: Vec<SimpleOption> = drafts
            .iter()
            .map(|d| SimpleOption {
                value: d.id.clone(),
                label: d.path.clone(),
            })
            .collect();
        let picker = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(options),
                (!drafts.is_empty()).then_some(gpui_kit::component::IndexPath::default().row(0)),
                window,
                cx,
            )
        });
        let sub = cx.subscribe(&picker, |this, _, event: &SelectEvent<_>, cx| {
            if let SelectEvent::Confirm(Some(id)) = event {
                this.active_id = id.clone();
                this.error = None;
                cx.notify();
            }
        });
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            drafts,
            active_id,
            pending: false,
            error: None,
            picker,
            focus_handle,
            on_restore: Rc::new(on_restore),
            on_discard: Rc::new(on_discard),
            on_later: Rc::new(on_later),
            _sub: sub,
        }
    }

    fn active_draft(&self) -> Option<&RecoveryDraftItem> {
        self.drafts
            .iter()
            .find(|d| d.id == self.active_id)
            .or_else(|| self.drafts.first())
    }
}

impl Render for RecoveryDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.active_draft().cloned();
        div()
            .w_full()
            .max_w(px(720.0))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .rounded_md()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.pending {
                        let on_later = this.on_later.clone();
                        window.defer(cx, move |window, cx| on_later(window, cx));
                    }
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
                            .child(div().text_lg().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Recovered drafts"))
                            .child(div().text_xs().text_color(theme.muted_foreground).child("Collectives found local drafts that were not confirmed as saved. Review before continuing.")),
                    )
                    .child(
                        Button::new("rec-later-top")
                            .ghost()
                            .small()
                            .label("Later")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_later = this.on_later.clone();
                                    window.defer(cx, move |window, cx| on_later(window, cx));
                                }
                            })),
                    ),
            )
            .when(self.drafts.len() > 1, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(theme.muted_foreground).child("Draft to review"))
                        .child(Select::new(&self.picker).disabled(self.pending)),
                )
            })
            .when_some(active, |this, draft| {
                let (preview, truncated) = truncate_recovery_preview(&draft.content);
                let restore_item = draft.clone();
                let discard_item = draft.clone();
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .child(SharedString::from(draft.path.clone())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("Saved locally {}", draft.updated_at_label)),
                        ),
                )
                .child(
                    div()
                        .id("rec-preview")
                        .p_3()
                        .min_h(px(200.0))
                        .max_h(px(340.0))
                        .overflow_y_scroll()
                        .rounded_sm()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.secondary)
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .child(SharedString::from(preview)),
                )
                .when(truncated, |col| {
                    col.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Preview shortened. Restoring brings back the full draft."),
                    )
                })
                .when_some(self.error.clone(), |col, err| {
                    col.child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme.danger)
                            .text_xs()
                            .text_color(theme.danger)
                            .child(err),
                    )
                })
                .child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("rec-later")
                                .ghost()
                                .label("Later")
                                .disabled(self.pending)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if !this.pending {
                                        let on_later = this.on_later.clone();
                                        window.defer(cx, move |window, cx| on_later(window, cx));
                                    }
                                })),
                        )
                        .child(
                            Button::new("rec-discard")
                                .outline()
                                .label("Discard draft")
                                .disabled(self.pending)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if !this.pending {
                                        this.error = None;
                                        let on_discard = this.on_discard.clone();
                                        let item = discard_item.clone();
                                        window.defer(cx, move |window, cx| {
                                            on_discard(item, window, cx);
                                        });
                                    }
                                })),
                        )
                        .child(
                            Button::new("rec-restore")
                                .primary()
                                .label("Restore draft")
                                .disabled(self.pending)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.pending {
                                        return;
                                    }
                                    this.pending = true;
                                    this.error = None;
                                    cx.notify();
                                    if let Err(err) = (this.on_restore)(restore_item.clone()) {
                                        this.error = Some(if err.is_empty() {
                                            "Could not restore this draft.".into()
                                        } else {
                                            err
                                        });
                                    }
                                    this.pending = false;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

/// In-editor disk-vs-draft conflict banner matching `Editor.tsx`.
#[allow(clippy::too_many_arguments)]
pub fn render_editor_conflict_banner(
    is_file_conflict: bool,
    error_text: Option<&str>,
    busy: bool,
    on_retry: impl Fn(&mut Window, &mut App) + 'static,
    on_save_copy: impl Fn(&mut Window, &mut App) + 'static,
    on_compare: impl Fn(&mut Window, &mut App) + 'static,
    on_keep_editing: impl Fn(&mut Window, &mut App) + 'static,
    on_reload_disk: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let msg = if is_file_conflict {
        match error_text {
            Some(e) if !e.is_empty() => {
                format!("Conflict: the disk version changed. Your draft is preserved. {e}")
            }
            _ => "Conflict: the disk version changed. Your draft is preserved.".to_string(),
        }
    } else {
        format!("Save status: {}", error_text.unwrap_or_default())
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(if is_file_conflict {
            theme.warning
        } else {
            theme.danger
        })
        .bg(if is_file_conflict {
            theme.warning.alpha(0.12)
        } else {
            theme.danger.alpha(0.12)
        })
        .text_xs()
        .child(msg)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .when(!is_file_conflict, |row| {
                    row.child(
                        Button::new("conflict-retry")
                            .outline()
                            .xsmall()
                            .label("Retry save")
                            .disabled(busy)
                            .on_click(move |_, w, cx| on_retry(w, cx)),
                    )
                })
                .when(is_file_conflict, |row| {
                    row.child(
                        Button::new("conflict-save-copy")
                            .outline()
                            .xsmall()
                            .label("Save a copy")
                            .disabled(busy)
                            .on_click(move |_, w, cx| on_save_copy(w, cx)),
                    )
                    .child(
                        Button::new("conflict-compare")
                            .outline()
                            .xsmall()
                            .label("Compare versions")
                            .disabled(busy)
                            .on_click(move |_, w, cx| on_compare(w, cx)),
                    )
                    .child(
                        Button::new("conflict-keep-draft")
                            .outline()
                            .xsmall()
                            .label("Keep editing")
                            .disabled(busy)
                            .on_click(move |_, w, cx| on_keep_editing(w, cx)),
                    )
                })
                .child(
                    Button::new("conflict-load-disk")
                        .ghost()
                        .xsmall()
                        .label("Reload disk version and discard this draft")
                        .disabled(busy)
                        .on_click(move |_, w, cx| on_reload_disk(w, cx)),
                ),
        )
}

/// Resolution choice for ZIP archive import conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZipResolution {
    Overwrite,
    Rename,
    Skip,
}

impl ZipResolution {
    pub fn label(self) -> &'static str {
        match self {
            ZipResolution::Overwrite => "Overwrite",
            ZipResolution::Rename => "Rename",
            ZipResolution::Skip => "Skip",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipConflictItem {
    pub conflict_id: String,
    pub entry_id: String,
    pub display_name: String,
    pub target_path: String,
    pub origin_members: Vec<String>,
    pub allowed_resolutions: Vec<ZipResolution>,
    pub kind: String,
}

/// Apply bulk resolution to every conflict that allows it.
pub fn apply_bulk_zip_resolution(
    conflicts: &[ZipConflictItem],
    res: ZipResolution,
) -> HashMap<String, ZipResolution> {
    merge_bulk_zip_resolution(&HashMap::new(), conflicts, res)
}

/// Merge bulk resolution into existing choices, preserving selections on conflicts that disallow `res`.
pub fn merge_bulk_zip_resolution(
    existing: &HashMap<String, ZipResolution>,
    conflicts: &[ZipConflictItem],
    res: ZipResolution,
) -> HashMap<String, ZipResolution> {
    let mut map = existing.clone();
    for c in conflicts {
        if c.allowed_resolutions.contains(&res) {
            map.insert(c.conflict_id.clone(), res);
        }
    }
    map
}

/// Validate that every conflict has an explicitly chosen, allowed resolution.
pub fn validate_zip_resolutions(
    conflicts: &[ZipConflictItem],
    resolutions: &HashMap<String, ZipResolution>,
) -> Result<(), String> {
    let missing = conflicts
        .iter()
        .any(|c| match resolutions.get(&c.conflict_id) {
            Some(r) => !c.allowed_resolutions.contains(r),
            None => true,
        });
    if missing {
        Err("Choose a resolution for every conflict before continuing.".into())
    } else {
        Ok(())
    }
}

/// `ZipConflictDialog` matching `src/components/common/ZipConflictDialog.tsx`.
pub struct ZipConflictDialog {
    pub conflicts: Vec<ZipConflictItem>,
    pub resolutions: HashMap<String, ZipResolution>,
    pub validation_error: Option<String>,
    pub pending: bool,
    focus_handle: Option<FocusHandle>,
    on_confirm: Rc<dyn Fn(HashMap<String, ZipResolution>, &mut Window, &mut App)>,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl ZipConflictDialog {
    pub fn new(
        conflicts: Vec<ZipConflictItem>,
        on_confirm: impl Fn(HashMap<String, ZipResolution>, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            conflicts,
            resolutions: HashMap::new(), // No default selections — user must decide.
            validation_error: None,
            pending: false,
            focus_handle: None,
            on_confirm: Rc::new(on_confirm),
            on_close: Rc::new(on_close),
        }
    }
}

impl Render for ZipConflictDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus_handle = match &self.focus_handle {
            Some(fh) => fh.clone(),
            None => {
                let fh = cx.focus_handle();
                fh.focus(window, cx);
                self.focus_handle = Some(fh.clone());
                fh
            }
        };
        div()
            .w_full()
            .max_w(px(650.0))
            .flex()
            .flex_col()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.pending {
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .py_5()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().text_lg().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Resolve ZIP Import Conflicts"))
                    .child(
                        Button::new("zip-close")
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_close = this.on_close.clone();
                                    window.defer(cx, move |window, cx| on_close(window, cx));
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .id("zip-body")
                    .p_6()
                    .max_h(px(420.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("The following files or folders already exist in the extraction folder. Choose how you want to resolve these conflicts."),
                    )
                    .when_some(self.validation_error.clone(), |body, err| {
                        body.child(div().text_xs().text_color(theme.danger).child(err))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary)
                            .child(div().text_xs().text_color(theme.muted_foreground).child("Set all to:"))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(Button::new("zip-all-ow").outline().xsmall().label("Overwrite").disabled(self.pending).on_click(cx.listener(|this, _, _, cx| {
                                        this.resolutions = merge_bulk_zip_resolution(&this.resolutions, &this.conflicts, ZipResolution::Overwrite);
                                        this.validation_error = None;
                                        cx.notify();
                                    })))
                                    .child(Button::new("zip-all-rn").outline().xsmall().label("Rename (Auto Suffix)").disabled(self.pending).on_click(cx.listener(|this, _, _, cx| {
                                        this.resolutions = merge_bulk_zip_resolution(&this.resolutions, &this.conflicts, ZipResolution::Rename);
                                        this.validation_error = None;
                                        cx.notify();
                                    })))
                                    .child(Button::new("zip-all-sk").outline().xsmall().label("Skip").disabled(self.pending).on_click(cx.listener(|this, _, _, cx| {
                                        this.resolutions = merge_bulk_zip_resolution(&this.resolutions, &this.conflicts, ZipResolution::Skip);
                                        this.validation_error = None;
                                        cx.notify();
                                    }))),
                            ),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .overflow_hidden()
                            .children(self.conflicts.iter().map(|conflict| {
                                let cid = conflict.conflict_id.clone();
                                let selected = self.resolutions.get(&cid).copied();
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .px_4()
                                    .py_3()
                                    .border_b_1()
                                    .border_color(theme.border)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(div().text_sm().font_weight(gpui_kit::FontWeight::MEDIUM).child(SharedString::from(conflict.display_name.clone())))
                                            .child(div().text_xs().text_color(theme.muted_foreground).truncate().child(format!("{} · {}", conflict.target_path, conflict.kind)))
                                            .children(conflict.origin_members.iter().map(|o| {
                                                div().text_xs().text_color(theme.muted_foreground).truncate().child(format!("Origin: {o}"))
                                            })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_1()
                                            .p_1()
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(theme.secondary)
                                            .children([ZipResolution::Overwrite, ZipResolution::Rename, ZipResolution::Skip].into_iter().map(|res| {
                                                let allowed = conflict.allowed_resolutions.contains(&res);
                                                let active = selected == Some(res);
                                                let row_id = cid.clone();
                                                Button::new(SharedString::from(format!("zip-{row_id}-{}", res.label())))
                                                    .ghost()
                                                    .xsmall()
                                                    .label(res.label())
                                                    .disabled(self.pending || !allowed)
                                                    .when(active, |b| b.bg(theme.background).text_color(theme.primary))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.resolutions.insert(row_id.clone(), res);
                                                        this.validation_error = None;
                                                        cx.notify();
                                                    }))
                                            })),
                                    )
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .bg(theme.secondary)
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("zip-cancel")
                            .outline()
                            .label("Cancel")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_close = this.on_close.clone();
                                    window.defer(cx, move |window, cx| on_close(window, cx));
                                }
                            })),
                    )
                    .child(
                        Button::new("zip-confirm")
                            .primary()
                            .label("Confirm Import")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.pending {
                                    return;
                                }
                                match validate_zip_resolutions(&this.conflicts, &this.resolutions) {
                                    Ok(()) => {
                                        let on_confirm = this.on_confirm.clone();
                                        let res = this.resolutions.clone();
                                        window.defer(cx, move |window, cx| {
                                            on_confirm(res, window, cx);
                                        });
                                    }
                                    Err(err) => {
                                        this.validation_error = Some(err);
                                        cx.notify();
                                    }
                                }
                            })),
                    ),
            )
    }
}

/// Destination option inside `MoveEntryDialog` (`MoveTargetRadioGroup`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveTargetOption {
    pub id: String,
    pub name: String,
    pub path: Vec<usize>,
}

/// `MoveEntryDialog` embedding a destination radio group (`Root` or group).
pub struct MoveEntryDialog {
    pub title: String,
    pub entry_name: String,
    pub options: Vec<MoveTargetOption>,
    pub selected_id: String,
    pub pending: bool,
    focus_handle: Option<FocusHandle>,
    on_confirm: Rc<dyn Fn(String, &mut Window, &mut App)>,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl MoveEntryDialog {
    pub fn new(
        title: impl Into<String>,
        entry_name: impl Into<String>,
        options: Vec<MoveTargetOption>,
        initial_id: impl Into<String>,
        on_confirm: impl Fn(String, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            entry_name: entry_name.into(),
            options,
            selected_id: initial_id.into(),
            pending: false,
            focus_handle: None,
            on_confirm: Rc::new(on_confirm),
            on_close: Rc::new(on_close),
        }
    }

    fn has_valid_selection(&self) -> bool {
        self.options.iter().any(|o| o.id == self.selected_id)
    }
}

impl Render for MoveEntryDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let can_confirm = !self.pending && self.has_valid_selection();
        let focus_handle = match &self.focus_handle {
            Some(fh) => fh.clone(),
            None => {
                let fh = cx.focus_handle();
                fh.focus(window, cx);
                self.focus_handle = Some(fh.clone());
                fh
            }
        };
        div()
            .w_full()
            .max_w(px(440.0))
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "enter" {
                    cx.stop_propagation();
                    if !this.pending && this.has_valid_selection() {
                        let on_confirm = this.on_confirm.clone();
                        let selected = this.selected_id.clone();
                        window.defer(cx, move |window, cx| on_confirm(selected, window, cx));
                    }
                } else if key == "escape" {
                    cx.stop_propagation();
                    if !this.pending {
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                }
            }))
            .child(
                div()
                    .px_6()
                    .pt_6()
                    .pb_3()
                    .text_lg()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(SharedString::from(self.title.clone())),
            )
            .child(
                div()
                    .px_6()
                    .pb_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(format!(
                                "Select target destination for {}:",
                                self.entry_name
                            )),
                    )
                    .child(
                        div()
                            .id("move-list")
                            .flex()
                            .flex_col()
                            .gap_1()
                            .max_h(px(240.0))
                            .overflow_y_scroll()
                            .p_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .children(self.options.iter().map(|opt| {
                                let checked = self.selected_id == opt.id;
                                let opt_id = opt.id.clone();
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .when(checked, |r| r.bg(theme.accent))
                                    .child(
                                        Radio::new(SharedString::from(format!(
                                            "move-opt-{opt_id}"
                                        )))
                                        .checked(checked)
                                        .disabled(self.pending)
                                        .label(opt.name.clone())
                                        .on_change(
                                            cx.listener(move |this, _, _, cx| {
                                                this.selected_id = opt_id.clone();
                                                cx.notify();
                                            }),
                                        ),
                                    )
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .bg(theme.secondary)
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("move-cancel")
                            .ghost()
                            .label("Cancel")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_close = this.on_close.clone();
                                    window.defer(cx, move |window, cx| on_close(window, cx));
                                }
                            })),
                    )
                    .child(
                        Button::new("move-confirm")
                            .primary()
                            .label("Confirm")
                            .disabled(!can_confirm)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending && this.has_valid_selection() {
                                    let on_confirm = this.on_confirm.clone();
                                    let selected = this.selected_id.clone();
                                    window.defer(cx, move |window, cx| {
                                        on_confirm(selected, window, cx);
                                    });
                                }
                            })),
                    ),
            )
    }
}

/// Moved/renamed file relink prompt (`src/App.tsx:1285-1338`).
pub struct MoveRelinkPromptDialog {
    pub file_name: String,
    pub new_path: String,
    pub pending: bool,
    focus_handle: Option<FocusHandle>,
    on_update: Rc<dyn Fn(&mut Window, &mut App)>,
    on_remove: Rc<dyn Fn(&mut Window, &mut App)>,
    on_later: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl MoveRelinkPromptDialog {
    pub fn new(
        file_name: impl Into<String>,
        new_path: impl Into<String>,
        on_update: impl Fn(&mut Window, &mut App) + 'static,
        on_remove: impl Fn(&mut Window, &mut App) + 'static,
        on_later: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            file_name: file_name.into(),
            new_path: new_path.into(),
            pending: false,
            focus_handle: None,
            on_update: Rc::new(on_update),
            on_remove: Rc::new(on_remove),
            on_later: Rc::new(on_later),
        }
    }
}

impl Render for MoveRelinkPromptDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let focus_handle = match &self.focus_handle {
            Some(fh) => fh.clone(),
            None => {
                let fh = cx.focus_handle();
                fh.focus(window, cx);
                self.focus_handle = Some(fh.clone());
                fh
            }
        };
        div()
            .w_full()
            .max_w(px(460.0))
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.pending {
                        let on_later = this.on_later.clone();
                        window.defer(cx, move |window, cx| on_later(window, cx));
                    }
                }
            }))
            .child(
                div()
                    .px_6()
                    .pt_6()
                    .pb_3()
                    .text_lg()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child("File moved or renamed"),
            )
            .child(
                div()
                    .px_6()
                    .pb_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .child(format!("The file {} was moved or renamed to:", self.file_name)),
                    )
                    .child(
                        div()
                            .p_2()
                            .rounded_sm()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .font_family(theme.mono_font_family.clone())
                            .text_xs()
                            .text_color(theme.primary)
                            .child(SharedString::from(self.new_path.clone())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Update the collection path to keep this note linked. Later keeps the entry for you to review again. Removing an entry only removes its collection reference; it does not delete the file from disk."),
                    )
                    .child(
                        Button::new("relink-remove")
                            .ghost()
                            .small()
                            .label("Remove from collection")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_remove = this.on_remove.clone();
                                    window.defer(cx, move |window, cx| on_remove(window, cx));
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_3()
                    .px_6()
                    .py_4()
                    .bg(theme.secondary)
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("relink-later")
                            .ghost()
                            .label("Later")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_later = this.on_later.clone();
                                    window.defer(cx, move |window, cx| on_later(window, cx));
                                }
                            })),
                    )
                    .child(
                        Button::new("relink-update")
                            .primary()
                            .label("Update path")
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_update = this.on_update.clone();
                                    window.defer(cx, move |window, cx| on_update(window, cx));
                                }
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_recovery_preview_at_12000_chars() {
        let short = "hello".to_string();
        let (p, trunc) = truncate_recovery_preview(&short);
        assert_eq!(p, "hello");
        assert!(!trunc);

        let long = "é".repeat(RECOVERY_PREVIEW_MAX_CHARS + 50);
        let (p2, trunc2) = truncate_recovery_preview(&long);
        assert!(trunc2);
        assert_eq!(p2.chars().count(), RECOVERY_PREVIEW_MAX_CHARS);
    }

    #[test]
    fn zip_conflicts_enforce_allowed_resolutions_and_all_resolved() {
        let conflicts = vec![
            ZipConflictItem {
                conflict_id: "c1".into(),
                entry_id: "e1".into(),
                display_name: "a.md".into(),
                target_path: "/a.md".into(),
                origin_members: vec!["a.md".into()],
                allowed_resolutions: vec![ZipResolution::Overwrite, ZipResolution::Skip],
                kind: "file".into(),
            },
            ZipConflictItem {
                conflict_id: "c2".into(),
                entry_id: "e2".into(),
                display_name: "b.md".into(),
                target_path: "/b.md".into(),
                origin_members: vec!["b.md".into()],
                allowed_resolutions: vec![ZipResolution::Rename, ZipResolution::Skip],
                kind: "file".into(),
            },
        ];

        // Empty resolutions fail validation.
        let empty = HashMap::new();
        assert!(validate_zip_resolutions(&conflicts, &empty).is_err());

        // Bulk Overwrite only applies to c1 (c2 forbids Overwrite) -> validation still fails.
        let partial = apply_bulk_zip_resolution(&conflicts, ZipResolution::Overwrite);
        assert_eq!(partial.len(), 1);
        assert!(validate_zip_resolutions(&conflicts, &partial).is_err());

        // Bulk Skip applies to both -> passes validation.
        let all_skip = apply_bulk_zip_resolution(&conflicts, ZipResolution::Skip);
        assert!(validate_zip_resolutions(&conflicts, &all_skip).is_ok());
    }
}
