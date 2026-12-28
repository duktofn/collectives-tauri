#![allow(clippy::type_complexity)]

//! Singleton native GPUI Quick Notes companion window (Wave 2).

pub mod companion;
pub mod hotkey;

pub use companion::{
    BulkDeleteViewUpdate, MonitorWorkArea, QUICK_NOTES_AUTOSAVE_MS, QUICK_NOTES_MARGIN,
    QUICK_NOTES_MIN_HEIGHT, QUICK_NOTES_MIN_WIDTH, QuickNoteActiveState, QuickNoteSummaryItem,
    QuickNotesCallbacks, QuickNotesCompanionView, QuickNotesGeometry, QuickNotesWindowHandle,
    can_safely_close_quick_note, close_quick_notes_window_if_open, compute_quick_notes_geometry,
    is_quick_notes_window_open, open_or_focus_quick_notes_window, quick_note_display_title,
    quick_note_status_label, toggle_existing_quick_notes_window,
};
pub use hotkey::GlobalQuickNoteHotkey;
