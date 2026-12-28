use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(
    collectives,
    [
        Quit,
        QuickOpen,
        ContentSearch,
        FindInDocument,
        ReplaceInDocument,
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
    cx.bind_keys(default_keybindings());
}

/// Authoritative list of global, input, and editor keybindings.
pub fn default_keybindings() -> Vec<KeyBinding> {
    vec![
        // Global workspace navigation & shell shortcuts (also bound in Input/Editor contexts
        // so shortcuts remain responsive while editing notes or typing in sidebar search bars)
        KeyBinding::new("ctrl-p", QuickOpen, None),
        KeyBinding::new("ctrl-p", QuickOpen, Some("Input")),
        KeyBinding::new("ctrl-p", QuickOpen, Some("Editor")),
        KeyBinding::new("ctrl-r", RefreshRender, None),
        KeyBinding::new("ctrl-r", RefreshRender, Some("Input")),
        KeyBinding::new("ctrl-r", RefreshRender, Some("Editor")),
        KeyBinding::new("ctrl-f", FindInDocument, None),
        KeyBinding::new("ctrl-f", FindInDocument, Some("Input")),
        KeyBinding::new("ctrl-f", FindInDocument, Some("Editor")),
        KeyBinding::new("ctrl-shift-f", ReplaceInDocument, None),
        KeyBinding::new("ctrl-shift-f", ReplaceInDocument, Some("Input")),
        KeyBinding::new("ctrl-shift-f", ReplaceInDocument, Some("Editor")),
        KeyBinding::new("ctrl-\\", ToggleSidebar, None),
        KeyBinding::new("ctrl-\\", ToggleSidebar, Some("Input")),
        KeyBinding::new("ctrl-\\", ToggleSidebar, Some("Editor")),
        KeyBinding::new("ctrl-shift-\\", ToggleReferencePanel, None),
        KeyBinding::new("ctrl-shift-\\", ToggleReferencePanel, Some("Input")),
        KeyBinding::new("ctrl-shift-\\", ToggleReferencePanel, Some("Editor")),
        KeyBinding::new("ctrl-|", ToggleReferencePanel, None),
        KeyBinding::new("ctrl-|", ToggleReferencePanel, Some("Input")),
        KeyBinding::new("ctrl-|", ToggleReferencePanel, Some("Editor")),
        KeyBinding::new("ctrl-n", NewNote, None),
        KeyBinding::new("ctrl-w", CloseActiveTab, None),
        KeyBinding::new("alt-left", NavigateBack, None),
        KeyBinding::new("alt-right", NavigateForward, None),
        KeyBinding::new("ctrl-s", SaveDocument, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("ctrl-,", OpenSettings, Some("Input")),
        KeyBinding::new("ctrl-,", OpenSettings, Some("Editor")),
        KeyBinding::new("ctrl-shift-q", OpenQuickNotes, None),
        KeyBinding::new("ctrl-shift-q", OpenQuickNotes, Some("Input")),
        KeyBinding::new("ctrl-shift-q", OpenQuickNotes, Some("Editor")),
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
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Action, Keystroke};

    #[test]
    fn default_keybindings_register_required_shortcuts_and_parse_cleanly() {
        let bindings = default_keybindings();

        let has_binding = |spec: &'static str, action_name: &str| {
            let expected = Keystroke::parse(spec).expect("valid keystroke spec");
            bindings.iter().any(|b| {
                b.action().name() == action_name
                    && b.keystrokes().len() == 1
                    && *b.keystrokes()[0].inner() == expected
            })
        };

        assert!(has_binding("ctrl-p", QuickOpen.name()));
        assert!(has_binding("ctrl-r", RefreshRender.name()));
        assert!(has_binding("ctrl-f", FindInDocument.name()));
        assert!(has_binding("ctrl-shift-f", ReplaceInDocument.name()));
        assert!(!has_binding("ctrl-shift-f", ContentSearch.name()));
        assert!(has_binding("ctrl-\\", ToggleSidebar.name()));
        assert!(has_binding("ctrl-shift-\\", ToggleReferencePanel.name()));
        assert!(has_binding("ctrl-|", ToggleReferencePanel.name()));
        assert!(has_binding("ctrl-,", OpenSettings.name()));
    }
}
