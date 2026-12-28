use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, BorrowAppContext as _, Bounds, Context, Entity, Global,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    TitlebarOptions, WeakEntity, Window, WindowBounds, WindowControlArea, WindowKind,
    WindowOptions, div, point, px, size,
};

use crate::platform::{QuickNoteJournalEntry, WindowPosition};
use crate::types::QuickNoteSaveStatus;

pub const QUICK_NOTES_AUTOSAVE_MS: u64 = 200;
pub const QUICK_NOTES_MIN_WIDTH: f64 = 280.0;
pub const QUICK_NOTES_MIN_HEIGHT: f64 = 260.0;
pub const QUICK_NOTES_MARGIN: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorWorkArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickNotesGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

/// Compute Quick Notes companion window geometry matching `src/platform/quickNotesWindow.ts`.
pub fn compute_quick_notes_geometry(
    stored: Option<WindowPosition>,
    monitors: &[MonitorWorkArea],
    fallback: MonitorWorkArea,
) -> QuickNotesGeometry {
    let valid_stored = stored.filter(|p| p.x.is_finite() && p.y.is_finite());
    let area = valid_stored
        .and_then(|pos| {
            monitors.iter().copied().find(|m| {
                pos.x >= m.x && pos.y >= m.y && pos.x < m.x + m.width && pos.y < m.y + m.height
            })
        })
        .unwrap_or(fallback);

    let avail_w = area.width.max(QUICK_NOTES_MIN_WIDTH + 32.0);
    let avail_h = area.height.max(QUICK_NOTES_MIN_HEIGHT + 64.0);
    let width = (avail_w / 4.0)
        .max(QUICK_NOTES_MIN_WIDTH)
        .min(avail_w - 32.0);
    let height = (avail_h / 2.0)
        .max(QUICK_NOTES_MIN_HEIGHT)
        .min(avail_h - 64.0);
    let min_width = QUICK_NOTES_MIN_WIDTH.min(width);
    let min_height = QUICK_NOTES_MIN_HEIGHT.min(height);

    let (x, y) = if let Some(pos) = valid_stored {
        let max_x =
            (area.x + avail_w - width - QUICK_NOTES_MARGIN).max(area.x + QUICK_NOTES_MARGIN);
        let max_y =
            (area.y + avail_h - height - QUICK_NOTES_MARGIN).max(area.y + QUICK_NOTES_MARGIN);
        (
            pos.x.clamp(area.x + QUICK_NOTES_MARGIN, max_x),
            pos.y.clamp(area.y + QUICK_NOTES_MARGIN, max_y),
        )
    } else {
        (
            area.x + (avail_w - width) / 2.0,
            area.y + (avail_h - height) / 2.0,
        )
    };

    QuickNotesGeometry {
        x,
        y,
        width,
        height,
        min_width,
        min_height,
    }
}

/// Derive display title matching `quickNoteDisplayTitle` in `src/features/quickNotes/application.ts`.
pub fn quick_note_display_title(title: Option<&str>, content: &str) -> String {
    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        return t.to_string();
    }
    content
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
        .unwrap_or_else(|| "Untitled".to_string())
}

/// Exact 7-state `QuickNoteSaveStatus` label and danger flag matching `QuickNoteEditor.tsx`.
pub fn quick_note_status_label(
    status: QuickNoteSaveStatus,
    journal_safe: bool,
    dirty: bool,
) -> (&'static str, bool) {
    match status {
        QuickNoteSaveStatus::Conflict => ("Save conflict", true),
        QuickNoteSaveStatus::Missing => ("Saved note missing", true),
        QuickNoteSaveStatus::Error => ("Save failed", true),
        QuickNoteSaveStatus::Saving => ("Saving…", false),
        _ if !journal_safe && dirty => ("Not yet safe — save needed", false),
        QuickNoteSaveStatus::Journaled | QuickNoteSaveStatus::Unsafe => ("Pending save", false),
        QuickNoteSaveStatus::Saved if dirty => ("Pending save", false),
        QuickNoteSaveStatus::Saved => ("Saved", false),
    }
}

/// Safe-close barrier check matching `QuickNoteSessionState.canClose`.
pub fn can_safely_close_quick_note(status: QuickNoteSaveStatus, dirty: bool, saving: bool) -> bool {
    !dirty
        && !saving
        && !matches!(
            status,
            QuickNoteSaveStatus::Conflict
                | QuickNoteSaveStatus::Missing
                | QuickNoteSaveStatus::Error
        )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickNoteSummaryItem {
    pub id: String,
    pub title: Option<String>,
    pub display_title: String,
    pub revision: u64,
    pub updated_at_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickNoteActiveState {
    pub id: String,
    pub revision: u64,
    pub title: Option<String>,
    pub content: String,
    pub saved_content: String,
    pub dirty: bool,
    pub saving: bool,
    pub journal_safe: bool,
    pub status: QuickNoteSaveStatus,
    pub error: Option<String>,
}

impl QuickNoteActiveState {
    pub fn display_title(&self) -> String {
        quick_note_display_title(self.title.as_deref(), &self.content)
    }

    pub fn can_close(&self) -> bool {
        can_safely_close_quick_note(self.status, self.dirty, self.saving)
    }
}

/// Refreshed companion state returned after a bulk Quick Notes delete operation.
#[derive(Debug, Clone)]
pub struct BulkDeleteViewUpdate {
    pub notes: Vec<QuickNoteSummaryItem>,
    pub active: Option<QuickNoteActiveState>,
    pub recoveries: Vec<QuickNoteJournalEntry>,
    pub recovery_errors: Vec<String>,
}

/// Global singleton handle preventing duplicate Quick Notes companion windows.
#[derive(Default)]
pub struct QuickNotesWindowHandle {
    pub handle: Option<AnyWindowHandle>,
    pub view: Option<WeakEntity<QuickNotesCompanionView>>,
}

impl Global for QuickNotesWindowHandle {}

/// Returns `true` when the Quick Notes companion window is currently open.
pub fn is_quick_notes_window_open(cx: &App) -> bool {
    cx.has_global::<QuickNotesWindowHandle>()
        && cx
            .global::<QuickNotesWindowHandle>()
            .handle
            .is_some_and(|handle| cx.windows().contains(&handle))
}

/// If the Quick Notes companion window is currently open, request a safe close through
/// `allow_os_close` and return `true` (meaning the toggle handled an open window).
/// Returns `false` if no live Quick Notes window exists.
pub fn close_quick_notes_window_if_open(cx: &mut App) -> bool {
    if !cx.has_global::<QuickNotesWindowHandle>() {
        return false;
    }
    let (handle, view_weak) = {
        let g = cx.global::<QuickNotesWindowHandle>();
        (g.handle, g.view.clone())
    };
    let Some(handle) = handle else {
        return false;
    };
    let closed_or_active = handle.update(cx, |_, window, cx| {
        let can_close = view_weak
            .as_ref()
            .and_then(|weak| {
                weak.update(cx, |this, cx| this.allow_os_close(window, cx))
                    .ok()
            })
            .unwrap_or(true);
        if can_close {
            window.remove_window();
        } else {
            window.activate_window();
        }
    });
    if closed_or_active.is_ok() {
        true
    } else {
        cx.update_global::<QuickNotesWindowHandle, _>(|g, _| {
            g.handle = None;
            g.view = None;
        });
        false
    }
}

/// Persistence and platform callback hooks for `QuickNotesCompanionView`.
#[derive(Clone, Default)]
pub struct QuickNotesCallbacks {
    pub on_create: Option<Rc<dyn Fn() -> Result<QuickNoteActiveState, String>>>,
    pub on_select: Option<Rc<dyn Fn(&str) -> Result<QuickNoteActiveState, String>>>,
    pub on_save: Option<Rc<dyn Fn(&QuickNoteActiveState) -> Result<QuickNoteActiveState, String>>>,
    pub on_rename:
        Option<Rc<dyn Fn(&str, u64, Option<String>) -> Result<QuickNoteActiveState, String>>>,
    pub on_delete: Option<Rc<dyn Fn(&str, u64) -> Result<(), String>>>,
    pub on_delete_selected: Option<Rc<dyn Fn(&[String]) -> Result<BulkDeleteViewUpdate, String>>>,
    pub on_delete_all: Option<Rc<dyn Fn() -> Result<BulkDeleteViewUpdate, String>>>,
    pub on_close: Option<Rc<dyn Fn() -> Result<(), String>>>,
    pub on_keep_draft:
        Option<Rc<dyn Fn(&QuickNoteActiveState) -> Result<QuickNoteActiveState, String>>>,
    pub on_use_saved: Option<Rc<dyn Fn(&str) -> Result<Option<QuickNoteActiveState>, String>>>,
    pub on_save_orphan:
        Option<Rc<dyn Fn(&QuickNoteJournalEntry) -> Result<QuickNoteActiveState, String>>>,
    pub on_discard_recovery: Option<Rc<dyn Fn(&str) -> Result<(), String>>>,
    pub on_set_topmost: Option<Rc<dyn Fn(bool) -> Result<(), String>>>,
    pub on_save_position: Option<Rc<dyn Fn(WindowPosition) -> Result<(), String>>>,
    pub on_refresh: Option<
        Rc<
            dyn Fn() -> Result<
                (
                    Vec<QuickNoteSummaryItem>,
                    Vec<QuickNoteJournalEntry>,
                    Vec<String>,
                ),
                String,
            >,
        >,
    >,
    pub on_closed: Option<Rc<dyn Fn(&mut App)>>,
}

#[derive(Debug, Clone)]
enum ConfirmModal {
    DeleteActive,
    DeleteSelected(Vec<String>),
    DeleteAll,
    DiscardActiveDraft,
    DiscardOrphan(QuickNoteJournalEntry),
}

#[cfg(windows)]
fn win32_hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::RawWindowHandle;

    if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        return Some(win32.hwnd.get());
    }
    None
}

#[cfg(windows)]
fn apply_windows_topmost(window: &Window, topmost: bool) {
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const HWND_TOPMOST: isize = -1;
    const HWND_NOTOPMOST: isize = -2;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
    }

    if let Some(hwnd) = win32_hwnd(window) {
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

#[cfg(not(windows))]
fn apply_windows_topmost(_window: &Window, _topmost: bool) {}

#[cfg(windows)]
fn is_windows_window_foreground(window: &Window) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
    }
    let Some(hwnd) = win32_hwnd(window) else {
        return false;
    };
    unsafe { GetForegroundWindow() == hwnd }
}

#[cfg(not(windows))]
fn is_windows_window_foreground(window: &Window) -> bool {
    window.is_window_active()
}

#[cfg(windows)]
fn bring_windows_window_to_foreground(window: &Window) {
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsIconic(hwnd: isize) -> i32;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
    }

    let Some(hwnd) = win32_hwnd(window) else {
        return;
    };
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
    }
}

#[cfg(not(windows))]
fn bring_windows_window_to_foreground(_window: &Window) {}

fn current_window_screen_position(window: &Window) -> WindowPosition {
    let bounds = window.window_bounds().get_bounds();
    WindowPosition {
        x: f64::from(bounds.origin.x),
        y: f64::from(bounds.origin.y),
    }
}

/// Companion Quick Notes view hosted inside the singleton frameless GPUI window.
pub struct QuickNotesCompanionView {
    pub notes: Vec<QuickNoteSummaryItem>,
    pub active: Option<QuickNoteActiveState>,
    pub recoveries: Vec<QuickNoteJournalEntry>,
    pub recovery_errors: Vec<String>,
    pub orphan: Option<QuickNoteJournalEntry>,
    pub library_open: bool,
    pub renaming: bool,
    pub always_on_top: bool,
    pub busy: bool,
    pub window_error: Option<String>,
    selected_note_ids: HashSet<String>,
    confirm_modal: Option<ConfirmModal>,
    editor_state: Entity<EditorState>,
    title_input: Entity<InputState>,
    _autosave_task: Option<Task<()>>,
    autosave_gen: u64,
    syncing_editor: bool,
    callbacks: QuickNotesCallbacks,
    _subs: Vec<Subscription>,
}

impl QuickNotesCompanionView {
    pub fn new(
        initial_notes: Vec<QuickNoteSummaryItem>,
        initial_active: Option<QuickNoteActiveState>,
        initial_recoveries: Vec<QuickNoteJournalEntry>,
        always_on_top: bool,
        callbacks: QuickNotesCallbacks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_content = initial_active
            .as_ref()
            .map(|a| a.content.clone())
            .unwrap_or_default();
        let editor_state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .soft_wrap(true)
                .line_number(false)
                .placeholder("Write a quick note…")
                .default_value(initial_content)
        });
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Untitled"));

        let ed_sub = cx.subscribe(&editor_state, |this, ed, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && !this.syncing_editor && !this.busy {
                let text = ed.read(cx).value().to_string();
                if let Some(active) = &mut this.active
                    && active.content != text
                {
                    active.content = text;
                    active.dirty = true;
                    // Never clear Conflict/Missing status on edit — user must explicitly review (DEC-021).
                    if !matches!(
                        active.status,
                        QuickNoteSaveStatus::Conflict | QuickNoteSaveStatus::Missing
                    ) {
                        active.status = QuickNoteSaveStatus::Journaled;
                        active.error = None;
                        this.schedule_autosave(cx);
                    }
                    cx.notify();
                }
            }
        });

        let title_sub = cx.subscribe_in(
            &title_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.commit_rename(true, window, cx),
                InputEvent::Blur => this.commit_rename(false, window, cx),
                _ => {}
            },
        );

        let bounds_sub = cx.observe_window_bounds(window, |this, window, _cx| {
            if let Some(save_pos) = &this.callbacks.on_save_position {
                let _ = save_pos(current_window_screen_position(window));
            }
        });

        apply_windows_topmost(window, always_on_top);
        if initial_active.is_some() {
            editor_state.update(cx, |s, cx| s.focus(window, cx));
        }

        Self {
            notes: initial_notes,
            active: initial_active,
            recoveries: initial_recoveries,
            recovery_errors: Vec::new(),
            orphan: None,
            library_open: false,
            renaming: false,
            always_on_top,
            busy: false,
            window_error: None,
            selected_note_ids: HashSet::new(),
            confirm_modal: None,
            editor_state,
            title_input,
            _autosave_task: None,
            autosave_gen: 0,
            syncing_editor: false,
            callbacks,
            _subs: vec![ed_sub, title_sub, bounds_sub],
        }
    }

    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave_gen = self.autosave_gen.wrapping_add(1);
        let generation = self.autosave_gen;
        self._autosave_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(QUICK_NOTES_AUTOSAVE_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.autosave_gen == generation {
                    this.flush_active(cx);
                }
            });
        }));
    }

    pub fn flush_active(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(snapshot) = self.active.clone() else {
            return true;
        };
        if !snapshot.dirty {
            return snapshot.can_close();
        }
        if matches!(
            snapshot.status,
            QuickNoteSaveStatus::Conflict | QuickNoteSaveStatus::Missing
        ) {
            return false;
        }
        let Some(on_save) = self.callbacks.on_save.clone() else {
            if let Some(a) = &mut self.active {
                a.dirty = false;
                a.status = QuickNoteSaveStatus::Saved;
                a.saved_content = a.content.clone();
            }
            cx.notify();
            return true;
        };
        if let Some(a) = &mut self.active {
            a.saving = true;
            a.status = QuickNoteSaveStatus::Saving;
            a.error = None;
        }
        cx.notify();
        match on_save(&snapshot) {
            Ok(saved) => {
                self.active = Some(saved.clone());
                self.upsert_summary(&saved);
                cx.notify();
                saved.can_close()
            }
            Err(err) => {
                if let Some(a) = &mut self.active {
                    a.saving = false;
                    a.status = QuickNoteSaveStatus::Error;
                    a.error = Some(err);
                }
                cx.notify();
                false
            }
        }
    }

    fn upsert_summary(&mut self, note: &QuickNoteActiveState) {
        let item = QuickNoteSummaryItem {
            id: note.id.clone(),
            title: note.title.clone(),
            display_title: note.display_title(),
            revision: note.revision,
            updated_at_label: "Just now".into(),
        };
        if let Some(existing) = self.notes.iter_mut().find(|n| n.id == note.id) {
            *existing = item;
        } else {
            self.notes.insert(0, item);
        }
    }

    fn set_active_note(
        &mut self,
        note: QuickNoteActiveState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content = note.content.clone();
        self.upsert_summary(&note);
        self.active = Some(note);
        self.orphan = None;
        self.library_open = false;
        self.selected_note_ids.clear();
        self.renaming = false;
        self.syncing_editor = true;
        self.editor_state
            .update(cx, |s, cx| s.set_value(content, window, cx));
        self.syncing_editor = false;
        self.editor_state.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn apply_bulk_delete_update(
        &mut self,
        update: BulkDeleteViewUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prev_active_id = self.active.as_ref().map(|a| a.id.clone());
        self.notes = update.notes;
        self.recoveries = update.recoveries;
        self.recovery_errors = update.recovery_errors;
        self.selected_note_ids.clear();
        self.renaming = false;
        self.window_error = None;

        match update.active {
            Some(next_active) => {
                let changed = prev_active_id.as_deref() != Some(next_active.id.as_str());
                let content = next_active.content.clone();
                self.active = Some(next_active);
                if changed {
                    self.syncing_editor = true;
                    self.editor_state
                        .update(cx, |s, cx| s.set_value(content, window, cx));
                    self.syncing_editor = false;
                }
            }
            None => {
                self.active = None;
                self.syncing_editor = true;
                self.editor_state
                    .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                self.syncing_editor = false;
            }
        }
        cx.notify();
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.library_open && !self.renaming && self.active.is_some() {
            self.editor_state.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = &self.active else {
            return;
        };
        let current = active.display_title();
        self.renaming = true;
        self.title_input
            .update(cx, |s, cx| s.set_value(current, window, cx));
        self.title_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn commit_rename(&mut self, refocus_editor: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.renaming {
            return;
        }
        let raw = self.title_input.read(cx).value().trim().to_string();
        let next_title = (!raw.is_empty()).then_some(raw);
        self.renaming = false;
        if let Some(active) = &mut self.active {
            let id = active.id.clone();
            let rev = active.revision;
            let prev_title = active.title.clone();
            active.title = next_title.clone();
            if let Some(cb) = self.callbacks.on_rename.clone() {
                match cb(&id, rev, next_title) {
                    Ok(updated) => {
                        self.upsert_summary(&updated);
                        self.active = Some(updated);
                    }
                    Err(err) => {
                        active.title = prev_title;
                        active.error = Some(err);
                    }
                }
            } else {
                let cloned = active.clone();
                self.upsert_summary(&cloned);
            }
        }
        if refocus_editor {
            self.editor_state.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn toggle_always_on_top(&mut self, next: bool, window: &Window, cx: &mut Context<Self>) {
        let previous = self.always_on_top;
        self.always_on_top = next;
        self.window_error = None;
        if let Some(cb) = &self.callbacks.on_set_topmost
            && let Err(err) = cb(next)
        {
            // Roll back UI state on persistence/platform failure (DEC-025).
            self.always_on_top = previous;
            self.window_error = Some(format!("Could not change Always on top: {err}"));
            cx.notify();
            return;
        }
        apply_windows_topmost(window, next);
        cx.notify();
    }

    /// Safe-close barrier shared by the custom close button, Escape, and OS close events (`DEC-021`/`DEC-025`).
    pub fn allow_os_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.busy || self.confirm_modal.is_some() {
            return false;
        }
        if let Some(save_pos) = &self.callbacks.on_save_position {
            let _ = save_pos(current_window_screen_position(window));
        }
        self.window_error = None;
        loop {
            if !self.flush_active(cx) {
                self.window_error = Some("Save needs attention. Your note is kept open.".into());
                cx.notify();
                return false;
            }
            if !self.active.as_ref().is_some_and(|a| a.dirty || a.saving) {
                break;
            }
        }
        if let Some(on_close) = self.callbacks.on_close.clone()
            && let Err(err) = on_close()
        {
            self.window_error = Some(err);
            cx.notify();
            return false;
        }
        if cx.has_global::<QuickNotesWindowHandle>() {
            cx.update_global::<QuickNotesWindowHandle, _>(|g, _| {
                g.handle = None;
                g.view = None;
            });
        }
        if let Some(on_closed) = self.callbacks.on_closed.clone() {
            cx.defer(move |cx| on_closed(cx));
        }
        true
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.allow_os_close(window, cx) {
            window.remove_window();
        }
    }

    fn refresh_library(&mut self, cx: &mut Context<Self>) {
        if let Some(cb) = &self.callbacks.on_refresh {
            match cb() {
                Ok((notes, recoveries, errors)) => {
                    self.notes = notes;
                    self.recoveries = recoveries;
                    self.recovery_errors = errors;
                    let valid_ids: HashSet<&str> =
                        self.notes.iter().map(|n| n.id.as_str()).collect();
                    self.selected_note_ids
                        .retain(|id| valid_ids.contains(id.as_str()));
                }
                Err(err) => self.window_error = Some(err),
            }
            cx.notify();
        }
    }
}

impl Render for QuickNotesCompanionView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let blocked = self.busy || self.confirm_modal.is_some();
        let recovery_count = self.recoveries.len();

        let (status_text, status_danger) = self
            .active
            .as_ref()
            .map(|a| quick_note_status_label(a.status, a.journal_safe, a.dirty))
            .unwrap_or(("", false));

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                    && event.keystroke.modifiers.shift
                    && key.eq_ignore_ascii_case("q")
                {
                    cx.stop_propagation();
                    this.request_close(window, cx);
                    return;
                }
                if (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
                    && key == "s"
                {
                    cx.stop_propagation();
                    this.flush_active(cx);
                    return;
                }
                if key == "escape" {
                    cx.stop_propagation();
                    if this.renaming {
                        this.renaming = false;
                        this.editor_state.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    } else if this.confirm_modal.is_some() {
                        this.confirm_modal = None;
                        cx.notify();
                    } else if this.library_open {
                        this.library_open = false;
                        this.selected_note_ids.clear();
                        this.editor_state.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    } else {
                        this.request_close(window, cx);
                    }
                }
            }))
                    // Custom frameless header: New | draggable title bar | Library + recovery badge | Close
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .px_2()
                            .h(px(36.0))
                            .w_full()
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(theme.border.alpha(0.5))
                            .child(
                                div().flex_shrink_0().child(
                                    Button::new("qn-new")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Plus)
                                        .tooltip("New Quick Note")
                                        .disabled(blocked)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            if !this.flush_active(cx) {
                                                this.window_error = Some("Save needs attention before creating a new note.".into());
                                                cx.notify();
                                                return;
                                            }
                                            if let Some(cb) = this.callbacks.on_create.clone() {
                                                match cb() {
                                                    Ok(note) => this.set_active_note(note, window, cx),
                                                    Err(err) => {
                                                        this.window_error = Some(err);
                                                        cx.notify();
                                                    }
                                                }
                                            }
                                        })),
                                ),
                            )
                            // Native draggable title bar region (`WindowControlArea::Drag` for Windows
                            // `WM_NCHITTEST -> HTCAPTION` and `start_window_move()` for Linux/Wayland).
                            .child({
                                #[allow(unused_mut)]
                                let mut drag_bar = div()
                                    .id("qn-drag-bar")
                                    .flex_1()
                                    .min_w(px(24.0))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .window_control_area(WindowControlArea::Drag)
                                    .cursor_grab()
                                    .child(
                                        div()
                                            .w(px(36.0))
                                            .h(px(4.0))
                                            .rounded_full()
                                            .bg(theme.border),
                                    );
                                #[cfg(not(windows))]
                                {
                                    drag_bar = drag_bar.on_mouse_down(
                                        MouseButton::Left,
                                        |_, window, _| {
                                            window.start_window_move();
                                        },
                                    );
                                }
                                drag_bar
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new("qn-library-toggle")
                                            .ghost()
                                            .small()
                                            .icon(IconName::List)
                                            .tooltip("Notes library")
                                            .when(recovery_count > 0, |b| b.label(format!("{recovery_count}")))
                                            .disabled(blocked)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.library_open = !this.library_open;
                                                if this.library_open {
                                                    this.refresh_library(cx);
                                                } else {
                                                    this.selected_note_ids.clear();
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("qn-close")
                                            .ghost()
                                            .small()
                                            .icon(IconName::X)
                                            .tooltip("Close Quick Notes")
                                            .disabled(blocked)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.request_close(window, cx);
                                            })),
                                    ),
                            ),
                    )
            // Error banners
            .when_some(self.window_error.clone(), |root, err| {
                root.child(
                    div()
                        .mx_4()
                        .my_1()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.danger)
                        .bg(theme.danger.alpha(0.12))
                        .text_xs()
                        .child(err),
                )
            })
            .when(!self.recovery_errors.is_empty(), |root| {
                root.child(
                    div()
                        .mx_4()
                        .my_1()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.danger)
                        .bg(theme.danger.alpha(0.12))
                        .text_xs()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child("Some recovery data needs attention. Original data has been kept.")
                        .children(self.recovery_errors.iter().cloned().map(|msg| div().child(msg))),
                )
            })
            // Main content area: editor kept mounted; library overlays seamlessly
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    // Editor / Empty / Orphan surface (always mounted)
                    .child(if let Some(active) = self.active.clone() {
                        let is_conflict = active.status == QuickNoteSaveStatus::Conflict;
                        let is_missing = active.status == QuickNoteSaveStatus::Missing;
                        div()
                            .flex()
                            .flex_col()
                            .size_full()
                            // Inline click-to-edit title
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .child(if self.renaming {
                                        Input::new(&self.title_input)
                                            .disabled(blocked)
                                            .into_any_element()
                                    } else {
                                        div()
                                            .id("qn-title-btn")
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .truncate()
                                            .cursor_text()
                                            .hover(|s| s.text_color(theme.primary))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                if !this.busy {
                                                    this.begin_rename(window, cx);
                                                }
                                            }))
                                            .child(SharedString::from(active.display_title()))
                                            .into_any_element()
                                    }),
                            )
                            .when_some(active.error.clone(), |col, err| {
                                col.child(
                                    div()
                                        .mx_3()
                                        .mb_2()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(theme.danger)
                                        .bg(theme.danger.alpha(0.12))
                                        .text_xs()
                                        .child(err),
                                )
                            })
                            .when(is_conflict || is_missing, |col| {
                                col.child(
                                    div()
                                        .id("qn-conflict-box")
                                        .mx_3()
                                        .mb_2()
                                        .p_3()
                                        .max_h(px(210.0))
                                        .overflow_y_scroll()
                                        .rounded_md()
                                        .bg(theme.warning.alpha(0.12))
                                        .text_xs()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .child(div().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Review before continuing"))
                                        .child("Your local text is kept in the editor. The latest saved version is shown below.")
                                        .child(
                                            div()
                                                .p_2()
                                                .rounded_sm()
                                                .bg(theme.secondary)
                                                .font_family(theme.mono_font_family.clone())
                                                .child(SharedString::from(active.saved_content.clone())),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_2()
                                                .when(is_conflict, |row| {
                                                    row.child(
                                                        Button::new("qn-keep-draft")
                                                            .outline()
                                                            .xsmall()
                                                            .label("Replace saved version with my draft")
                                                            .disabled(blocked)
                                                            .on_click(cx.listener(|this, _, window, cx| {
                                                                let Some(snap) = this.active.clone() else { return; };
                                                                if let Some(cb) = this.callbacks.on_keep_draft.clone() {
                                                                    match cb(&snap) {
                                                                        Ok(updated) => this.set_active_note(updated, window, cx),
                                                                        Err(err) => {
                                                                            this.window_error = Some(err);
                                                                            cx.notify();
                                                                        }
                                                                    }
                                                                }
                                                            })),
                                                    )
                                                })
                                                .child(
                                                    Button::new("qn-discard-active")
                                                        .ghost()
                                                        .xsmall()
                                                        .label("Discard local draft…")
                                                        .disabled(blocked)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.confirm_modal = Some(ConfirmModal::DiscardActiveDraft);
                                                            cx.notify();
                                                        })),
                                                ),
                                        ),
                                )
                            })
                            // Seamless full-height editor (no border, no card box, no line-number gutter)
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .px_2()
                                    .pb_2()
                                    .child(
                                        Editor::new(&self.editor_state)
                                            .appearance(false)
                                            .bordered(false)
                                            .h_full()
                                            .w_full()
                                            .font_family(theme.font_family.clone())
                                            .text_size(theme.font_size)
                                            .disabled(blocked),
                                    ),
                            )
                            .into_any_element()
                    } else if let Some(orphan) = self.orphan.clone() {
                        div()
                            .p_6()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(div().text_base().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Recovered draft"))
                            .child(div().text_xs().text_color(theme.muted_foreground).child("The original saved note is missing. Your recovered text has been kept."))
                            .child(
                                div()
                                    .id("qn-orphan-preview")
                                    .p_3()
                                    .min_h(px(180.0))
                                    .max_h(px(280.0))
                                    .overflow_y_scroll()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.secondary)
                                    .font_family(theme.mono_font_family.clone())
                                    .text_xs()
                                    .child(SharedString::from(orphan.draft.content.clone())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        Button::new("qn-orphan-save")
                                            .primary()
                                            .small()
                                            .label("Save as a new Quick Note")
                                            .disabled(blocked)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if let Some(cb) = this.callbacks.on_save_orphan.clone() {
                                                    match cb(&orphan) {
                                                        Ok(note) => this.set_active_note(note, window, cx),
                                                        Err(err) => {
                                                            this.window_error = Some(err);
                                                            cx.notify();
                                                        }
                                                    }
                                                }
                                            })),
                                    )
                                    .child(
                                        Button::new("qn-orphan-discard")
                                            .ghost()
                                            .small()
                                            .label("Discard recovered draft…")
                                            .disabled(blocked)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(entry) = this.orphan.clone() {
                                                    this.confirm_modal = Some(ConfirmModal::DiscardOrphan(entry));
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .size_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .p_6()
                            .child(Icon::new(IconName::SquarePen).size(px(28.0)).text_color(theme.muted_foreground))
                            .child(div().text_base().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Keep a thought close"))
                            .child(div().text_xs().text_color(theme.muted_foreground).child("Create a note or open one from your list. You can come back to it from any collection."))
                            .into_any_element()
                    })
                    // Full-width seamless library overlay (editor stays mounted underneath)
                    .when(self.library_open, |container| {
                        let active_id = self.active.as_ref().map(|a| a.id.clone());
                        let total_notes = self.notes.len();
                        let selected_count = self
                            .notes
                            .iter()
                            .filter(|n| self.selected_note_ids.contains(&n.id))
                            .count();
                        let all_selected = total_notes > 0 && selected_count == total_notes;

                        container.child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(theme.background)
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                // Compact bulk-action toolbar at top of library
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .px_3()
                                        .py_2()
                                        .flex_shrink_0()
                                        .border_b_1()
                                        .border_color(theme.border.alpha(0.5))
                                        .child(
                                            Checkbox::new("qn-select-all")
                                                .checked(all_selected)
                                                .disabled(blocked || total_notes == 0)
                                                .label("All")
                                                .on_change(cx.listener(
                                                    |this, checked: &bool, _, cx| {
                                                        if *checked {
                                                            this.selected_note_ids = this
                                                                .notes
                                                                .iter()
                                                                .map(|n| n.id.clone())
                                                                .collect();
                                                        } else {
                                                            this.selected_note_ids.clear();
                                                        }
                                                        cx.notify();
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    Button::new("qn-delete-selected")
                                                        .danger()
                                                        .xsmall()
                                                        .label(format!(
                                                            "Delete selected ({selected_count})"
                                                        ))
                                                        .disabled(blocked || selected_count == 0)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            if !this.flush_active(cx) {
                                                                this.window_error = Some(
                                                                    "Save needs attention before deleting notes."
                                                                        .into(),
                                                                );
                                                                cx.notify();
                                                                return;
                                                            }
                                                            let ids: Vec<String> = this
                                                                .notes
                                                                .iter()
                                                                .filter(|n| {
                                                                    this.selected_note_ids
                                                                        .contains(&n.id)
                                                                })
                                                                .map(|n| n.id.clone())
                                                                .collect();
                                                            if !ids.is_empty() {
                                                                this.confirm_modal = Some(
                                                                    ConfirmModal::DeleteSelected(
                                                                        ids,
                                                                    ),
                                                                );
                                                                cx.notify();
                                                            }
                                                        })),
                                                )
                                                .child(
                                                    Button::new("qn-delete-all")
                                                        .outline()
                                                        .xsmall()
                                                        .label("Delete all")
                                                        .disabled(blocked || total_notes == 0)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            if !this.flush_active(cx) {
                                                                this.window_error = Some(
                                                                    "Save needs attention before deleting all notes."
                                                                        .into(),
                                                                );
                                                                cx.notify();
                                                                return;
                                                            }
                                                            if !this.notes.is_empty() {
                                                                this.confirm_modal =
                                                                    Some(ConfirmModal::DeleteAll);
                                                                cx.notify();
                                                            }
                                                        })),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("qn-library-list")
                                        .flex_1()
                                        .min_h_0()
                                        .p_3()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .when(self.notes.is_empty(), |list| {
                                            list.child(
                                                div()
                                                    .p_4()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child("No notes yet. Capture your first thought."),
                                            )
                                        })
                                        .children(self.notes.iter().map(|note| {
                                            let is_current =
                                                active_id.as_deref() == Some(note.id.as_str());
                                            let is_selected =
                                                self.selected_note_ids.contains(&note.id);
                                            let title = if is_current {
                                                self.active
                                                    .as_ref()
                                                    .map(QuickNoteActiveState::display_title)
                                                    .unwrap_or_else(|| note.display_title.clone())
                                            } else {
                                                note.display_title.clone()
                                            };
                                            let note_id_select = note.id.clone();
                                            let note_id_open = note.id.clone();
                                            div()
                                                .id(SharedString::from(format!(
                                                    "qn-note-{}",
                                                    note.id
                                                )))
                                                .px_2()
                                                .py_2()
                                                .rounded_md()
                                                .when(is_current, |r| {
                                                    r.bg(theme.list_hover)
                                                        .border_l_2()
                                                        .border_color(theme.primary)
                                                })
                                                .when(is_selected && !is_current, |r| {
                                                    r.bg(theme.primary.alpha(0.08))
                                                })
                                                .hover(|s| s.bg(theme.list_hover))
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| cx.stop_propagation(),
                                                        )
                                                        .child(
                                                            Checkbox::new(SharedString::from(
                                                                format!(
                                                                    "qn-select-{}",
                                                                    note.id
                                                                ),
                                                            ))
                                                            .checked(is_selected)
                                                            .disabled(blocked)
                                                            .on_change(cx.listener(
                                                                move |this,
                                                                      checked: &bool,
                                                                      _,
                                                                      cx| {
                                                                    if *checked {
                                                                        this.selected_note_ids
                                                                            .insert(
                                                                                note_id_select
                                                                                    .clone(),
                                                                            );
                                                                    } else {
                                                                        this.selected_note_ids
                                                                            .remove(
                                                                                &note_id_select,
                                                                            );
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "qn-open-{}",
                                                            note.id
                                                        )))
                                                        .flex_1()
                                                        .min_w_0()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                if !this.flush_active(cx) {
                                                                    this.window_error = Some(
                                                                        "Save needs attention before switching notes."
                                                                            .into(),
                                                                    );
                                                                    cx.notify();
                                                                    return;
                                                                }
                                                                if let Some(cb) =
                                                                    this.callbacks.on_select.clone()
                                                                {
                                                                    match cb(&note_id_open) {
                                                                        Ok(selected) => {
                                                                            this.set_active_note(
                                                                                selected, window,
                                                                                cx,
                                                                            )
                                                                        }
                                                                        Err(err) => {
                                                                            this.window_error =
                                                                                Some(err);
                                                                            cx.notify();
                                                                        }
                                                                    }
                                                                }
                                                            },
                                                        ))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(
                                                                    gpui_kit::FontWeight::SEMIBOLD,
                                                                )
                                                                .truncate()
                                                                .child(title),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child(SharedString::from(
                                                                    note.updated_at_label.clone(),
                                                                )),
                                                        ),
                                                )
                                        }))
                                        .when(!self.recoveries.is_empty(), |list| {
                                            list.child(
                                                div()
                                                    .mt_4()
                                                    .pt_3()
                                                    .border_t_1()
                                                    .border_color(theme.border)
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .px_2()
                                                            .text_xs()
                                                            .font_weight(
                                                                gpui_kit::FontWeight::SEMIBOLD,
                                                            )
                                                            .text_color(theme.muted_foreground)
                                                            .child("Recovered drafts"),
                                                    )
                                                    .children(self.recoveries.iter().map(
                                                        |entry| {
                                                            let entry_clone = entry.clone();
                                                            let title = quick_note_display_title(
                                                                entry.draft.title.as_deref(),
                                                                &entry.draft.content,
                                                            );
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "qn-rec-{}",
                                                                    entry.key
                                                                )))
                                                                .px_3()
                                                                .py_2()
                                                                .rounded_md()
                                                                .hover(|s| s.bg(theme.list_hover))
                                                                .cursor_pointer()
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.orphan = Some(
                                                                            entry_clone.clone(),
                                                                        );
                                                                        this.active = None;
                                                                        this.library_open = false;
                                                                        this.selected_note_ids
                                                                            .clear();
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .flex()
                                                                .flex_col()
                                                                .gap_1()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_weight(
                                                                            gpui_kit::FontWeight::SEMIBOLD,
                                                                        )
                                                                        .truncate()
                                                                        .child(title),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(
                                                                            theme.muted_foreground,
                                                                        )
                                                                        .child(
                                                                            "Review recovered text",
                                                                        ),
                                                                )
                                                        },
                                                    )),
                                            )
                                        }),
                                ),
                        )
                    }),
            )
            // Bottom footer: Delete | 7-state save status | Always on top
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .w_full()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(theme.border.alpha(0.5))
                    .child(
                        div().flex_shrink_0().child(
                            Button::new("qn-delete")
                                .ghost()
                                .small()
                                .icon(IconName::Trash)
                                .tooltip("Delete Quick Note")
                                .disabled(blocked || self.active.is_none())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.active.is_some() {
                                        // Per spec §4.2: flush pending edits before presenting delete confirmation.
                                        if !this.flush_active(cx) {
                                            this.window_error = Some(
                                                "Save needs attention before deleting this note."
                                                    .into(),
                                            );
                                            cx.notify();
                                            return;
                                        }
                                        this.confirm_modal = Some(ConfirmModal::DeleteActive);
                                        cx.notify();
                                    }
                                })),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .truncate()
                            .text_color(if status_danger {
                                theme.danger
                            } else {
                                theme.muted_foreground
                            })
                            .child(status_text),
                    )
                    .child(
                        Checkbox::new("qn-topmost")
                            .checked(self.always_on_top)
                            .disabled(blocked)
                            .label("Always on top")
                            .on_change(cx.listener(|this, checked: &bool, window, cx| {
                                this.toggle_always_on_top(*checked, window, cx);
                            })),
                    ),
            )
            // Delete / discard confirmation overlays
            .when_some(self.confirm_modal.clone(), |root, modal| {
                let (title, body, confirm_label, preview): (String, String, String, Option<String>) =
                    match &modal {
                        ConfirmModal::DeleteActive => {
                            let a = self.active.as_ref();
                            (
                                "Delete Quick Note permanently?".to_string(),
                                format!(
                                    "“{}” and its recovered drafts will be deleted. This cannot be undone.",
                                    a.map(QuickNoteActiveState::display_title)
                                        .unwrap_or_default()
                                ),
                                "Delete permanently".to_string(),
                                a.map(|x| x.content.clone()),
                            )
                        }
                        ConfirmModal::DeleteSelected(ids) => {
                            let count = ids.len();
                            let noun = if count == 1 { "note" } else { "notes" };
                            let mut preview_lines: Vec<String> = ids
                                .iter()
                                .take(5)
                                .map(|id| {
                                    let label = self
                                        .notes
                                        .iter()
                                        .find(|n| &n.id == id)
                                        .map(|n| n.display_title.as_str())
                                        .unwrap_or("Untitled");
                                    format!("• {label}")
                                })
                                .collect();
                            if count > 5 {
                                preview_lines.push(format!("…and {} more", count - 5));
                            }
                            (
                                format!(
                                    "Delete {count} selected Quick {} permanently?",
                                    if count == 1 { "Note" } else { "Notes" }
                                ),
                                format!(
                                    "{count} selected quick {noun} and any matching recovered drafts will be permanently deleted. This cannot be undone."
                                ),
                                format!("Delete {count} permanently"),
                                (!preview_lines.is_empty()).then(|| preview_lines.join("\n")),
                            )
                        }
                        ConfirmModal::DeleteAll => {
                            let count = self.notes.len();
                            let noun = if count == 1 { "note" } else { "notes" };
                            (
                                "Delete all Quick Notes permanently?".to_string(),
                                format!(
                                    "All {count} quick {noun} and their recovered drafts will be permanently deleted. This cannot be undone."
                                ),
                                "Delete all permanently".to_string(),
                                None,
                            )
                        }
                        ConfirmModal::DiscardActiveDraft | ConfirmModal::DiscardOrphan(_) => (
                            "Discard this local draft?".to_string(),
                            "The local recovery text will be removed. The saved note will stay as it is."
                                .to_string(),
                            "Discard draft".to_string(),
                            None,
                        ),
                    };
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .p_4()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.overlay)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .w_full()
                                .max_w(px(400.0))
                                .p_5()
                                .rounded_xl()
                                .bg(theme.background)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap_3()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .child(SharedString::from(title)),
                                )
                                .child(div().text_xs().text_color(theme.muted_foreground).child(body))
                                .when_some(preview, |c, text| {
                                    c.child(
                                        div()
                                            .id("qn-confirm-preview")
                                            .p_2()
                                            .max_h(px(140.0))
                                            .overflow_y_scroll()
                                            .rounded_sm()
                                            .bg(theme.secondary)
                                            .font_family(theme.mono_font_family.clone())
                                            .text_xs()
                                            .child(SharedString::from(text)),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .justify_end()
                                        .gap_2()
                                        .child(
                                            Button::new("qn-confirm-cancel")
                                                .outline()
                                                .small()
                                                .label("Cancel")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.confirm_modal = None;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("qn-confirm-ok")
                                                .danger()
                                                .small()
                                                .label(confirm_label)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.confirm_modal = None;
                                                    match &modal {
                                                        ConfirmModal::DeleteActive => {
                                                            if let Some(active) = this.active.clone() {
                                                                if let Some(cb) = this.callbacks.on_delete.clone() {
                                                                    match cb(&active.id, active.revision) {
                                                                        Ok(()) => {
                                                                            this.notes.retain(|n| n.id != active.id);
                                                                            this.selected_note_ids.remove(&active.id);
                                                                            this.active = None;
                                                                        }
                                                                        Err(err) => this.window_error = Some(err),
                                                                    }
                                                                } else {
                                                                    this.notes.retain(|n| n.id != active.id);
                                                                    this.selected_note_ids.remove(&active.id);
                                                                    this.active = None;
                                                                }
                                                            }
                                                        }
                                                        ConfirmModal::DeleteSelected(ids) => {
                                                            if let Some(cb) =
                                                                this.callbacks.on_delete_selected.clone()
                                                            {
                                                                match cb(ids) {
                                                                    Ok(update) => this
                                                                        .apply_bulk_delete_update(
                                                                            update, window, cx,
                                                                        ),
                                                                    Err(err) => {
                                                                        this.window_error = Some(err)
                                                                    }
                                                                }
                                                            } else {
                                                                let id_set: HashSet<&str> = ids
                                                                    .iter()
                                                                    .map(String::as_str)
                                                                    .collect();
                                                                this.notes.retain(|n| {
                                                                    !id_set.contains(n.id.as_str())
                                                                });
                                                                this.selected_note_ids.clear();
                                                                if this.active.as_ref().is_some_and(
                                                                    |a| {
                                                                        id_set
                                                                            .contains(a.id.as_str())
                                                                    },
                                                                ) {
                                                                    this.active = None;
                                                                }
                                                            }
                                                        }
                                                        ConfirmModal::DeleteAll => {
                                                            if let Some(cb) =
                                                                this.callbacks.on_delete_all.clone()
                                                            {
                                                                match cb() {
                                                                    Ok(update) => this
                                                                        .apply_bulk_delete_update(
                                                                            update, window, cx,
                                                                        ),
                                                                    Err(err) => {
                                                                        this.window_error = Some(err)
                                                                    }
                                                                }
                                                            } else {
                                                                this.notes.clear();
                                                                this.selected_note_ids.clear();
                                                                this.active = None;
                                                            }
                                                        }
                                                        ConfirmModal::DiscardActiveDraft => {
                                                            if let Some(active) = this.active.clone()
                                                                && let Some(cb) = this.callbacks.on_use_saved.clone()
                                                            {
                                                                match cb(&active.id) {
                                                                    Ok(Some(saved)) => this.set_active_note(saved, window, cx),
                                                                    Ok(None) => this.active = None,
                                                                    Err(err) => this.window_error = Some(err),
                                                                }
                                                            }
                                                        }
                                                        ConfirmModal::DiscardOrphan(entry) => {
                                                            if let Some(cb) = this.callbacks.on_discard_recovery.clone() {
                                                                if let Err(err) = cb(&entry.key) {
                                                                    this.window_error = Some(err);
                                                                } else {
                                                                    this.recoveries.retain(|r| r.key != entry.key);
                                                                    this.orphan = None;
                                                                }
                                                            } else {
                                                                this.recoveries.retain(|r| r.key != entry.key);
                                                                this.orphan = None;
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        ),
                )
            })
    }
}

/// If the singleton Quick Notes companion window is already open, either close it cleanly when
/// it is already the active foreground window, or bring it to the foreground and focus its editor.
/// Returns `true` if an open window was handled, or `false` if the caller should open a new window.
pub fn toggle_existing_quick_notes_window(cx: &mut App) -> bool {
    if !cx.has_global::<QuickNotesWindowHandle>() {
        return false;
    }
    let (handle, view_weak) = {
        let state = cx.global::<QuickNotesWindowHandle>();
        (state.handle, state.view.clone())
    };
    let Some(existing) = handle else {
        return false;
    };

    let handled = existing.update(cx, |_, window, cx| {
        if is_windows_window_foreground(window) {
            if let Some(view) = view_weak.clone() {
                window.defer(cx, move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.request_close(window, cx));
                });
            }
        } else {
            bring_windows_window_to_foreground(window);
            window.activate_window();
            if let Some(view) = view_weak.clone() {
                window.defer(cx, move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.focus_editor(window, cx));
                });
            }
        }
    });

    if handled.is_ok() {
        true
    } else {
        cx.update_global::<QuickNotesWindowHandle, _>(|g, _| {
            g.handle = None;
            g.view = None;
        });
        false
    }
}

/// Open or focus the singleton frameless Quick Notes companion window.
#[allow(clippy::too_many_arguments)]
pub fn open_or_focus_quick_notes_window(
    stored_position: Option<WindowPosition>,
    always_on_top: bool,
    initial_notes: Vec<QuickNoteSummaryItem>,
    initial_active: Option<QuickNoteActiveState>,
    initial_recoveries: Vec<QuickNoteJournalEntry>,
    callbacks: QuickNotesCallbacks,
    cx: &mut App,
) -> gpui_kit::Result<AnyWindowHandle> {
    if !cx.has_global::<QuickNotesWindowHandle>() {
        cx.set_global(QuickNotesWindowHandle::default());
    }
    let (existing_handle, existing_view) = {
        let g = cx.global::<QuickNotesWindowHandle>();
        (g.handle, g.view.clone())
    };
    if let Some(existing) = existing_handle {
        let focused = existing.update(cx, |_, window, cx| {
            bring_windows_window_to_foreground(window);
            window.activate_window();
            if let Some(view) = existing_view.clone() {
                window.defer(cx, move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.focus_editor(window, cx));
                });
            }
        });
        if focused.is_ok() {
            return Ok(existing);
        }
    }

    let fallback = cx
        .primary_display()
        .map(|d| {
            let b = d.bounds();
            MonitorWorkArea {
                x: f64::from(b.origin.x),
                y: f64::from(b.origin.y),
                width: f64::from(b.size.width),
                height: f64::from(b.size.height),
            }
        })
        .unwrap_or(MonitorWorkArea {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        });
    let monitors: Vec<MonitorWorkArea> = cx
        .displays()
        .into_iter()
        .map(|d| {
            let b = d.bounds();
            MonitorWorkArea {
                x: f64::from(b.origin.x),
                y: f64::from(b.origin.y),
                width: f64::from(b.size.width),
                height: f64::from(b.size.height),
            }
        })
        .collect();

    let geo = compute_quick_notes_geometry(stored_position, &monitors, fallback);
    let options = WindowOptions {
        // Use Normal + transparent titlebar on Windows so Win32 enables WS_SYSMENU | WS_THICKFRAME
        // (native HTCAPTION drag + edge resize); Always on top is applied live via SetWindowPos.
        kind: if cfg!(windows) || !always_on_top {
            WindowKind::Normal
        } else {
            WindowKind::PopUp
        },
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(geo.x as f32), px(geo.y as f32)),
            size(px(geo.width as f32), px(geo.height as f32)),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Quick Notes".into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(geo.min_width as f32), px(geo.min_height as f32))),
        is_resizable: true,
        is_movable: true,
        focus: true,
        show: true,
        ..Default::default()
    };

    let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            QuickNotesCompanionView::new(
                initial_notes,
                initial_active,
                initial_recoveries,
                always_on_top,
                callbacks,
                window,
                cx,
            )
        })
    })?;
    let view_weak = view.downgrade();
    let close_weak = view_weak.clone();
    let _ = handle.update(cx, |_, window, cx| {
        bring_windows_window_to_foreground(window);
        window.activate_window();
        window.on_window_should_close(cx, move |window, cx| {
            close_weak
                .update(cx, |this, cx| this.allow_os_close(window, cx))
                .unwrap_or(true)
        });
    });
    cx.update_global::<QuickNotesWindowHandle, _>(|g, _| {
        g.handle = Some(handle);
        g.view = Some(view_weak);
    });
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_default_and_clamped_geometry_across_monitors() {
        let primary = MonitorWorkArea {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let secondary = MonitorWorkArea {
            x: 1920.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
        };

        // Default centered on primary: 1/4 width × 1/2 height.
        let def = compute_quick_notes_geometry(None, &[primary, secondary], primary);
        assert_eq!(def.width, 480.0);
        assert_eq!(def.height, 540.0);
        assert_eq!(def.x, (1920.0 - 480.0) / 2.0);
        assert_eq!(def.y, (1080.0 - 540.0) / 2.0);

        // Stored on secondary right edge -> clamped inside secondary with 8px margin.
        let on_second = compute_quick_notes_geometry(
            Some(WindowPosition {
                x: 3180.0,
                y: 700.0,
            }),
            &[primary, secondary],
            primary,
        );
        assert_eq!(on_second.width, 320.0);
        assert_eq!(on_second.height, 360.0);
        assert_eq!(on_second.x, 1920.0 + 1280.0 - 320.0 - 8.0);
        assert_eq!(on_second.y, 720.0 - 360.0 - 8.0);

        // Off-screen/invalid stored position falls back cleanly to primary.
        let offscreen = compute_quick_notes_geometry(
            Some(WindowPosition {
                x: -5000.0,
                y: f64::NAN,
            }),
            &[primary],
            primary,
        );
        assert_eq!(offscreen.x, def.x);
    }

    #[test]
    fn derives_display_title_with_first_non_empty_line_fallback() {
        assert_eq!(
            quick_note_display_title(Some("  My Note "), "Body"),
            "My Note"
        );
        assert_eq!(
            quick_note_display_title(Some("   "), "\n\n  First line \nSecond"),
            "First line"
        );
        assert_eq!(quick_note_display_title(None, "   \r\n  "), "Untitled");
    }

    #[test]
    fn maps_all_7_quick_note_save_statuses_and_safe_close_barrier() {
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Saved, true, false),
            ("Saved", false)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Journaled, true, true),
            ("Pending save", false)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Unsafe, false, true),
            ("Not yet safe — save needed", false)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Saving, true, true),
            ("Saving…", false)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Error, true, true),
            ("Save failed", true)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Conflict, true, true),
            ("Save conflict", true)
        );
        assert_eq!(
            quick_note_status_label(QuickNoteSaveStatus::Missing, true, true),
            ("Saved note missing", true)
        );

        assert!(can_safely_close_quick_note(
            QuickNoteSaveStatus::Saved,
            false,
            false
        ));
        assert!(!can_safely_close_quick_note(
            QuickNoteSaveStatus::Saved,
            true,
            false
        ));
        assert!(!can_safely_close_quick_note(
            QuickNoteSaveStatus::Saving,
            false,
            true
        ));
        assert!(!can_safely_close_quick_note(
            QuickNoteSaveStatus::Error,
            false,
            false
        ));
        assert!(!can_safely_close_quick_note(
            QuickNoteSaveStatus::Conflict,
            false,
            false
        ));
        assert!(!can_safely_close_quick_note(
            QuickNoteSaveStatus::Missing,
            false,
            false
        ));
    }
}
