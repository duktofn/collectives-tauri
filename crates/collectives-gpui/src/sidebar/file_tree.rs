//! Virtualized recursive `FileTree` supporting `File`, `Group`, lazy `FolderRef`, and `FolderRefChildRow`
//! with strict single-selection highlight invariance (`TASK-092`), broken badges, inline rename/create,
//! keyboard navigation (`Arrow*`, `Home`, `End`, `Enter`, `F2`, `Delete`, `700ms` typeahead),
//! and right-click context menus.

use crate::shell::icons::{
    FILE_TYPE_ICON_SIZE, ShellPalette, UiIcon, render_file_type_icon, ui_icon,
};
use crate::types::{DocumentFileKind, is_media_path};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::{
    AnyElement, ClickEvent, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, UniformListScrollHandle, div,
    prelude::FluentBuilder as _, px, rgb, uniform_list,
};
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tauri_app_lib::collection::model::Entry;
use tauri_app_lib::fs_ops::FsEntry;

/// Fixed tree row height (`28px`) enabling O(visible) `uniform_list` virtualization at 10,000+ entries.
pub const TREE_ROW_HEIGHT: f32 = 28.0;
/// Typeahead reset window (`700ms` matching `treeAccessibility.ts`).
pub const TYPEAHEAD_RESET_DURATION: Duration = Duration::from_millis(700);

/// Readiness status for a lazy `FolderRef` child file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderRefChildReadiness {
    Ready,
    Checking,
    Broken { message: String, retryable: bool },
}

/// Move destination option (virtual group or collection root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveTargetOption {
    pub id: String,
    pub name: String,
    pub path: Vec<usize>,
}

/// Discriminator for a flattened visible row in the virtualized tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRowKind {
    File {
        entry_id: String,
        path: String,
    },
    Group {
        entry_id: String,
        name: String,
        tree_path: Vec<usize>,
        child_count: usize,
    },
    FolderRef {
        entry_id: String,
        path: String,
        loading: bool,
    },
    FolderRefChildDir {
        folder_ref_entry_id: String,
        root_path: String,
        path: String,
        loading: bool,
    },
    FolderRefChildFile {
        folder_ref_entry_id: String,
        root_path: String,
        path: String,
        readiness: FolderRefChildReadiness,
    },
}

/// A single flattened, visible tree row ready for virtualized rendering and keyboard navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlattenedTreeRow {
    pub row_id: String,
    pub parent_row_id: Option<String>,
    pub label: String,
    pub tooltip: String,
    pub depth: usize,
    pub is_selected: bool,
    pub is_focused: bool,
    pub is_expanded: bool,
    pub is_expandable: bool,
    pub is_broken: bool,
    pub is_supported: bool,
    pub kind: TreeRowKind,
}

/// Inline create / rename state inside the sidebar tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineTreeEdit {
    CreateRootGroup {
        draft: String,
        error: Option<String>,
    },
    CreateSubGroup {
        parent_id: String,
        parent_path: Vec<usize>,
        draft: String,
        error: Option<String>,
    },
    RenameGroup {
        entry_id: String,
        draft: String,
        error: Option<String>,
    },
}

/// High-level action produced by keyboard navigation (`ArrowRight` / `ArrowLeft` / `Enter` / `F2` / `Delete`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeKeyAction {
    None,
    FocusRow(String),
    ToggleExpand(String),
    OpenRow(FlattenedTreeRow),
    RenameRow(FlattenedTreeRow),
    DeleteRow(FlattenedTreeRow),
}

/// Context-menu callbacks invoked from tree rows.
#[derive(Clone)]
pub struct TreeCallbacks {
    pub on_select_file: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_select_folder_ref_child:
        Rc<dyn Fn(String, String, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_retry_folder_ref_child:
        Rc<dyn Fn(String, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_toggle_group: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_toggle_folder_ref: Rc<dyn Fn(String, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_toggle_folder_ref_subdir: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_copy_path: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_relink_entry: Rc<dyn Fn(String, bool, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_move_entry:
        Rc<dyn Fn(String, String, bool, Vec<usize>, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_remove_entry: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_rename_file:
        Rc<dyn Fn(Option<String>, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_delete_file:
        Rc<dyn Fn(Option<String>, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_new_subgroup: Rc<dyn Fn(String, Vec<usize>, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_start_rename_group:
        Rc<dyn Fn(String, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_delete_group: Rc<dyn Fn(String, String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_inline_input_change: Rc<dyn Fn(String, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_inline_input_commit: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
    pub on_inline_input_cancel: Rc<dyn Fn(&ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App)>,
}

/// Strict single-selection invariant for lazy FolderRef children (`TASK-092`).
///
/// Only the actually open file row is highlighted — never its parent `FolderRef`
/// and never a sibling file even when both report `Ready`.
pub fn is_folder_ref_child_open(
    path: &str,
    selected_entry_id: Option<&str>,
    open_file_path: Option<&str>,
) -> bool {
    match (selected_entry_id, open_file_path) {
        (Some(sel), Some(open)) => {
            let norm_p = normalize_tree_path(path);
            normalize_tree_path(sel) == norm_p && normalize_tree_path(open) == norm_p
        }
        _ => false,
    }
}

pub fn normalize_tree_path(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

pub fn display_file_name(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or(path);
    if matches!(
        DocumentFileKind::classify_path(path),
        Some(DocumentFileKind::Markdown)
    ) && let Some(dot) = base.rfind('.')
        && dot > 0
    {
        return base[..dot].to_string();
    }
    base.to_string()
}

pub fn display_folder_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let normalized = trimmed.replace('\\', "/");
    normalized
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

pub fn is_supported_file_path(path: &str) -> bool {
    DocumentFileKind::classify_path(path).is_some()
}

/// Windows native file-picker guard: exclusively creates absent picked `.md` files (never overwrites).
///
/// Matches `Sidebar.tsx` lines 83-102. Returns the list of newly created paths or an error string.
pub fn ensure_picked_markdown_files_exist(paths: &[String]) -> Result<Vec<String>, String> {
    let mut created = Vec::new();
    for raw in paths {
        if !matches!(
            DocumentFileKind::classify_path(raw),
            Some(DocumentFileKind::Markdown)
        ) {
            continue;
        }
        let path = Path::new(raw);
        if path.exists() {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(_) => created.push(raw.clone()),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                // File appeared concurrently; preserve existing contents without overwriting.
            }
            Err(err) => {
                return Err(format!("Could not initialize '{raw}': {err}"));
            }
        }
    }
    Ok(created)
}

/// Collect valid move target options for a file, FolderRef, or group.
///
/// When moving a group, excludes the group itself and all of its descendants to prevent cycles.
pub fn collect_move_targets(
    entries: &[Entry],
    excluding_group_id: Option<&str>,
    excluding_group_path: Option<&[usize]>,
) -> Vec<MoveTargetOption> {
    let mut options = vec![MoveTargetOption {
        id: "root".into(),
        name: "Collection Root (Top Level)".into(),
        path: Vec::new(),
    }];

    fn recurse(
        entries: &[Entry],
        current_path: &[usize],
        excluding_id: Option<&str>,
        excluding_path: Option<&[usize]>,
        options: &mut Vec<MoveTargetOption>,
    ) {
        for (idx, entry) in entries.iter().enumerate() {
            if let Entry::Group { id, name, children } = entry {
                let mut path = current_path.to_vec();
                path.push(idx);
                let is_self = excluding_id.is_some_and(|ex| ex == id);
                let is_descendant = excluding_path
                    .is_some_and(|ex| path.len() > ex.len() && path[..ex.len()] == *ex);
                if !is_self && !is_descendant {
                    let indent = "  ".repeat(path.len());
                    options.push(MoveTargetOption {
                        id: id.clone(),
                        name: format!("{indent}{name}"),
                        path: path.clone(),
                    });
                }
                recurse(children, &path, excluding_id, excluding_path, options);
            }
        }
    }

    recurse(
        entries,
        &[],
        excluding_group_id,
        excluding_group_path,
        &mut options,
    );
    options
}

/// Inputs for flattening the recursive collection tree into a virtualized row list.
pub struct FlattenTreeParams<'a> {
    pub entries: &'a [Entry],
    pub expanded_ids: &'a HashSet<String>,
    pub broken_ids: &'a HashSet<String>,
    pub folder_ref_children: &'a HashMap<String, Vec<FsEntry>>,
    pub loading_folder_ids: &'a HashSet<String>,
    pub folder_ref_readiness: &'a HashMap<String, FolderRefChildReadiness>,
    pub selected_entry_id: Option<&'a str>,
    pub open_file_path: Option<&'a str>,
    pub focused_row_id: Option<&'a str>,
}

/// Flatten visible collection entries (including expanded groups and lazy `FolderRef` children).
///
/// Runs in O(visible rows) and enforces the strict single-selection invariant for `FolderRef` children.
pub fn flatten_entries(params: &FlattenTreeParams<'_>) -> Vec<FlattenedTreeRow> {
    let mut rows = Vec::new();
    flatten_entry_slice(params.entries, 0, None, &[], params, &mut rows);
    rows
}

/// Flatten all files in the collection (including inside collapsed groups and loaded `FolderRef`s)
/// that match all whitespace-separated case-insensitive terms in `query`.
pub fn flatten_matching_entries(
    params: &FlattenTreeParams<'_>,
    query: &str,
) -> Vec<FlattenedTreeRow> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return flatten_entries(params);
    }
    let mut rows = Vec::new();
    collect_matching_entries(params.entries, &terms, false, params, &mut rows);
    rows
}

fn matches_all_terms(haystack_label: &str, haystack_path: &str, terms: &[String]) -> bool {
    let label_lower = haystack_label.to_lowercase();
    let path_lower = haystack_path.replace('\\', "/").to_lowercase();
    terms
        .iter()
        .all(|term| label_lower.contains(term) || path_lower.contains(term))
}

fn collect_matching_entries(
    entries: &[Entry],
    terms: &[String],
    ancestor_matched: bool,
    params: &FlattenTreeParams<'_>,
    out: &mut Vec<FlattenedTreeRow>,
) {
    for entry in entries {
        match entry {
            Entry::File { id, path } => {
                let label = display_file_name(path);
                if ancestor_matched || matches_all_terms(&label, path, terms) {
                    let row_id = format!("entry:{id}");
                    let is_broken = params.broken_ids.contains(id);
                    let is_supported = is_supported_file_path(path);
                    let tooltip = if !is_supported {
                        "Unsupported file type: opening is disabled".to_string()
                    } else if is_broken {
                        format!("File not found: {path}")
                    } else {
                        path.clone()
                    };
                    out.push(FlattenedTreeRow {
                        is_selected: params.selected_entry_id == Some(id.as_str()),
                        is_focused: params.focused_row_id == Some(row_id.as_str()),
                        row_id,
                        parent_row_id: None,
                        label,
                        tooltip,
                        depth: 0,
                        is_expanded: false,
                        is_expandable: false,
                        is_broken,
                        is_supported,
                        kind: TreeRowKind::File {
                            entry_id: id.clone(),
                            path: path.clone(),
                        },
                    });
                }
            }
            Entry::Group { name, children, .. } => {
                let group_matched = ancestor_matched || matches_all_terms(name, name, terms);
                collect_matching_entries(children, terms, group_matched, params, out);
            }
            Entry::FolderRef { id, path } => {
                let folder_name = display_folder_name(path);
                let folder_matched =
                    ancestor_matched || matches_all_terms(&folder_name, path, terms);
                if let Some(children) = params.folder_ref_children.get(path) {
                    collect_matching_fs_children(
                        children,
                        terms,
                        folder_matched,
                        id,
                        path,
                        params,
                        out,
                    );
                } else if folder_matched {
                    let row_id = format!("entry:{id}");
                    let is_broken = params.broken_ids.contains(id);
                    let is_expanded = params.expanded_ids.contains(id) && !is_broken;
                    let loading = params.loading_folder_ids.contains(id);
                    out.push(FlattenedTreeRow {
                        is_selected: false,
                        is_focused: params.focused_row_id == Some(row_id.as_str()),
                        row_id,
                        parent_row_id: None,
                        label: folder_name,
                        tooltip: path.clone(),
                        depth: 0,
                        is_expanded,
                        is_expandable: !is_broken,
                        is_broken,
                        is_supported: true,
                        kind: TreeRowKind::FolderRef {
                            entry_id: id.clone(),
                            path: path.clone(),
                            loading,
                        },
                    });
                }
            }
        }
    }
}

fn collect_matching_fs_children(
    children: &[FsEntry],
    terms: &[String],
    ancestor_matched: bool,
    folder_ref_entry_id: &str,
    root_path: &str,
    params: &FlattenTreeParams<'_>,
    out: &mut Vec<FlattenedTreeRow>,
) {
    for child in children {
        if child.is_dir {
            let dir_matched =
                ancestor_matched || matches_all_terms(&child.name, &child.path, terms);
            if let Some(sub_children) = params.folder_ref_children.get(&child.path) {
                collect_matching_fs_children(
                    sub_children,
                    terms,
                    dir_matched,
                    folder_ref_entry_id,
                    root_path,
                    params,
                    out,
                );
            }
        } else {
            let label = display_file_name(&child.path);
            if ancestor_matched || matches_all_terms(&label, &child.path, terms) {
                let norm_path = child.path.replace('\\', "/");
                let row_id = format!("folderref:{folder_ref_entry_id}:{norm_path}");
                let readiness = params
                    .folder_ref_readiness
                    .get(&child.path)
                    .cloned()
                    .unwrap_or(FolderRefChildReadiness::Ready);
                let is_broken = matches!(readiness, FolderRefChildReadiness::Broken { .. });
                let is_supported = is_media_path(&child.path)
                    || child
                        .is_text
                        .unwrap_or_else(|| is_supported_file_path(&child.path));
                let is_selected = is_folder_ref_child_open(
                    &child.path,
                    params.selected_entry_id,
                    params.open_file_path,
                );
                let tooltip = if !is_supported {
                    "Unsupported file type: opening is disabled".to_string()
                } else {
                    child.path.clone()
                };
                out.push(FlattenedTreeRow {
                    is_selected,
                    is_focused: params.focused_row_id == Some(row_id.as_str()),
                    row_id,
                    parent_row_id: None,
                    label,
                    tooltip,
                    depth: 0,
                    is_expanded: false,
                    is_expandable: false,
                    is_broken,
                    is_supported,
                    kind: TreeRowKind::FolderRefChildFile {
                        folder_ref_entry_id: folder_ref_entry_id.to_string(),
                        root_path: root_path.to_string(),
                        path: child.path.clone(),
                        readiness,
                    },
                });
            }
        }
    }
}

fn flatten_entry_slice(
    entries: &[Entry],
    depth: usize,
    parent_row_id: Option<&str>,
    parent_path: &[usize],
    params: &FlattenTreeParams<'_>,
    out: &mut Vec<FlattenedTreeRow>,
) {
    for (idx, entry) in entries.iter().enumerate() {
        match entry {
            Entry::File { id, path } => {
                let row_id = format!("entry:{id}");
                let is_broken = params.broken_ids.contains(id);
                let is_supported = is_supported_file_path(path);
                let label = display_file_name(path);
                let tooltip = if !is_supported {
                    "Unsupported file type: opening is disabled".to_string()
                } else if is_broken {
                    format!("File not found: {path}")
                } else {
                    path.clone()
                };
                out.push(FlattenedTreeRow {
                    is_selected: params.selected_entry_id == Some(id.as_str()),
                    is_focused: params.focused_row_id == Some(row_id.as_str()),
                    row_id,
                    parent_row_id: parent_row_id.map(str::to_string),
                    label,
                    tooltip,
                    depth,
                    is_expanded: false,
                    is_expandable: false,
                    is_broken,
                    is_supported,
                    kind: TreeRowKind::File {
                        entry_id: id.clone(),
                        path: path.clone(),
                    },
                });
            }
            Entry::Group { id, name, children } => {
                let row_id = format!("entry:{id}");
                let is_expanded = params.expanded_ids.contains(id);
                let mut tree_path = parent_path.to_vec();
                tree_path.push(idx);
                out.push(FlattenedTreeRow {
                    // Groups are containers and are never co-highlighted with open children.
                    is_selected: false,
                    is_focused: params.focused_row_id == Some(row_id.as_str()),
                    row_id: row_id.clone(),
                    parent_row_id: parent_row_id.map(str::to_string),
                    label: name.clone(),
                    tooltip: name.clone(),
                    depth,
                    is_expanded,
                    is_expandable: true,
                    is_broken: false,
                    is_supported: true,
                    kind: TreeRowKind::Group {
                        entry_id: id.clone(),
                        name: name.clone(),
                        tree_path: tree_path.clone(),
                        child_count: children.len(),
                    },
                });
                if is_expanded && !children.is_empty() {
                    flatten_entry_slice(
                        children,
                        depth + 1,
                        Some(&row_id),
                        &tree_path,
                        params,
                        out,
                    );
                }
            }
            Entry::FolderRef { id, path } => {
                let row_id = format!("entry:{id}");
                let is_broken = params.broken_ids.contains(id);
                let is_expanded = params.expanded_ids.contains(id) && !is_broken;
                let loading = params.loading_folder_ids.contains(id);
                let label = display_folder_name(path);
                out.push(FlattenedTreeRow {
                    // Strict single-selection invariant: parent FolderRef is NEVER co-highlighted.
                    is_selected: false,
                    is_focused: params.focused_row_id == Some(row_id.as_str()),
                    row_id: row_id.clone(),
                    parent_row_id: parent_row_id.map(str::to_string),
                    label,
                    tooltip: path.clone(),
                    depth,
                    is_expanded,
                    is_expandable: !is_broken,
                    is_broken,
                    is_supported: true,
                    kind: TreeRowKind::FolderRef {
                        entry_id: id.clone(),
                        path: path.clone(),
                        loading,
                    },
                });
                if is_expanded && let Some(children) = params.folder_ref_children.get(path) {
                    flatten_fs_children(children, depth + 1, &row_id, id, path, params, out);
                }
            }
        }
    }
}

fn flatten_fs_children(
    children: &[FsEntry],
    depth: usize,
    parent_row_id: &str,
    folder_ref_entry_id: &str,
    root_path: &str,
    params: &FlattenTreeParams<'_>,
    out: &mut Vec<FlattenedTreeRow>,
) {
    for child in children {
        let norm_path = child.path.replace('\\', "/");
        let row_id = format!("folderref:{folder_ref_entry_id}:{norm_path}");
        if child.is_dir {
            let is_broken = params.broken_ids.contains(&child.path);
            let is_expanded = params.expanded_ids.contains(&child.path) && !is_broken;
            let loading = params.loading_folder_ids.contains(&child.path);
            out.push(FlattenedTreeRow {
                is_selected: false,
                is_focused: params.focused_row_id == Some(row_id.as_str()),
                row_id: row_id.clone(),
                parent_row_id: Some(parent_row_id.to_string()),
                label: child.name.clone(),
                tooltip: child.path.clone(),
                depth,
                is_expanded,
                is_expandable: !is_broken,
                is_broken,
                is_supported: true,
                kind: TreeRowKind::FolderRefChildDir {
                    folder_ref_entry_id: folder_ref_entry_id.to_string(),
                    root_path: root_path.to_string(),
                    path: child.path.clone(),
                    loading,
                },
            });
            if is_expanded && let Some(sub_children) = params.folder_ref_children.get(&child.path) {
                flatten_fs_children(
                    sub_children,
                    depth + 1,
                    &row_id,
                    folder_ref_entry_id,
                    root_path,
                    params,
                    out,
                );
            }
        } else {
            let readiness = params
                .folder_ref_readiness
                .get(&child.path)
                .cloned()
                .unwrap_or(FolderRefChildReadiness::Ready);
            let is_broken = matches!(readiness, FolderRefChildReadiness::Broken { .. });
            let is_supported = is_media_path(&child.path)
                || child
                    .is_text
                    .unwrap_or_else(|| is_supported_file_path(&child.path));
            let is_selected = is_folder_ref_child_open(
                &child.path,
                params.selected_entry_id,
                params.open_file_path,
            );
            let label = display_file_name(&child.path);
            let tooltip = if !is_supported {
                "Unsupported file type: opening is disabled".to_string()
            } else {
                child.path.clone()
            };
            out.push(FlattenedTreeRow {
                is_selected,
                is_focused: params.focused_row_id == Some(row_id.as_str()),
                row_id,
                parent_row_id: Some(parent_row_id.to_string()),
                label,
                tooltip,
                depth,
                is_expanded: false,
                is_expandable: false,
                is_broken,
                is_supported,
                kind: TreeRowKind::FolderRefChildFile {
                    folder_ref_entry_id: folder_ref_entry_id.to_string(),
                    root_path: root_path.to_string(),
                    path: child.path.clone(),
                    readiness,
                },
            });
        }
    }
}

/// Stateful typeahead buffer (`700ms` reset matching `treeAccessibility.ts`).
#[derive(Debug, Clone, Default)]
pub struct TreeTypeahead {
    buffer: String,
    last_input: Option<Instant>,
}

impl TreeTypeahead {
    pub fn push(&mut self, ch: char, now: Instant) -> &str {
        if self
            .last_input
            .is_some_and(|prev| now.duration_since(prev) > TYPEAHEAD_RESET_DURATION)
        {
            self.buffer.clear();
        }
        self.last_input = Some(now);
        self.buffer.push_str(&ch.to_lowercase().to_string());
        &self.buffer
    }

    pub fn clear(&mut self) {
        self.buffer.clear();
        self.last_input = None;
    }

    /// Find next matching row starting after `current_index` and wrapping around.
    pub fn find_match<'a>(
        &self,
        rows: &'a [FlattenedTreeRow],
        current_index: usize,
    ) -> Option<&'a FlattenedTreeRow> {
        if self.buffer.is_empty() || rows.is_empty() {
            return None;
        }
        let needle = self.buffer.as_str();
        let len = rows.len();
        for offset in 1..=len {
            let idx = (current_index + offset) % len;
            let row = &rows[idx];
            if row.is_supported && row.label.to_lowercase().starts_with(needle) {
                return Some(row);
            }
        }
        None
    }
}

/// Compute keyboard navigation action for a key name on the flattened tree.
pub fn handle_tree_key(
    rows: &[FlattenedTreeRow],
    focused_row_id: Option<&str>,
    key: &str,
) -> TreeKeyAction {
    if rows.is_empty() {
        return TreeKeyAction::None;
    }
    let current_idx = focused_row_id
        .and_then(|id| rows.iter().position(|r| r.row_id == id))
        .unwrap_or(0);
    let current = &rows[current_idx];

    match key {
        "down" | "ArrowDown" => {
            let next = rows[(current_idx + 1).min(rows.len() - 1)].row_id.clone();
            TreeKeyAction::FocusRow(next)
        }
        "up" | "ArrowUp" => {
            let prev = rows[current_idx.saturating_sub(1)].row_id.clone();
            TreeKeyAction::FocusRow(prev)
        }
        "home" | "Home" => TreeKeyAction::FocusRow(rows[0].row_id.clone()),
        "end" | "End" => TreeKeyAction::FocusRow(rows[rows.len() - 1].row_id.clone()),
        "right" | "ArrowRight" => {
            if current.is_expandable && !current.is_expanded {
                TreeKeyAction::ToggleExpand(current.row_id.clone())
            } else if let Some(child) = rows
                .iter()
                .find(|r| r.parent_row_id.as_deref() == Some(current.row_id.as_str()))
            {
                TreeKeyAction::FocusRow(child.row_id.clone())
            } else {
                TreeKeyAction::None
            }
        }
        "left" | "ArrowLeft" => {
            if current.is_expandable && current.is_expanded {
                TreeKeyAction::ToggleExpand(current.row_id.clone())
            } else if let Some(parent_id) = &current.parent_row_id {
                TreeKeyAction::FocusRow(parent_id.clone())
            } else {
                TreeKeyAction::None
            }
        }
        "enter" | "Enter" | "space" | " " => TreeKeyAction::OpenRow(current.clone()),
        "f2" | "F2" => TreeKeyAction::RenameRow(current.clone()),
        "delete" | "Delete" => TreeKeyAction::DeleteRow(current.clone()),
        _ => TreeKeyAction::None,
    }
}

/// Render a single flattened tree row with exact indentation, icon, spinner, chevron, and ContextMenu.
fn render_tree_row(
    idx: usize,
    row: FlattenedTreeRow,
    palette: ShellPalette,
    callbacks: TreeCallbacks,
) -> AnyElement {
    let indent_px = (row.depth as f32) * 16.0 + 8.0;
    let is_selected = row.is_selected;
    let is_broken = row.is_broken;
    let is_supported = row.is_supported;
    let is_checking = matches!(
        &row.kind,
        TreeRowKind::FolderRef { loading: true, .. }
            | TreeRowKind::FolderRefChildDir { loading: true, .. }
            | TreeRowKind::FolderRefChildFile {
                readiness: FolderRefChildReadiness::Checking,
                ..
            }
    );

    let bg = if is_selected {
        palette.accent_subtle_bg
    } else {
        0x000000
    };
    let fg = if is_selected {
        palette.accent
    } else if is_broken {
        palette.text_muted
    } else {
        palette.text_secondary
    };

    let leading_icon: AnyElement = if is_broken {
        ui_icon(UiIcon::Warning, 14.0, palette.danger).into_any_element()
    } else {
        match &row.kind {
            TreeRowKind::File { path, .. } | TreeRowKind::FolderRefChildFile { path, .. } => {
                render_file_type_icon(path, FILE_TYPE_ICON_SIZE, palette.is_dark)
            }
            TreeRowKind::Group { .. } => {
                ui_icon(UiIcon::VirtualFolder, 14.0, palette.accent).into_any_element()
            }
            TreeRowKind::FolderRef { .. } | TreeRowKind::FolderRefChildDir { .. } => ui_icon(
                if row.is_expanded {
                    UiIcon::FolderOpen
                } else {
                    UiIcon::Folder
                },
                14.0,
                if is_selected {
                    palette.accent
                } else {
                    palette.text_muted
                },
            )
            .into_any_element(),
        }
    };

    let kind_for_click = row.kind.clone();
    let cb_click = callbacks.clone();
    let mut item = div()
        .id(SharedString::from(format!("tree-row-{idx}")))
        .w_full()
        .h(px(TREE_ROW_HEIGHT))
        .pl(px(indent_px))
        .pr(px(8.0))
        .gap(px(6.0))
        .rounded(px(5.0))
        .flex()
        .items_center()
        .text_size(px(13.0))
        .text_color(rgb(fg))
        .when(!is_supported || is_broken, |el| el.opacity(0.68))
        .when(is_selected, |el| {
            el.bg(rgb(bg)).font_weight(FontWeight::MEDIUM)
        })
        .when(row.is_focused && !is_selected, |el| {
            el.bg(rgb(palette.bg_hover))
        })
        .when(is_supported && !is_selected, |el| {
            el.cursor_pointer().hover(move |s| {
                s.bg(rgb(palette.bg_hover))
                    .text_color(rgb(palette.text_primary))
            })
        })
        .on_click(move |_ev, win, cx| {
            cx.stop_propagation();
            match &kind_for_click {
                TreeRowKind::File { entry_id, .. } => {
                    if is_supported {
                        (cb_click.on_select_file)(entry_id.clone(), win, cx);
                    }
                }
                TreeRowKind::Group { entry_id, .. } => {
                    (cb_click.on_toggle_group)(entry_id.clone(), win, cx);
                }
                TreeRowKind::FolderRef { entry_id, path, .. } => {
                    if !is_broken {
                        (cb_click.on_toggle_folder_ref)(entry_id.clone(), path.clone(), win, cx);
                    }
                }
                TreeRowKind::FolderRefChildDir { path, .. } => {
                    if !is_broken {
                        (cb_click.on_toggle_folder_ref_subdir)(path.clone(), win, cx);
                    }
                }
                TreeRowKind::FolderRefChildFile {
                    folder_ref_entry_id,
                    root_path,
                    path,
                    readiness,
                } => {
                    if !is_supported {
                        return;
                    }
                    if matches!(readiness, FolderRefChildReadiness::Broken { .. }) {
                        (cb_click.on_retry_folder_ref_child)(
                            folder_ref_entry_id.clone(),
                            path.clone(),
                            win,
                            cx,
                        );
                    } else {
                        (cb_click.on_select_folder_ref_child)(
                            folder_ref_entry_id.clone(),
                            root_path.clone(),
                            path.clone(),
                            win,
                            cx,
                        );
                    }
                }
            }
        })
        .child(leading_icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(is_broken, |el| el.line_through())
                .child(SharedString::from(row.label.clone())),
        );

    if is_checking {
        item = item.child(
            div()
                .flex_shrink_0()
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .border_1()
                .border_color(rgb(palette.accent)),
        );
    }

    if row.is_expandable {
        item = item.child(
            div()
                .flex_shrink_0()
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(3.0))
                .flex()
                .items_center()
                .justify_center()
                .when(is_broken, |el| el.opacity(0.3))
                .child(ui_icon(
                    if row.is_expanded {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronRight
                    },
                    12.0,
                    palette.text_muted,
                )),
        );
    }

    // Attach right-click ContextMenu per entry kind using gpui-component's ContextMenuExt
    let kind_for_menu = row.kind.clone();
    let cb_menu = callbacks;
    item.context_menu(move |menu, _win, _cx| match &kind_for_menu {
        TreeRowKind::File { entry_id, path } => {
            let mut m = menu;
            if is_broken {
                let id = entry_id.clone();
                let on_relink = cb_menu.on_relink_entry.clone();
                m = m.item(
                    PopupMenuItem::new("Relink…")
                        .icon(ui_icon(UiIcon::Edit, 14.0, palette.text_secondary))
                        .on_click(move |_ev, win, cx| on_relink(id.clone(), false, win, cx)),
                );
            } else {
                let rn_id = entry_id.clone();
                let rn_path = path.clone();
                let on_rename = cb_menu.on_rename_file.clone();
                m = m.item(
                    PopupMenuItem::new("Rename…")
                        .icon(ui_icon(UiIcon::Edit, 14.0, palette.text_secondary))
                        .on_click(move |_ev, win, cx| {
                            on_rename(Some(rn_id.clone()), rn_path.clone(), win, cx)
                        }),
                );
            }
            let copy_path = path.clone();
            let on_copy = cb_menu.on_copy_path.clone();
            m = m.item(
                PopupMenuItem::new("Copy path")
                    .icon(ui_icon(UiIcon::Copy, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| on_copy(copy_path.clone(), win, cx)),
            );
            let mv_id = entry_id.clone();
            let mv_label = display_file_name(path);
            let on_move = cb_menu.on_move_entry.clone();
            m = m.item(
                PopupMenuItem::new("Move to…")
                    .icon(ui_icon(UiIcon::ChevronRight, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| {
                        on_move(mv_id.clone(), mv_label.clone(), false, Vec::new(), win, cx)
                    }),
            );
            m = m.separator();
            let rm_id = entry_id.clone();
            let on_remove = cb_menu.on_remove_entry.clone();
            m = m.item(
                PopupMenuItem::new("Remove from Collection")
                    .icon(ui_icon(UiIcon::Close, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| on_remove(rm_id.clone(), win, cx)),
            );
            if !is_broken {
                let del_id = entry_id.clone();
                let del_path = path.clone();
                let on_delete = cb_menu.on_delete_file.clone();
                m = m.item(
                    PopupMenuItem::new("Delete file")
                        .icon(ui_icon(UiIcon::Trash, 14.0, palette.danger))
                        .on_click(move |_ev, win, cx| {
                            on_delete(Some(del_id.clone()), del_path.clone(), win, cx)
                        }),
                );
            }
            m
        }
        TreeRowKind::Group {
            entry_id,
            name,
            tree_path,
            ..
        } => {
            let parent_id = entry_id.clone();
            let parent_path = tree_path.clone();
            let on_new = cb_menu.on_new_subgroup.clone();
            let rn_id = entry_id.clone();
            let rn_name = name.clone();
            let on_rename = cb_menu.on_start_rename_group.clone();
            let mv_id = entry_id.clone();
            let mv_name = name.clone();
            let mv_path = tree_path.clone();
            let on_move = cb_menu.on_move_entry.clone();
            let del_id = entry_id.clone();
            let del_name = name.clone();
            let on_delete = cb_menu.on_delete_group.clone();

            menu.item(
                PopupMenuItem::new("New Group")
                    .icon(ui_icon(UiIcon::FolderPlus, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| {
                        on_new(parent_id.clone(), parent_path.clone(), win, cx)
                    }),
            )
            .item(
                PopupMenuItem::new("Rename")
                    .icon(ui_icon(UiIcon::Edit, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| {
                        on_rename(rn_id.clone(), rn_name.clone(), win, cx)
                    }),
            )
            .item(
                PopupMenuItem::new("Move to…")
                    .icon(ui_icon(UiIcon::ChevronRight, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| {
                        on_move(
                            mv_id.clone(),
                            mv_name.clone(),
                            true,
                            mv_path.clone(),
                            win,
                            cx,
                        )
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new("Delete Group (Promote children)")
                    .icon(ui_icon(UiIcon::Trash, 14.0, palette.danger))
                    .on_click(move |_ev, win, cx| {
                        on_delete(del_id.clone(), del_name.clone(), win, cx)
                    }),
            )
        }
        TreeRowKind::FolderRef { entry_id, path, .. } => {
            let mut m = menu;
            if is_broken {
                let id = entry_id.clone();
                let on_relink = cb_menu.on_relink_entry.clone();
                m = m.item(
                    PopupMenuItem::new("Relink…")
                        .icon(ui_icon(UiIcon::Edit, 14.0, palette.text_secondary))
                        .on_click(move |_ev, win, cx| on_relink(id.clone(), true, win, cx)),
                );
            }
            let mv_id = entry_id.clone();
            let mv_label = display_folder_name(path);
            let on_move = cb_menu.on_move_entry.clone();
            m = m.item(
                PopupMenuItem::new("Move to…")
                    .icon(ui_icon(UiIcon::ChevronRight, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| {
                        on_move(mv_id.clone(), mv_label.clone(), false, Vec::new(), win, cx)
                    }),
            );
            if is_broken {
                m = m.separator();
            }
            let rm_id = entry_id.clone();
            let on_remove = cb_menu.on_remove_entry.clone();
            m.item(
                PopupMenuItem::new("Remove from Collection")
                    .icon(ui_icon(UiIcon::Trash, 14.0, palette.danger))
                    .on_click(move |_ev, win, cx| on_remove(rm_id.clone(), win, cx)),
            )
        }
        TreeRowKind::FolderRefChildDir { path, .. } => {
            let copy_path = path.clone();
            let on_copy = cb_menu.on_copy_path.clone();
            menu.item(
                PopupMenuItem::new("Copy path")
                    .icon(ui_icon(UiIcon::Copy, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| on_copy(copy_path.clone(), win, cx)),
            )
        }
        TreeRowKind::FolderRefChildFile { path, .. } => {
            let rn_path = path.clone();
            let on_rename = cb_menu.on_rename_file.clone();
            let copy_path = path.clone();
            let on_copy = cb_menu.on_copy_path.clone();
            let del_path = path.clone();
            let on_delete = cb_menu.on_delete_file.clone();
            menu.item(
                PopupMenuItem::new("Rename…")
                    .icon(ui_icon(UiIcon::Edit, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| on_rename(None, rn_path.clone(), win, cx)),
            )
            .item(
                PopupMenuItem::new("Copy path")
                    .icon(ui_icon(UiIcon::Copy, 14.0, palette.text_secondary))
                    .on_click(move |_ev, win, cx| on_copy(copy_path.clone(), win, cx)),
            )
            .separator()
            .item(
                PopupMenuItem::new("Delete file")
                    .icon(ui_icon(UiIcon::Trash, 14.0, palette.danger))
                    .on_click(move |_ev, win, cx| on_delete(None, del_path.clone(), win, cx)),
            )
        }
    })
    .into_any_element()
}

/// Render the virtualized file tree list via `uniform_list` (handles 10,000+ entries smoothly).
pub fn render_virtual_file_tree(
    rows: Vec<FlattenedTreeRow>,
    scroll_handle: &UniformListScrollHandle,
    palette: ShellPalette,
    callbacks: TreeCallbacks,
) -> AnyElement {
    let row_count = rows.len();
    uniform_list("sidebar-file-tree", row_count, move |range, _win, _cx| {
        let mut items = Vec::with_capacity(range.len());
        for idx in range {
            if let Some(row) = rows.get(idx) {
                items.push(render_tree_row(
                    idx,
                    row.clone(),
                    palette,
                    callbacks.clone(),
                ));
            }
        }
        items
    })
    .track_scroll(scroll_handle)
    .size_full()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: &str, path: &str) -> Entry {
        Entry::File {
            id: id.into(),
            path: path.into(),
        }
    }

    fn group(id: &str, name: &str, children: Vec<Entry>) -> Entry {
        Entry::Group {
            id: id.into(),
            name: name.into(),
            children,
        }
    }

    fn folder_ref(id: &str, path: &str) -> Entry {
        Entry::FolderRef {
            id: id.into(),
            path: path.into(),
        }
    }

    #[test]
    fn enforces_single_selection_invariant_for_folder_ref_children() {
        assert!(is_folder_ref_child_open(
            r"C:\Vault\b.md",
            Some("c:/vault/B.md"),
            Some(r"C:\Vault\b.md")
        ));
        assert!(!is_folder_ref_child_open(
            "a.md",
            Some("b.md"),
            Some("b.md")
        ));

        let entries = vec![folder_ref("fr1", "/vault")];
        let mut expanded = HashSet::new();
        expanded.insert("fr1".to_string());
        let mut children = HashMap::new();
        children.insert(
            "/vault".to_string(),
            vec![
                FsEntry {
                    name: "a.md".into(),
                    path: "/vault/a.md".into(),
                    is_dir: false,
                    size: None,
                    is_text: Some(true),
                },
                FsEntry {
                    name: "b.md".into(),
                    path: "/vault/b.md".into(),
                    is_dir: false,
                    size: None,
                    is_text: Some(true),
                },
            ],
        );
        let broken = HashSet::new();
        let loading = HashSet::new();
        let readiness = HashMap::new();
        let rows = flatten_entries(&FlattenTreeParams {
            entries: &entries,
            expanded_ids: &expanded,
            broken_ids: &broken,
            folder_ref_children: &children,
            loading_folder_ids: &loading,
            folder_ref_readiness: &readiness,
            selected_entry_id: Some("/vault/b.md"),
            open_file_path: Some("/vault/b.md"),
            focused_row_id: None,
        });

        let selected: Vec<&str> = rows
            .iter()
            .filter(|r| r.is_selected)
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(
            selected,
            vec!["b"],
            "only open child may be highlighted; parent FolderRef must not be co-highlighted"
        );
        assert!(
            !rows[0].is_selected,
            "FolderRef parent row is never selected"
        );
    }

    #[test]
    fn flattens_10000_entries_quickly_and_accurately() {
        let mut children = Vec::with_capacity(10_000);
        for i in 0..10_000 {
            children.push(file(&format!("f-{i}"), &format!("/notes/note-{i}.md")));
        }
        let entries = vec![group("g-root", "All Notes", children)];
        let mut expanded = HashSet::new();
        expanded.insert("g-root".to_string());
        let empty_broken = HashSet::new();
        let empty_children = HashMap::new();
        let empty_loading = HashSet::new();
        let empty_readiness = HashMap::new();

        let rows = flatten_entries(&FlattenTreeParams {
            entries: &entries,
            expanded_ids: &expanded,
            broken_ids: &empty_broken,
            folder_ref_children: &empty_children,
            loading_folder_ids: &empty_loading,
            folder_ref_readiness: &empty_readiness,
            selected_entry_id: Some("f-500"),
            open_file_path: Some("/notes/note-500.md"),
            focused_row_id: Some("entry:f-500"),
        });
        assert_eq!(rows.len(), 10_001);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[1].depth, 1);
        assert!(rows[501].is_selected);
        assert!(rows[501].is_focused);
    }

    #[test]
    fn move_targets_exclude_moving_group_and_descendants() {
        let entries = vec![
            group("g1", "Parent", vec![group("g2", "Child", vec![])]),
            group("g3", "Sibling", vec![]),
        ];
        let targets = collect_move_targets(&entries, Some("g1"), Some(&[0]));
        let ids: Vec<&str> = targets.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["root", "g3"]);
    }

    #[test]
    fn keyboard_navigation_and_typeahead_work() {
        let entries = vec![
            group("g1", "Alpha", vec![file("f1", "/a/Beta.md")]),
            file("f2", "/Gamma.md"),
        ];
        let mut expanded = HashSet::new();
        let empty_broken = HashSet::new();
        let empty_children = HashMap::new();
        let empty_loading = HashSet::new();
        let empty_readiness = HashMap::new();

        let collapsed = flatten_entries(&FlattenTreeParams {
            entries: &entries,
            expanded_ids: &expanded,
            broken_ids: &empty_broken,
            folder_ref_children: &empty_children,
            loading_folder_ids: &empty_loading,
            folder_ref_readiness: &empty_readiness,
            selected_entry_id: None,
            open_file_path: None,
            focused_row_id: Some("entry:g1"),
        });
        assert_eq!(
            handle_tree_key(&collapsed, Some("entry:g1"), "ArrowRight"),
            TreeKeyAction::ToggleExpand("entry:g1".into())
        );
        assert_eq!(
            handle_tree_key(&collapsed, Some("entry:g1"), "F2"),
            TreeKeyAction::RenameRow(collapsed[0].clone())
        );
        assert_eq!(
            handle_tree_key(&collapsed, Some("entry:f2"), "Delete"),
            TreeKeyAction::DeleteRow(collapsed[1].clone())
        );

        expanded.insert("g1".into());
        let open = flatten_entries(&FlattenTreeParams {
            entries: &entries,
            expanded_ids: &expanded,
            broken_ids: &empty_broken,
            folder_ref_children: &empty_children,
            loading_folder_ids: &empty_loading,
            folder_ref_readiness: &empty_readiness,
            selected_entry_id: None,
            open_file_path: None,
            focused_row_id: Some("entry:g1"),
        });
        assert_eq!(
            handle_tree_key(&open, Some("entry:g1"), "ArrowRight"),
            TreeKeyAction::FocusRow("entry:f1".into())
        );
        assert_eq!(
            handle_tree_key(&open, Some("entry:f1"), "ArrowLeft"),
            TreeKeyAction::FocusRow("entry:g1".into())
        );

        let mut ta = TreeTypeahead::default();
        let now = Instant::now();
        ta.push('g', now);
        assert_eq!(
            ta.find_match(&open, 0).map(|r| r.label.as_str()),
            Some("Gamma")
        );
        ta.push('z', now + Duration::from_millis(800)); // resets after 700ms
        assert!(ta.find_match(&open, 0).is_none());
    }

    #[test]
    fn ensure_picked_markdown_files_exist_creates_absent_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let existing = temp.path().join("existing.md");
        std::fs::write(&existing, "keep me").unwrap();
        let missing = temp.path().join("brand-new.md");

        let created = ensure_picked_markdown_files_exist(&[
            existing.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
        ])
        .unwrap();

        assert_eq!(created.len(), 1);
        assert!(missing.exists());
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "keep me");
    }

    #[test]
    fn flatten_matching_entries_finds_files_in_collapsed_groups_and_folder_refs() {
        let entries = vec![
            Entry::Group {
                id: "g1".into(),
                name: "Archive".into(),
                children: vec![Entry::File {
                    id: "f1".into(),
                    path: "c:/notes/orbital-mission.md".into(),
                }],
            },
            Entry::File {
                id: "f2".into(),
                path: "c:/notes/extensions.json".into(),
            },
            Entry::FolderRef {
                id: "fr1".into(),
                path: "c:/ext".into(),
            },
        ];
        let mut fr_children = HashMap::new();
        fr_children.insert(
            "c:/ext".to_string(),
            vec![FsEntry {
                name: "LaneSpawner.cs".into(),
                path: "c:/ext/LaneSpawner.cs".into(),
                is_dir: false,
                is_text: Some(true),
                size: Some(128),
            }],
        );
        let empty = HashSet::new();
        let empty_readiness = HashMap::new();
        let params = FlattenTreeParams {
            entries: &entries,
            expanded_ids: &empty,
            broken_ids: &empty,
            folder_ref_children: &fr_children,
            loading_folder_ids: &empty,
            folder_ref_readiness: &empty_readiness,
            selected_entry_id: None,
            open_file_path: None,
            focused_row_id: None,
        };

        // Finds file inside collapsed group
        let m1 = flatten_matching_entries(&params, "orbital");
        assert_eq!(m1.len(), 1);
        assert_eq!(m1[0].label, "orbital-mission");

        // Finds cached FolderRef child
        let m2 = flatten_matching_entries(&params, "spawner");
        assert_eq!(m2.len(), 1);
        assert_eq!(m2[0].label, "LaneSpawner.cs");

        // Empty query returns normal unexpanded tree
        let all = flatten_matching_entries(&params, "   ");
        assert_eq!(all.len(), 3);
    }
}
