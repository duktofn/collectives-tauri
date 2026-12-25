use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(
    collectives,
    [
        Quit,
        QuickOpen,
        ContentSearch,
        FindInDocument,
        NewNote,
        CloseActiveTab,
        NavigateBack,
        NavigateForward,
        ToggleSidebar,
        ToggleReferencePanel,
        OpenSettings,
        OpenQuickNotes,
        RefreshRender,
        FormatDocument,
        SaveDocument,
        CycleEditorMode,
        ToggleBold,
        ToggleItalic,
        ToggleInlineCode,
        ToggleStrikethrough,
        InsertLink,
        SetHeading0,
        SetHeading1,
        SetHeading2,
        SetHeading3,
        SetHeading4,
        SetHeading5,
        SetHeading6,
        ToggleBulletList,
        ToggleOrderedList,
        ToggleTaskList,
        InsertCodeBlock,
        InsertTable,
        InsertChart,
    ]
);

/// Register global and editor keyboard shortcuts for Windows and Linux (`ctrl-*` / `alt-*`).
pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        // Global workspace navigation & shell shortcuts
        KeyBinding::new("ctrl-p", QuickOpen, None),
        KeyBinding::new("ctrl-shift-f", ContentSearch, None),
        KeyBinding::new("ctrl-f", FindInDocument, None),
        KeyBinding::new("ctrl-f", FindInDocument, Some("Input")),
        KeyBinding::new("ctrl-f", FindInDocument, Some("Editor")),
        KeyBinding::new("ctrl-n", NewNote, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("alt-left", NavigateBack, None),
        KeyBinding::new("alt-right", NavigateForward, None),
        KeyBinding::new("ctrl-s", SaveDocument, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-q", Quit, None),
        // Editor formatting shortcuts (scoped to Editor context)
        KeyBinding::new("ctrl-b", ToggleBold, Some("Editor")),
        KeyBinding::new("ctrl-i", ToggleItalic, Some("Editor")),
        KeyBinding::new("ctrl-e", ToggleInlineCode, Some("Editor")),
        KeyBinding::new("ctrl-shift-s", ToggleStrikethrough, Some("Editor")),
        KeyBinding::new("ctrl-k", InsertLink, Some("Editor")),
        KeyBinding::new("ctrl-shift-l", ToggleTaskList, Some("Editor")),
        KeyBinding::new("ctrl-0", SetHeading0, Some("Editor")),
        KeyBinding::new("ctrl-1", SetHeading1, Some("Editor")),
        KeyBinding::new("ctrl-2", SetHeading2, Some("Editor")),
        KeyBinding::new("ctrl-3", SetHeading3, Some("Editor")),
        KeyBinding::new("ctrl-4", SetHeading4, Some("Editor")),
        KeyBinding::new("ctrl-5", SetHeading5, Some("Editor")),
        KeyBinding::new("ctrl-6", SetHeading6, Some("Editor")),
    ]);
}
