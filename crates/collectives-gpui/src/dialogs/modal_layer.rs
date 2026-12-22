use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, deferred, div, ease_out_quint, px,
};
use regex::Regex;

use crate::types::{NoticeBanner, NoticeSeverity};

/// Vertical top inset for the fixed `.app-notice` toast (clears floating header chrome).
pub const APP_NOTICE_TOP_OFFSET: f32 = 54.0;
pub const APP_NOTICE_MAX_WIDTH: f32 = 420.0;
/// Top inset clearing the 40px custom titlebar + 1px border for docked right drawers.
pub const DRAWER_TOP_OFFSET: f32 = 41.0;
/// Deferred paint priority above chart tooltips (`0`) and below popup/select menus (`100`).
pub const MODAL_LAYER_DEFERRED_PRIORITY: usize = 50;

/// Layout placement for `ModalLayerView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModalPlacement {
    #[default]
    Centered,
    RightDrawer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnouncementPriority {
    Polite,
    Assertive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnouncementRecord {
    pub key: String,
    pub message: String,
    pub priority: AnnouncementPriority,
}

pub fn announcement_key(operation: &str, entry: &str, cursor: &str) -> String {
    format!("{operation}|{entry}|{cursor}")
}

fn automatic_noise_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(saving|saved|unsaved changes|collection ready|no collection selected|keystroke|autosave)",
        )
        .expect("valid automatic noise regex")
    })
}

/// Live accessibility announcer matching `src/a11y/announcer.ts`.
/// Filters empty/initial/automatic-noise messages and deduplicates consecutive `(key, message)` pairs.
#[derive(Debug, Clone, Default)]
pub struct Announcer {
    last_key: String,
    last_message: String,
    queue: Vec<AnnouncementRecord>,
}

impl Announcer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn announce(
        &mut self,
        message: &str,
        key: impl Into<String>,
        priority: AnnouncementPriority,
        initial: bool,
    ) -> bool {
        let trimmed = message.trim();
        if trimmed.is_empty() || initial || automatic_noise_regex().is_match(trimmed) {
            return false;
        }
        let key = key.into();
        if self.last_key == key && self.last_message == trimmed {
            return false;
        }
        self.last_key = key.clone();
        self.last_message = trimmed.to_string();
        self.queue.push(AnnouncementRecord {
            key,
            message: trimmed.to_string(),
            priority,
        });
        true
    }

    pub fn polite(&mut self, message: &str, key: impl Into<String>, initial: bool) -> bool {
        self.announce(message, key, AnnouncementPriority::Polite, initial)
    }

    pub fn alert(&mut self, message: &str, key: impl Into<String>, initial: bool) -> bool {
        self.announce(message, key, AnnouncementPriority::Assertive, initial)
    }

    pub fn transition(
        &mut self,
        operation: &str,
        entry: &str,
        cursor: &str,
        message: &str,
        priority: AnnouncementPriority,
    ) -> bool {
        self.announce(
            message,
            announcement_key(operation, entry, cursor),
            priority,
            false,
        )
    }

    pub fn drain(&mut self) -> Vec<AnnouncementRecord> {
        std::mem::take(&mut self.queue)
    }

    pub fn clear(&mut self) {
        self.last_key.clear();
        self.last_message.clear();
        self.queue.clear();
    }
}

/// Nested modal tracking, backdrop pointer-down guard, pending lock, and focus restoration token.
#[derive(Debug, Default)]
pub struct ModalStack {
    active_count: usize,
    pointer_started_inside: bool,
    saved_focus: Vec<Option<FocusHandle>>,
}

impl ModalStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_count(&self) -> usize {
        self.active_count
    }

    pub fn is_root_inert(&self) -> bool {
        self.active_count > 0
    }

    pub fn acquire(&mut self, opener: Option<FocusHandle>) {
        self.active_count += 1;
        self.saved_focus.push(opener);
    }

    pub fn release(&mut self) -> Option<FocusHandle> {
        if self.active_count == 0 {
            return None;
        }
        self.active_count -= 1;
        self.saved_focus.pop().flatten()
    }

    pub fn on_backdrop_pointer_down(&mut self, started_inside: bool) {
        self.pointer_started_inside = started_inside;
    }

    /// Returns `true` if a backdrop click should request closing the top modal.
    pub fn should_close_on_backdrop_click(
        &mut self,
        clicked_backdrop: bool,
        pending: bool,
    ) -> bool {
        let should_close = clicked_backdrop && !self.pointer_started_inside && !pending;
        self.pointer_started_inside = false;
        should_close
    }

    /// Returns `true` if `Escape` should request closing the top modal.
    pub fn should_close_on_escape(pending: bool) -> bool {
        !pending
    }
}

/// Shared modal overlay wrapper enforcing backdrop click-guard, `Escape`, `pending` locking,
/// z-order occlusion (above chart tooltips, below inner popups), and centered/drawer placement.
pub struct ModalLayerView {
    pub pending: bool,
    pub max_width: f32,
    pub placement: ModalPlacement,
    pointer_started_inside: bool,
    focus_handle: FocusHandle,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
    content: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

impl ModalLayerView {
    pub fn new(
        pending: bool,
        max_width: f32,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_placement(
            ModalPlacement::Centered,
            pending,
            max_width,
            on_close,
            content,
            cx,
        )
    }

    pub fn with_placement(
        placement: ModalPlacement,
        pending: bool,
        max_width: f32,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            pending,
            max_width,
            placement,
            pointer_started_inside: false,
            focus_handle: cx.focus_handle(),
            on_close: Rc::new(on_close),
            content: Rc::new(content),
        }
    }

    pub fn set_pending(&mut self, pending: bool, cx: &mut Context<Self>) {
        if self.pending != pending {
            self.pending = pending;
            cx.notify();
        }
    }

    pub fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            if ModalStack::should_close_on_escape(self.pending) {
                let on_close = self.on_close.clone();
                window.defer(cx, move |window, cx| on_close(window, cx));
            }
        }
    }
}

impl Render for ModalLayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let child = (self.content)(window, cx);
        let is_drawer = self.placement == ModalPlacement::RightDrawer;
        let max_width = self.max_width;

        let panel = div()
            .id("modal-layer-surface")
            .w_full()
            .max_w(px(max_width))
            .when(is_drawer, |el| el.h_full().relative())
            .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                // Capture phase ensures pointer starts inside even if a child Input/Button stops propagation.
                this.pointer_started_inside = true;
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pointer_started_inside = true;
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pointer_started_inside = false;
                    cx.stop_propagation();
                }),
            )
            .child(child);

        let surface: AnyElement = if is_drawer {
            panel
                .with_animation(
                    "modal-drawer-slide-in",
                    Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
                    |el, delta| el.left(px(32.0 * (1.0 - delta))).opacity(delta),
                )
                .into_any_element()
        } else {
            panel.into_any_element()
        };

        let backdrop = div()
            .id("modal-layer-backdrop")
            .occlude()
            .absolute()
            .when(is_drawer, |el| {
                el.top(px(DRAWER_TOP_OFFSET))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .p_3()
                    .flex()
                    .items_stretch()
                    .justify_end()
            })
            .when(!is_drawer, |el| {
                el.inset_0().p_4().flex().items_center().justify_center()
            })
            .bg(theme.overlay)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                this.handle_key_down(event, window, cx);
            }))
            .on_mouse_move(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_scroll(|_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.pointer_started_inside = false;
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if !this.pointer_started_inside && !this.pending {
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                    this.pointer_started_inside = false;
                    cx.stop_propagation();
                }),
            )
            .child(surface);

        // Paint above chart tooltips (deferred priority 0) and below inner Select/popover menus (100).
        deferred(backdrop).with_priority(MODAL_LAYER_DEFERRED_PRIORITY)
    }
}

/// Fixed top-right transient notification toast (`.app-notice` at `54px` top offset).
pub fn render_app_notice(
    notice: &NoticeBanner,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let accent_color = match notice.severity {
        NoticeSeverity::Error => theme.danger,
        NoticeSeverity::Warning => theme.warning,
        NoticeSeverity::Info => theme.primary,
    };
    let icon_name = match notice.severity {
        NoticeSeverity::Error => IconName::CircleAlert,
        NoticeSeverity::Warning => IconName::TriangleAlert,
        NoticeSeverity::Info => IconName::Info,
    };

    div()
        .absolute()
        .top(px(APP_NOTICE_TOP_OFFSET))
        .right(px(16.0))
        .w_full()
        .max_w(px(APP_NOTICE_MAX_WIDTH))
        .p_3()
        .flex()
        .items_start()
        .gap_3()
        .rounded_lg()
        .bg(theme.popover)
        .border_1()
        .border_color(accent_color)
        .shadow_lg()
        .child(Icon::new(icon_name).text_color(accent_color).mt(px(2.0)))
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
                        .text_color(theme.foreground)
                        .child(SharedString::from(notice.title.clone())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(SharedString::from(notice.message.clone())),
                ),
        )
        .child(
            Button::new("dismiss-app-notice")
                .ghost()
                .xsmall()
                .icon(IconName::X)
                .on_click(move |_, window, cx| on_dismiss(window, cx)),
        )
}

/// Dismissible editor `saveNotice` / copy-feedback status banner.
pub fn render_save_notice_banner(
    message: impl Into<SharedString>,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .text_xs()
        .text_color(theme.foreground)
        .child(message.into())
        .child(
            Button::new("dismiss-save-notice")
                .ghost()
                .xsmall()
                .label("Dismiss")
                .on_click(move |_, window, cx| on_dismiss(window, cx)),
        )
}

/// Non-modal `FolderRefReadinessNotice` shown when a folder reference entry is broken.
pub fn render_folder_ref_readiness_notice(
    error_message: impl Into<SharedString>,
    retryable: bool,
    on_retry: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(theme.danger)
        .bg(theme.danger.alpha(0.12))
        .text_xs()
        .text_color(theme.foreground)
        .child(error_message.into())
        .when(retryable && on_retry.is_some(), |this| {
            let cb = on_retry.clone().unwrap();
            this.child(
                Button::new("folder-ref-retry")
                    .ghost()
                    .xsmall()
                    .label("Retry")
                    .on_click(move |_, window, cx| cb(window, cx)),
            )
        })
}

/// Reusable `confirm` / `input` modal dialog covering `NewCollection`, `NewNote`,
/// `ImportFolderName`, `SettingsRecoveryDialog`, and `Confirm` prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimpleDialogMode {
    Confirm,
    Input,
}

pub struct SimpleDialogView {
    pub title: String,
    pub message: Option<String>,
    pub mode: SimpleDialogMode,
    pub confirm_label: String,
    pub cancel_label: String,
    pub error_message: Option<String>,
    pub pending: bool,
    pub destructive: bool,
    input: Entity<InputState>,
    focus_handle: FocusHandle,
    on_confirm: Rc<dyn Fn(Option<String>, &mut Window, &mut App)>,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
    _sub: Subscription,
}

impl SimpleDialogView {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        title: impl Into<String>,
        message: Option<String>,
        mode: SimpleDialogMode,
        default_value: Option<String>,
        placeholder: Option<String>,
        confirm_label: impl Into<String>,
        cancel_label: impl Into<String>,
        on_confirm: impl Fn(Option<String>, &mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            if let Some(ph) = placeholder {
                s = s.placeholder(ph);
            }
            if let Some(val) = default_value {
                s = s.default_value(val);
            }
            s
        });
        let sub = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && !this.pending {
                this.confirm(window, cx);
            }
        });
        let focus_handle = cx.focus_handle();
        if mode == SimpleDialogMode::Input {
            input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            focus_handle.focus(window, cx);
        }

        Self {
            title: title.into(),
            message,
            mode,
            confirm_label: confirm_label.into(),
            cancel_label: cancel_label.into(),
            error_message: None,
            pending: false,
            destructive: false,
            input,
            focus_handle,
            on_confirm: Rc::new(on_confirm),
            on_close: Rc::new(on_close),
            _sub: sub,
        }
    }

    /// Preset matching `SettingsRecoveryDialog`.
    pub fn settings_recovery(
        issue_message: &str,
        error_message: Option<String>,
        pending: bool,
        on_recover: impl Fn(&mut Window, &mut App) + 'static,
        on_keep: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(
            "Settings need recovery",
            Some(format!(
                "{issue_message}\n\nThe existing file has not been changed. Resetting settings first saves an exact copy of that file for diagnosis."
            )),
            SimpleDialogMode::Confirm,
            None,
            None,
            if pending {
                "Backing up…"
            } else {
                "Back up and reset"
            },
            "Keep existing file",
            move |_, w, cx| on_recover(w, cx),
            on_keep,
            window,
            cx,
        );
        view.error_message = error_message;
        view.pending = pending;
        view
    }

    pub fn confirm(&self, window: &mut Window, cx: &mut App) {
        if self.pending {
            return;
        }
        let val = match self.mode {
            SimpleDialogMode::Input => Some(self.input.read(cx).value().trim().to_string()),
            SimpleDialogMode::Confirm => None,
        };
        let on_confirm = self.on_confirm.clone();
        window.defer(cx, move |window, cx| on_confirm(val, window, cx));
    }
}

impl Render for SimpleDialogView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .w_full()
            .max_w(px(440.0))
            .flex()
            .flex_col()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !this.pending {
                        let on_close = this.on_close.clone();
                        window.defer(cx, move |window, cx| on_close(window, cx));
                    }
                } else if event.keystroke.key == "enter" && this.mode == SimpleDialogMode::Confirm {
                    cx.stop_propagation();
                    if !this.pending {
                        this.confirm(window, cx);
                    }
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .pt_6()
                    .pb_4()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .child(SharedString::from(self.title.clone())),
                    )
                    .child(
                        Button::new("simple-dlg-close")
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
                    .px_6()
                    .pb_6()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when_some(self.message.clone(), |body, msg| {
                        body.child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(SharedString::from(msg)),
                        )
                    })
                    .when(self.mode == SimpleDialogMode::Input, |body| {
                        body.child(Input::new(&self.input).disabled(self.pending))
                    })
                    .when_some(self.error_message.clone(), |body, err| {
                        body.child(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .child(SharedString::from(err)),
                        )
                    }),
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
                        Button::new("simple-dlg-cancel")
                            .ghost()
                            .label(self.cancel_label.clone())
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.pending {
                                    let on_close = this.on_close.clone();
                                    window.defer(cx, move |window, cx| on_close(window, cx));
                                }
                            })),
                    )
                    .child(
                        Button::new("simple-dlg-confirm")
                            .when(self.destructive, |b| b.danger())
                            .when(!self.destructive, |b| b.primary())
                            .label(self.confirm_label.clone())
                            .disabled(self.pending)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm(window, cx);
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcer_filters_noise_initial_and_duplicates() {
        let mut a = Announcer::new();
        assert!(!a.polite("", "k1", false));
        assert!(!a.polite("   ", "k1", false));
        assert!(!a.polite("Folder opened", "k1", true));
        assert!(!a.polite("Saving note...", "k2", false));
        assert!(!a.polite("Saved", "k3", false));
        assert!(!a.polite("Unsaved changes", "k4", false));
        assert!(!a.polite("Collection ready", "k5", false));
        assert!(!a.polite("Autosave complete", "k6", false));

        assert!(a.alert("Disk full", "err|1", false));
        assert!(!a.alert("Disk full", "err|1", false)); // duplicate suppressed
        assert!(a.alert("Disk full", "err|2", false)); // distinct key passes
        assert!(a.transition(
            "rename",
            "a.md",
            "b.md",
            "Renamed a.md to b.md",
            AnnouncementPriority::Polite
        ));

        let drained = a.drain();
        assert_eq!(drained.len(), 3);
        assert_eq!(drained[0].priority, AnnouncementPriority::Assertive);
        assert_eq!(drained[2].key, "rename|a.md|b.md");
    }

    #[test]
    fn modal_stack_guards_backdrop_pointer_drag_and_pending() {
        let mut stack = ModalStack::new();
        assert!(!stack.is_root_inert());
        stack.acquire(None);
        assert!(stack.is_root_inert());
        stack.acquire(None);
        assert_eq!(stack.active_count(), 2);

        // Pointer started inside dialog -> dragging out to backdrop must NOT close.
        stack.on_backdrop_pointer_down(true);
        assert!(!stack.should_close_on_backdrop_click(true, false));

        // Pointer started on backdrop -> closes when not pending.
        stack.on_backdrop_pointer_down(false);
        assert!(!stack.should_close_on_backdrop_click(true, true));
        stack.on_backdrop_pointer_down(false);
        assert!(stack.should_close_on_backdrop_click(true, false));

        assert!(!ModalStack::should_close_on_escape(true));
        assert!(ModalStack::should_close_on_escape(false));

        stack.release();
        assert!(stack.is_root_inert());
        stack.release();
        assert!(!stack.is_root_inert());
    }
}
