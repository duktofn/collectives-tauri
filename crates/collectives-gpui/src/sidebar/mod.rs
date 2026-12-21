//! Resizable Left Sidebar, recursive virtualized File / Group / FolderRef tree,
//! and footer upward `CollectionPicker`.

#![allow(clippy::type_complexity)]

pub mod collection_picker;
pub mod file_tree;
pub mod sidebar_view;

pub use collection_picker::{
    CollectionPickerCallbacks, derive_collection_export_target, render_collection_picker_popover,
    render_collection_picker_trigger,
};
pub use file_tree::{
    FlattenTreeParams, FlattenedTreeRow, FolderRefChildReadiness, InlineTreeEdit, MoveTargetOption,
    TREE_ROW_HEIGHT, TYPEAHEAD_RESET_DURATION, TreeCallbacks, TreeKeyAction, TreeRowKind,
    TreeTypeahead, collect_move_targets, display_file_name, display_folder_name,
    ensure_picked_markdown_files_exist, flatten_entries, handle_tree_key, is_folder_ref_child_open,
    is_supported_file_path, normalize_tree_path, render_virtual_file_tree,
};
pub use sidebar_view::{
    SidebarActionError, SidebarRenderProps, clamp_sidebar_width, render_sidebar,
};
