//! Authoritative root GPUI application coordinator (`CollectivesController` + `CollectivesApp`).
//!
//! Unites:
//! - `state/` (`AppStore`, `BackendRuntime`, `<1000ms` `StartupScheduler`, `OperationLeaseRegistry`,
//!   `CollectionsState`, `DocumentSession`, `NavigationState`, `QuickNotesWorkspace`)
//! - `shell/` & `sidebar/` (`CollectivesShellView`, `ShellCallbacks`, `FileTree`, `CollectionPicker`)
//! - `editor/` (`EditorView`, `EditorViewEvent`, WikiLinks, Slash templates, Charts, Formatting)
//! - `theme/` (`ThemeEngine`, `apply_theme_to_gpui`, `load_custom_fonts_into_gpui`, `SettingsView`,
//!   `TemplateManagerView`)
//! - `dialogs/` (`ModalLayerView`, `ModalStack`, `Announcer`, all 8 dialogs & banners)
//! - `quick_notes/` (`QuickNotesCompanionView`, `open_or_focus_quick_notes_window`)

use crate::actions::{OpenQuickNotes, OpenSettings};
use crate::dialogs::{
    Announcer, ChartEditorDialog, ContentSearchDialog, ContentSearchMatch, ContentSearchPage,
    ModalLayerView, ModalPlacement, ModalStack, MoveEntryDialog, MoveRelinkPromptDialog,
    MoveTargetOption, NoteLinkCandidateItem, NoteLinkCandidatesDialog, RecoveryDialog,
    RecoveryDraftItem, SimpleDialogMode, SimpleDialogView, ZipConflictDialog, ZipConflictItem,
    ZipResolution, render_editor_conflict_banner, render_save_notice_banner,
};
use crate::editor::{
    CustomTemplateEntry, EditorView, EditorViewEvent, WikiLinkStatus, WikiLinkToken,
    find_fragment_line, find_wikilinks_outside_code,
};
use crate::platform::{NativeDialogs, StartupThemeSnapshot};
use crate::quick_notes::{
    BulkDeleteViewUpdate, GlobalQuickNoteHotkey, QuickNoteActiveState, QuickNoteSummaryItem,
    QuickNotesCallbacks, close_quick_notes_window_if_open, is_quick_notes_window_open,
    open_or_focus_quick_notes_window, toggle_existing_quick_notes_window,
};
use crate::shell::{CollectivesShellView, ShellCallbacks, tab_label_for_path};
use crate::sidebar::{collect_move_targets, ensure_picked_markdown_files_exist};
use crate::state::{
    AppStore, BackendRuntime, ClosePreparationOutcome, HistoryDirection, STARTUP_MAX_DELAY_MS,
    SaveOutcome, StartupWave, WAVE1_DELAY_MS, WAVE2_DELAY_MS, WAVE3_DELAY_MS, find_entry_by_id,
    find_group_index_path, path_to_string, paths_equal,
};
use crate::theme::{
    CustomTemplateRecord, SettingsCallbacks, SettingsView, TemplateCallbacks, TemplateManagerView,
    TemplateOpOutcome, apply_theme_to_gpui, export_theme_to_file, import_theme_from_file,
    load_custom_fonts_into_gpui, resolve_theme_tokens, validate_settings,
};
use crate::types::{
    BacklinkItem, DocumentConflictKind, DocumentFileKind, ModalKind, NoticeSeverity,
    OutlineHeading, QuickNoteSaveStatus, TabItem, ThemeTokens, WikiLinkFragment,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri_app_lib::application::domain::{Collection, Entry, NoteLinkCandidate, Settings};
use tauri_app_lib::application::services;
use tauri_app_lib::repositories::templates::{
    CreateTemplateResult, DeleteTemplateResult, RenameTemplateResult, ReplaceTemplateResult,
    WriteTemplateResult,
};
use tauri_app_lib::theme_io::ImportedThemeFont;

/// Debounced autosave delay after editor edits (`600ms`).
pub const AUTOSAVE_DEBOUNCE_MS: u64 = 600;
/// Periodic backend event & autosave poll interval (`50ms`).
pub const EVENT_POLL_INTERVAL_MS: u64 = 50;
/// Grace timeout waiting for active operation leases during window close.
pub const CLOSE_LEASE_TIMEOUT_MS: u64 = 500;

/// Outcome of resolving a clicked `[[wikilink]]` token against the active collection.
#[derive(Debug, Clone)]
pub enum WikiLinkAction {
    OpenUnique {
        candidate: NoteLinkCandidate,
        fragment: Option<WikiLinkFragment>,
        target_line: Option<usize>,
    },
    ChooseAmbiguous {
        note_name: String,
        fragment: Option<WikiLinkFragment>,
        candidates: Vec<NoteLinkCandidate>,
    },
    Missing {
        note_name: String,
    },
}

/// Convert a lightweight cached `StartupThemeSnapshot` into initial `ThemeTokens` before full settings load.
pub fn theme_tokens_from_startup_snapshot(
    snapshot: Option<&StartupThemeSnapshot>,
    system_is_dark: bool,
) -> ThemeTokens {
    let Some(snap) = snapshot else {
        return resolve_theme_tokens(&Settings::default(), system_is_dark);
    };
    let mut settings = Settings::default();
    if let Some(theme) = &snap.theme {
        settings.theme = theme.clone();
    }
    if let Some(accent) = &snap.accent {
        settings.color_accent = Some(accent.clone());
    }
    if let Some(scale) = snap.font_scale {
        settings.font_scale = scale;
    }
    settings.note_layout = snap.note_layout.clone();
    settings.note_width = snap.note_width;
    settings.tab_width = snap.tab_width;
    settings.theme_colors = Some(tauri_app_lib::settings::ThemeColors {
        background: snap.background.clone(),
        surface: snap.surface.clone(),
        text: snap.text.clone(),
        secondary_text: snap.secondary_text.clone(),
        ..Default::default()
    });
    resolve_theme_tokens(&settings, system_is_dark)
}

/// Headless, unit-testable coordinator uniting `AppStore`, `Announcer`, `ThemeTokens`,
/// debounced autosave tracking, WikiLink/Chart/Template workflows, and Quick Notes bridging.
pub struct CollectivesController {
    pub store: AppStore,
    pub announcer: Announcer,
    pub theme_tokens: ThemeTokens,
    pub system_is_dark: bool,
    pub autosave_due_at: Option<Instant>,
}

impl CollectivesController {
    pub fn new(runtime: BackendRuntime, system_is_dark: bool) -> Self {
        let store = AppStore::new(runtime);
        let theme_tokens =
            theme_tokens_from_startup_snapshot(store.cached_startup_theme.as_ref(), system_is_dark);
        Self {
            store,
            announcer: Announcer::new(),
            theme_tokens,
            system_is_dark,
            autosave_due_at: None,
        }
    }

    pub fn recompute_theme_tokens(&mut self) {
        self.theme_tokens = resolve_theme_tokens(&self.store.settings, self.system_is_dark);
    }

    /// Run Phase 0 + Critical Path startup and recompute full theme tokens.
    pub fn run_startup_critical_path(&mut self) -> Result<(), String> {
        let res = self.store.run_startup_critical_path();
        self.recompute_theme_tokens();
        res
    }

    pub fn run_startup_wave(&mut self, wave: StartupWave) {
        self.store.run_startup_wave(wave);
        if matches!(wave, StartupWave::Wave3ValidationAndRecovery)
            && !self.store.pending_recovery_drafts.is_empty()
        {
            let count = self.store.pending_recovery_drafts.len();
            self.announcer.polite(
                &format!(
                    "{count} unconfirmed recovery {} available.",
                    if count == 1 { "draft" } else { "drafts" }
                ),
                "recovery-drafts",
                false,
            );
        }
    }

    pub fn run_all_startup_waves(&mut self) {
        self.store.run_all_startup_waves();
        self.recompute_theme_tokens();
    }

    /// Create a new Markdown note file exclusively on disk, add it to the active collection, and open it.
    pub fn create_note_in_active_collection(
        &mut self,
        raw_name: &str,
        directory: Option<&Path>,
        initial_content: &str,
    ) -> Result<String, String> {
        let active_id = self
            .store
            .collections
            .active_collection_id
            .clone()
            .ok_or_else(|| "Select or create a collection first.".to_string())?;
        let trimmed = raw_name.trim();
        if trimmed.is_empty() {
            return Err("Note name cannot be empty.".into());
        }
        let file_name = if trimmed.to_ascii_lowercase().ends_with(".md")
            || trimmed.to_ascii_lowercase().ends_with(".markdown")
        {
            trimmed.to_string()
        } else {
            format!("{trimmed}.md")
        };

        let target_dir = if let Some(dir) = directory {
            dir.to_path_buf()
        } else if let Some(saved) = self
            .store
            .persisted_ui()
            .note_directories
            .get(&active_id)
            .map(PathBuf::from)
            .filter(|p| p.exists())
        {
            saved
        } else {
            let fallback = self
                .store
                .runtime
                .paths
                .collections_dir()
                .join("notes")
                .join(&active_id);
            std::fs::create_dir_all(&fallback)
                .map_err(|e| format!("Could not create notes directory: {e}"))?;
            fallback
        };

        let dest_path = target_dir.join(&file_name);
        let dest_str = path_to_string(&dest_path);
        services::create_file(
            &self.store.runtime.services,
            dest_str.clone(),
            initial_content.to_string(),
        )
        .map_err(|e| format!("{}: {}", e.code, e.message))?;

        let deltas = self.store.collections.add_files(
            &self.store.runtime.services,
            &self.store.runtime.watch_state,
            &self.store.runtime.identity_cache,
            std::slice::from_ref(&dest_str),
            None,
            &self.store.expanded_nodes,
        )?;
        let entry_id = deltas
            .iter()
            .find(|d| paths_equal(d.path.as_deref(), Some(&dest_str)))
            .map(|d| d.entry_id.clone())
            .or_else(|| {
                self.store
                    .collections
                    .active_collection()
                    .and_then(|c| crate::state::find_entry_id_by_path(&c.entries, &dest_str))
            })
            .ok_or_else(|| "Created file was not found in collection metadata.".to_string())?;

        self.store.select_entry(Some(entry_id.clone()))?;
        self.store.navigation.invalidate_link_cache();
        self.announcer
            .polite(&format!("Created note {file_name}."), "note-create", false);
        Ok(entry_id)
    }

    /// Collect all file paths known to the active collection (manifest files + loaded FolderRef children)
    /// for resolving Obsidian `![[filename.ext]]` media embeds.
    pub fn active_collection_file_paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        if let Some(col) = self.store.collections.active_collection() {
            fn collect_manifest(entries: &[Entry], out: &mut Vec<String>) {
                for entry in entries {
                    match entry {
                        Entry::File { path, .. } => out.push(path.clone()),
                        Entry::Group { children, .. } => collect_manifest(children, out),
                        Entry::FolderRef { .. } => {}
                    }
                }
            }
            collect_manifest(&col.entries, &mut paths);
        }
        for children in self.store.collections.folder_ref_children.values() {
            for child in children {
                if !child.is_dir {
                    paths.push(child.path.clone());
                }
            }
        }
        paths
    }

    /// Fallback directory for pasted media attachments when a note has no explicit parent directory.
    pub fn active_collection_fallback_attachment_dir(&self) -> Option<PathBuf> {
        let active_id = self.store.collections.active_collection_id.as_deref()?;
        if let Some(saved) = self
            .store
            .persisted_ui()
            .note_directories
            .get(active_id)
            .map(PathBuf::from)
            .filter(|p| p.exists())
        {
            return Some(saved);
        }
        Some(
            self.store
                .runtime
                .paths
                .collections_dir()
                .join("notes")
                .join(active_id),
        )
    }

    /// Automatically add newly pasted media files to the active Collection (in the same group as
    /// the current note when applicable, or at the collection root) without creating duplicate entries.
    pub fn register_pasted_media_in_active_collection(
        &mut self,
        paths: &[String],
    ) -> Result<usize, String> {
        let Some(active_col) = self.store.collections.active_collection().cloned() else {
            return Ok(0);
        };
        let parent_group_id = self
            .store
            .document
            .open_entry_id
            .as_deref()
            .and_then(|eid| self.store.collections.get_parent_group_id(eid));

        let mut new_paths = Vec::new();
        for raw in paths {
            let normalized = raw.replace('\\', "/");
            if crate::state::find_entry_id_by_path(&active_col.entries, &normalized).is_none()
                && !new_paths
                    .iter()
                    .any(|p: &String| paths_equal(Some(p), Some(&normalized)))
            {
                new_paths.push(normalized);
            }
        }

        let added_count = new_paths.len();
        if !new_paths.is_empty() {
            self.store.collections.add_files(
                &self.store.runtime.services,
                &self.store.runtime.watch_state,
                &self.store.runtime.identity_cache,
                &new_paths,
                parent_group_id.as_deref(),
                &self.store.expanded_nodes,
            )?;
        }

        // If any pasted file landed inside a loaded FolderRef directory, refresh its cached children too.
        let mut refreshed_dirs = Vec::new();
        for raw in paths {
            if let Some(parent) = Path::new(raw).parent() {
                let parent_str = path_to_string(parent);
                let norm = crate::state::normalize_path_key(&parent_str);
                if self
                    .store
                    .collections
                    .folder_ref_children
                    .contains_key(&norm)
                    && !refreshed_dirs.contains(&norm)
                {
                    let _ = self
                        .store
                        .collections
                        .load_folder_ref_children(&self.store.runtime.services, &parent_str);
                    refreshed_dirs.push(norm);
                }
            }
        }

        if added_count > 0 {
            self.store.navigation.invalidate_link_cache();
            let label = if added_count == 1 {
                "Added pasted media file to collection.".to_string()
            } else {
                format!("Added {added_count} pasted media files to collection.")
            };
            self.announcer.polite(&label, "media-paste", false);
        }
        Ok(added_count)
    }

    /// Open a media file path in a tab inside the active collection (registering it first if needed).
    pub fn open_media_path_in_active_collection(&mut self, path: &str) -> Result<bool, String> {
        let normalized = path.replace('\\', "/");
        if self.store.select_entry(Some(normalized.clone()))? {
            return Ok(true);
        }
        if Path::new(&normalized).is_file() {
            let _ =
                self.register_pasted_media_in_active_collection(std::slice::from_ref(&normalized))?;
            return self.store.select_entry(Some(normalized));
        }
        Ok(false)
    }

    /// Handle live editor content edit; returns `true` if accepted for the active session key.
    pub fn on_editor_content_changed(
        &mut self,
        session_key: &str,
        content: String,
        now: Instant,
    ) -> bool {
        if self.store.document.session_key() != session_key {
            return false;
        }
        self.store
            .document
            .update_content(&self.store.runtime.ui_state_store, content);
        if self.store.document.file_kind == Some(DocumentFileKind::Markdown) {
            self.store
                .navigation
                .refresh_outline(&self.store.document.current_content);
        }
        if self.store.document.is_dirty
            && !self.store.document.is_read_only
            && self.store.document.conflict_kind.is_none()
        {
            self.autosave_due_at = Some(now + Duration::from_millis(AUTOSAVE_DEBOUNCE_MS));
        } else {
            self.autosave_due_at = None;
        }
        true
    }

    /// Flush debounced autosave if due.
    pub fn flush_autosave_if_due(&mut self, now: Instant) -> Option<Result<SaveOutcome, String>> {
        let due = self.autosave_due_at?;
        if now < due {
            return None;
        }
        self.autosave_due_at = None;
        if !self.store.document.is_dirty
            || self.store.document.is_read_only
            || self.store.document.conflict_kind.is_some()
        {
            return None;
        }
        Some(self.save_active_document())
    }

    /// Immediately save the active document under a `"save"` `OperationLease`.
    pub fn save_active_document(&mut self) -> Result<SaveOutcome, String> {
        self.autosave_due_at = None;
        let _lease = self.store.leases.acquire("save");
        match self.store.document.save_file(
            &self.store.runtime.services,
            &self.store.runtime.ui_state_store,
            None,
        ) {
            Ok(outcome) => {
                if outcome.written {
                    self.store.sync_file_cache_after_active_save();
                }
                if !outcome.warnings.is_empty() {
                    self.announcer
                        .polite(&outcome.warnings.join(" "), "save-warning", false);
                }
                self.store.refresh_recovery_drafts();
                Ok(outcome)
            }
            Err(err) => {
                self.announcer.alert(&err, "save-error", false);
                Err(err)
            }
        }
    }

    /// Resolve a clicked `[[wikilink]]` token into a concrete navigation or disambiguation action.
    pub fn resolve_wikilink_action(
        &mut self,
        token: &WikiLinkToken,
    ) -> Result<WikiLinkAction, String> {
        let Some(collection_id) = self.store.collections.active_collection_id.clone() else {
            return Ok(WikiLinkAction::Missing {
                note_name: token.note_name.clone(),
            });
        };
        let source_path = self.store.document.open_file_path.clone();
        let candidates = self.store.navigation.resolve_note_link_candidates(
            &self.store.runtime.services,
            &collection_id,
            &token.note_name,
            source_path.as_deref(),
        )?;

        match candidates.len() {
            0 => Ok(WikiLinkAction::Missing {
                note_name: token.note_name.clone(),
            }),
            1 => {
                let candidate = candidates.into_iter().next().unwrap();
                let target_line =
                    self.open_wikilink_candidate(&candidate, token.fragment.as_ref())?;
                Ok(WikiLinkAction::OpenUnique {
                    candidate,
                    fragment: token.fragment.clone(),
                    target_line,
                })
            }
            _ => Ok(WikiLinkAction::ChooseAmbiguous {
                note_name: token.note_name.clone(),
                fragment: token.fragment.clone(),
                candidates,
            }),
        }
    }

    /// Open a resolved WikiLink candidate (manifest file or FolderRef child) and return its 1-based fragment line.
    pub fn open_wikilink_candidate(
        &mut self,
        candidate: &NoteLinkCandidate,
        fragment: Option<&WikiLinkFragment>,
    ) -> Result<Option<usize>, String> {
        let target_id = if candidate.folder_ref_root_path.is_some() {
            candidate.path.clone()
        } else {
            candidate.entry_id.clone()
        };
        let opened = self.store.select_entry(Some(target_id))?;
        if !opened {
            return Ok(None);
        }
        if let Some(frag) = fragment {
            self.store.document.navigate_to(frag.clone());
            let line = find_fragment_line(&self.store.document.current_content, frag)
                .map(|zero_based| zero_based + 1);
            return Ok(line);
        }
        Ok(None)
    }

    /// Build a resolved status lookup map for every `[[wikilink]]` in the currently open document.
    pub fn build_wikilink_status_map(&mut self) -> HashMap<String, WikiLinkStatus> {
        let mut map = HashMap::new();
        let Some(collection_id) = self.store.collections.active_collection_id.clone() else {
            return map;
        };
        let source_path = self.store.document.open_file_path.clone();
        let content = self.store.document.current_content.clone();
        let spans = find_wikilinks_outside_code(&content);
        for span in spans {
            let key = span.token.note_name.to_ascii_lowercase();
            if map.contains_key(&key) {
                continue;
            }
            let status = match self.store.navigation.resolve_note_link_candidates(
                &self.store.runtime.services,
                &collection_id,
                &span.token.note_name,
                source_path.as_deref(),
            ) {
                Ok(cands) if cands.is_empty() => WikiLinkStatus::Missing,
                Ok(cands) if cands.len() == 1 => WikiLinkStatus::Resolved,
                Ok(cands) => WikiLinkStatus::Ambiguous(cands.len()),
                Err(_) => WikiLinkStatus::Missing,
            };
            map.insert(key, status);
        }
        map
    }

    /// Apply a `session_key`-guarded chart YAML splice (`DEC-020`), update `DocumentSession`, and save.
    pub fn apply_chart_edit(
        &mut self,
        expected_session_key: &str,
        yaml_range: Range<usize>,
        new_yaml: &str,
    ) -> Result<bool, String> {
        if self.store.document.is_read_only
            || self.store.document.session_key() != expected_session_key
            || yaml_range.start > yaml_range.end
            || yaml_range.end > self.store.document.current_content.len()
        {
            return Ok(false);
        }
        let replacement = new_yaml.trim_end_matches(['\r', '\n']).to_string();
        let current = &self.store.document.current_content;
        let mut updated = String::with_capacity(current.len() + replacement.len());
        updated.push_str(&current[..yaml_range.start]);
        updated.push_str(&replacement);
        updated.push_str(&current[yaml_range.end..]);

        self.store
            .document
            .update_content(&self.store.runtime.ui_state_store, updated);
        self.store.refresh_active_reference_panels();
        let _ = self.save_active_document()?;
        Ok(true)
    }

    // --- Custom Templates CRUD (`DEC-022`) ---

    pub fn list_custom_template_records(&self) -> Result<Vec<CustomTemplateRecord>, String> {
        let items = services::list_custom_templates(&self.store.runtime.services)?;
        Ok(items
            .into_iter()
            .map(|t| CustomTemplateRecord {
                id: t.id,
                name: t.name,
                content: t.content,
                revision: t.revision,
            })
            .collect())
    }

    pub fn list_custom_templates_for_editor(&self) -> Vec<CustomTemplateEntry> {
        self.list_custom_template_records()
            .unwrap_or_default()
            .into_iter()
            .map(|t| CustomTemplateEntry {
                id: t.id,
                name: t.name,
                content: t.content,
                revision: t.revision,
            })
            .collect()
    }

    pub fn create_custom_template(
        &mut self,
        name: String,
        content: String,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::create_custom_template(&self.store.runtime.services, name, content)? {
            CreateTemplateResult::Created { template } => {
                Ok(TemplateOpOutcome::Created(CustomTemplateRecord {
                    id: template.id,
                    name: template.name,
                    content: template.content,
                    revision: template.revision,
                }))
            }
            CreateTemplateResult::Conflict { existing } => Ok(TemplateOpOutcome::ConflictCreate {
                existing: CustomTemplateRecord {
                    id: existing.id,
                    name: existing.name,
                    content: existing.content,
                    revision: existing.revision,
                },
            }),
        }
    }

    pub fn update_custom_template(
        &mut self,
        id: String,
        revision: u64,
        content: String,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::update_custom_template(
            &self.store.runtime.services,
            &id,
            revision,
            content,
        )? {
            WriteTemplateResult::Updated { template } => {
                Ok(TemplateOpOutcome::Updated(CustomTemplateRecord {
                    id: template.id,
                    name: template.name,
                    content: template.content,
                    revision: template.revision,
                }))
            }
            WriteTemplateResult::Stale { .. } | WriteTemplateResult::NotFound { .. } => {
                Ok(TemplateOpOutcome::Stale)
            }
            WriteTemplateResult::ConfirmationRequired => {
                Err("Confirmation is required to overwrite this template.".into())
            }
        }
    }

    pub fn overwrite_custom_template(
        &mut self,
        id: String,
        revision: u64,
        content: String,
        confirmed: bool,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::overwrite_custom_template(
            &self.store.runtime.services,
            &id,
            revision,
            content,
            confirmed,
        )? {
            WriteTemplateResult::Updated { template } => {
                Ok(TemplateOpOutcome::Replaced(CustomTemplateRecord {
                    id: template.id,
                    name: template.name,
                    content: template.content,
                    revision: template.revision,
                }))
            }
            WriteTemplateResult::Stale { .. } | WriteTemplateResult::NotFound { .. } => {
                Ok(TemplateOpOutcome::Stale)
            }
            WriteTemplateResult::ConfirmationRequired => {
                Err("Confirmation is required to replace this template.".into())
            }
        }
    }

    pub fn rename_custom_template(
        &mut self,
        id: String,
        revision: u64,
        new_name: String,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::rename_custom_template(
            &self.store.runtime.services,
            &id,
            revision,
            new_name,
        )? {
            RenameTemplateResult::Renamed { template } => {
                Ok(TemplateOpOutcome::Renamed(CustomTemplateRecord {
                    id: template.id,
                    name: template.name,
                    content: template.content,
                    revision: template.revision,
                }))
            }
            RenameTemplateResult::Conflict { source, target } => {
                Ok(TemplateOpOutcome::ConflictRename {
                    source: CustomTemplateRecord {
                        id: source.id,
                        name: source.name,
                        content: source.content,
                        revision: source.revision,
                    },
                    target: CustomTemplateRecord {
                        id: target.id,
                        name: target.name,
                        content: target.content,
                        revision: target.revision,
                    },
                })
            }
            RenameTemplateResult::Stale { .. } | RenameTemplateResult::NotFound { .. } => {
                Ok(TemplateOpOutcome::Stale)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_custom_template_from_rename(
        &mut self,
        source_id: String,
        source_rev: u64,
        target_id: String,
        target_rev: u64,
        confirmed_name: String,
        confirmed: bool,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::replace_custom_template_from_rename(
            &self.store.runtime.services,
            &source_id,
            source_rev,
            &target_id,
            target_rev,
            &confirmed_name,
            confirmed,
        )? {
            ReplaceTemplateResult::Replaced { template } => {
                Ok(TemplateOpOutcome::Replaced(CustomTemplateRecord {
                    id: template.id,
                    name: template.name,
                    content: template.content,
                    revision: template.revision,
                }))
            }
            ReplaceTemplateResult::ConfirmationRequired => {
                Err("Confirmation is required to replace this template.".into())
            }
            _ => Ok(TemplateOpOutcome::Stale),
        }
    }

    pub fn delete_custom_template(
        &mut self,
        id: String,
        revision: u64,
        confirmed: bool,
    ) -> Result<TemplateOpOutcome, String> {
        let _lease = self.store.leases.acquire("templates");
        match services::delete_custom_template(
            &self.store.runtime.services,
            &id,
            revision,
            confirmed,
        )? {
            DeleteTemplateResult::Deleted { id } => Ok(TemplateOpOutcome::Deleted { id }),
            DeleteTemplateResult::ConfirmationRequired => {
                Err("Confirmation is required to delete this template.".into())
            }
            DeleteTemplateResult::Stale { .. } | DeleteTemplateResult::NotFound { .. } => {
                Ok(TemplateOpOutcome::Stale)
            }
        }
    }

    // --- Settings & Theme Application ---

    pub fn apply_settings_and_fonts(
        &mut self,
        mut next: Settings,
        pending_fonts: HashMap<String, PathBuf>,
        imported_theme_fonts: HashMap<String, ImportedThemeFont>,
    ) -> Result<Settings, String> {
        validate_settings(&next)?;
        let _lease = self.store.leases.acquire("settings");

        // Import staged local font files and map their saved file_name onto matching CustomFont entries.
        if let Some(fonts) = next.custom_fonts.as_mut() {
            for font in fonts.iter_mut() {
                if let Some(source_path) = pending_fonts.get(&font.file_name) {
                    let imported = services::import_font(
                        &self.store.runtime.services,
                        path_to_string(source_path),
                        font.family.clone(),
                        font.weight.clone(),
                        font.style.clone(),
                    )?;
                    font.file_name = imported.file_name;
                } else if let Some(theme_font) = imported_theme_fonts.get(&font.file_name) {
                    let imported = services::import_font_base64(
                        &self.store.runtime.services,
                        theme_font.file_name.clone(),
                        theme_font.family.clone(),
                        theme_font.weight.clone(),
                        theme_font.style.clone(),
                        theme_font.base64_data.clone(),
                    )?;
                    font.file_name = imported.file_name;
                }
            }
        }

        let recovery_confirmed = self.store.settings_load_issue.is_some();
        self.store.save_settings(next.clone(), recovery_confirmed)?;
        self.recompute_theme_tokens();
        Ok(next)
    }

    // --- External Conflict & Recovery Draft Workflows ---

    pub fn overwrite_external_conflict(&mut self) -> Result<bool, String> {
        let Some(path) = self.store.document.open_file_path.clone() else {
            return Ok(false);
        };
        let disk = services::read_file(&self.store.runtime.services, path)
            .map_err(|e| format!("{}: {}", e.code, e.message))?;
        let _lease = self.store.leases.acquire("save");
        let ok = self.store.document.overwrite_external_version(
            &self.store.runtime.services,
            &self.store.runtime.ui_state_store,
            &disk.version_token,
        )?;
        if ok {
            self.store.sync_file_cache_after_active_save();
        }
        self.store.refresh_recovery_drafts();
        Ok(ok)
    }

    pub fn reload_external_conflict(&mut self) -> Result<bool, String> {
        self.autosave_due_at = None;
        let ok = self.store.document.reload_and_discard(
            &self.store.runtime.services,
            &self.store.runtime.ui_state_store,
        )?;
        if ok {
            self.store.sync_file_cache_after_active_save();
        }
        self.store.refresh_active_reference_panels();
        self.store.refresh_recovery_drafts();
        Ok(ok)
    }

    pub fn save_conflict_draft_copy(&mut self, dest_path: &str) -> Result<(), String> {
        let _lease = self.store.leases.acquire("save");
        self.store
            .document
            .save_draft_copy(&self.store.runtime.services, dest_path)?;
        self.store.set_notice(
            "Saved copy",
            format!("Saved a copy of your draft to {dest_path}."),
            NoticeSeverity::Info,
        );
        Ok(())
    }

    pub fn restore_recovery_draft(&mut self, draft_id: &str) -> Result<bool, String> {
        self.store.refresh_recovery_drafts();
        let Some(draft) = self
            .store
            .pending_recovery_drafts
            .iter()
            .find(|d| d.id == draft_id)
            .cloned()
        else {
            return Err("Recovery draft is no longer available.".into());
        };
        if !draft.collection_id.is_empty()
            && self.store.collections.active_collection_id.as_deref()
                != Some(draft.collection_id.as_str())
            && self
                .store
                .collections
                .get_collection(&draft.collection_id)
                .is_some()
        {
            let _ = self.store.open_collection(&draft.collection_id);
        }
        let ok = self.store.document.restore_recovered_draft(
            &self.store.runtime.services,
            &self.store.runtime.ui_state_store,
            &draft,
            Some(draft.entry_id.clone()),
        )?;
        if ok {
            self.store.selected_entry_id = Some(draft.entry_id.clone());
            if let Some(col_id) = self.store.collections.active_collection_id.clone() {
                self.store
                    .navigation
                    .tabs
                    .ensure_tab(&col_id, &draft.entry_id, &draft.path);
            }
            self.store.refresh_active_reference_panels();
            self.store.refresh_recovery_drafts();
        }
        Ok(ok)
    }

    pub fn discard_recovery_draft(&mut self, draft_id: &str) -> Result<(), String> {
        crate::state::DocumentSession::discard_recovered_draft(
            &self.store.runtime.ui_state_store,
            draft_id,
        )?;
        self.store.refresh_recovery_drafts();
        Ok(())
    }

    // --- Archive ZIP Workflows under OperationLease ---

    pub fn export_collection_zip(
        &mut self,
        collection_id: &str,
        dest_zip_path: &str,
    ) -> Result<(), String> {
        let _lease = self.store.leases.acquire("archive");
        self.store.collections.export_collection_to_zip(
            &self.store.runtime.services,
            collection_id,
            dest_zip_path,
        )?;
        self.store.set_notice(
            "Collection exported",
            format!("Exported ZIP archive to {dest_zip_path}."),
            NoticeSeverity::Info,
        );
        Ok(())
    }

    pub fn import_collection_zip(
        &mut self,
        zip_path: &str,
        dest_folder: &str,
        resolutions: HashMap<String, ZipResolution>,
    ) -> Result<Collection, String> {
        let _lease = self.store.leases.acquire("archive");
        let wire_resolutions: HashMap<String, String> = resolutions
            .into_iter()
            .map(|(k, v)| {
                let wire = match v {
                    ZipResolution::Overwrite => "overwrite",
                    ZipResolution::Rename => "rename",
                    ZipResolution::Skip => "skip",
                };
                (k, wire.to_string())
            })
            .collect();
        let imported = self.store.collections.import_zip(
            &self.store.runtime.services,
            zip_path,
            dest_folder,
            wire_resolutions,
        )?;
        let _ = self.store.open_collection(&imported.id);
        self.store.set_notice(
            "Collection imported",
            format!("Imported “{}” from ZIP.", imported.name),
            NoticeSeverity::Info,
        );
        Ok(imported)
    }

    /// Safe-close barrier: waits for leases, flushes dirty document & Quick Notes, persists UI state.
    pub fn try_prepare_close(&mut self, lease_timeout: Duration) -> ClosePreparationOutcome {
        self.autosave_due_at = None;
        self.store.try_prepare_close(lease_timeout)
    }

    // --- Quick Notes Mapping Helpers ---

    pub fn quick_note_summaries(&self) -> Vec<QuickNoteSummaryItem> {
        self.store
            .quick_notes
            .notes
            .iter()
            .map(|s| QuickNoteSummaryItem {
                id: s.id.clone(),
                title: s.title.clone(),
                display_title: s.display_title.clone(),
                revision: s.revision,
                updated_at_label: format_epoch_millis(s.updated_at as i64),
            })
            .collect()
    }

    pub fn quick_note_active_state(&self) -> Option<QuickNoteActiveState> {
        let st = self.store.quick_notes.active_state()?;
        Some(QuickNoteActiveState {
            id: st.note.id,
            revision: st.note.revision,
            title: st.title,
            content: st.content,
            saved_content: st.note.content,
            dirty: st.dirty,
            saving: st.saving,
            journal_safe: st.journal_safe,
            status: st.status,
            error: st.error,
        })
    }
}

fn format_epoch_millis(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "Recently".into())
}

#[derive(Debug, Clone)]
struct PendingChartEdit {
    session_key: String,
    yaml_range: Range<usize>,
}

/// Authoritative root GPUI view orchestrating `CollectivesController`, `CollectivesShellView`,
/// `EditorView`, `ModalLayerView`, `QuickNotesWindowHandle`, `<1000ms` progressive startup waves,
/// 50ms backend event/autosave loop, and safe window-close interception.
pub struct CollectivesApp {
    focus_handle: FocusHandle,
    controller: Rc<RefCell<CollectivesController>>,
    shell: Entity<CollectivesShellView>,
    editor: Entity<EditorView>,
    modal_layer: Option<Entity<ModalLayerView>>,
    modal_stack: ModalStack,
    quick_notes_open: bool,
    pending_chart_edit: Option<PendingChartEdit>,
    synced_session_key: String,
    synced_content: String,
    synced_wikilink_statuses: Option<HashMap<String, WikiLinkStatus>>,
    quick_note_hotkey: Option<GlobalQuickNoteHotkey>,
    _editor_sub: Subscription,
    _background_tasks: Vec<Task<()>>,
}

impl Focusable for CollectivesApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl CollectivesApp {
    pub fn new(runtime: BackendRuntime, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let system_is_dark = true;
        let controller = Rc::new(RefCell::new(CollectivesController::new(
            runtime.clone(),
            system_is_dark,
        )));

        // Synchronously apply cached startup theme before first frame to prevent theme flash.
        {
            let initial_tokens = controller.borrow().theme_tokens.clone();
            apply_theme_to_gpui(&initial_tokens, cx);
        }

        // Run critical startup path (settings + collections + last active collection + last note).
        {
            let mut ctrl = controller.borrow_mut();
            if let Err(err) = ctrl.run_startup_critical_path()
                && ctrl.store.notice.is_none()
            {
                ctrl.store
                    .set_notice("Startup issue", err, NoticeSeverity::Error);
            }
            apply_theme_to_gpui(&ctrl.theme_tokens, cx);
        }

        let shell = cx.new(|cx| CollectivesShellView::new_with_cx(runtime.clone(), cx));
        let editor = cx.new(|cx| EditorView::new(window, cx));

        let app_weak_ed = cx.entity().downgrade();
        let editor_sub = cx.subscribe_in(
            &editor,
            window,
            move |_this, _editor, event: &EditorViewEvent, window, cx| {
                let event = event.clone();
                let weak = app_weak_ed.clone();
                window.defer(cx, move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.handle_editor_event(event, window, cx);
                    });
                });
            },
        );

        let mut app = Self {
            focus_handle,
            controller,
            shell,
            editor,
            modal_layer: None,
            modal_stack: ModalStack::new(),
            quick_notes_open: false,
            pending_chart_edit: None,
            synced_session_key: String::new(),
            synced_content: String::new(),
            synced_wikilink_statuses: None,
            quick_note_hotkey: GlobalQuickNoteHotkey::register_default().ok(),
            _editor_sub: editor_sub,
            _background_tasks: Vec::new(),
        };

        // Install ShellCallbacks bridging every shell/sidebar/topbar action into CollectivesApp.
        app.install_shell_callbacks(cx);

        // Initial synchronization of shell, editor, custom templates, and WikiLink statuses.
        app.sync_all_views(window, cx);

        // If corrupt settings were detected on launch, present SettingsRecoveryDialog immediately.
        let recovery_issue = app.controller.borrow().store.settings_load_issue.clone();
        if let Some(issue) = recovery_issue {
            app.open_settings_recovery_modal(issue, window, cx);
        }

        // Intercept OS/titlebar close events so active OperationLeases & dirty buffers flush safely.
        let app_weak_close = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            app_weak_close
                .update(cx, |this, cx| this.handle_window_should_close(window, cx))
                .unwrap_or(true)
        });

        // Schedule `<1000ms` progressive startup waves (16ms / 70ms / 150ms) + 1000ms watchdog.
        app.schedule_startup_waves(window, cx);

        // Start 50ms periodic poll loop draining ChannelEventSink and flushing due debounced autosaves.
        app.start_event_and_autosave_loop(window, cx);

        app
    }

    fn schedule_startup_waves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wave_schedule = [
            (StartupWave::Wave1EventsAndFonts, WAVE1_DELAY_MS),
            (StartupWave::Wave2WatchAndIdentity, WAVE2_DELAY_MS),
            (StartupWave::Wave3ValidationAndRecovery, WAVE3_DELAY_MS),
        ];

        for (wave, delay_ms) in wave_schedule {
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let _ = this.update_in(cx, |app, window, cx| {
                    app.controller.borrow_mut().run_startup_wave(wave);
                    if wave == StartupWave::Wave1EventsAndFonts {
                        let (fonts, app_data_dir) = {
                            let ctrl = app.controller.borrow();
                            (
                                ctrl.store.settings.custom_fonts.clone().unwrap_or_default(),
                                ctrl.store.runtime.paths.root().to_path_buf(),
                            )
                        };
                        if !fonts.is_empty() {
                            load_custom_fonts_into_gpui(&fonts, &app_data_dir, cx);
                        }
                    }
                    app.sync_all_views(window, cx);
                });
            });
            self._background_tasks.push(task);
        }

        // Hard 1000ms startup watchdog ensuring the shell is never stuck hydrating.
        let watchdog = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(STARTUP_MAX_DELAY_MS))
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                if app.controller.borrow_mut().store.startup.check_deadline() {
                    app.sync_shell_from_store(cx);
                    let _ = window;
                }
            });
        });
        self._background_tasks.push(watchdog);
    }

    fn start_event_and_autosave_loop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let loop_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(EVENT_POLL_INTERVAL_MS))
                    .await;
                let keep_going = this.update_in(cx, |app, window, cx| {
                    if app
                        .quick_note_hotkey
                        .as_ref()
                        .is_some_and(GlobalQuickNoteHotkey::take_triggered)
                    {
                        app.toggle_or_focus_quick_notes_companion(cx);
                    }
                    let now = Instant::now();
                    let mut changed = false;
                    let mut shell_only_changed = false;
                    let polled = app.controller.borrow_mut().store.poll_backend_events();
                    if polled > 0 {
                        changed = true;
                    }
                    if app.controller.borrow_mut().store.poll_file_cache(now) {
                        shell_only_changed = true;
                    }
                    let qn_open = is_quick_notes_window_open(cx);
                    if qn_open != app.quick_notes_open {
                        app.quick_notes_open = qn_open;
                        app.shell
                            .update(cx, |s, cx| s.set_quick_notes_open(qn_open, cx));
                    }
                    if let Some(save_res) = app.controller.borrow_mut().flush_autosave_if_due(now) {
                        if let Err(err) = save_res {
                            app.controller.borrow_mut().store.set_notice(
                                "Save needs attention",
                                err,
                                NoticeSeverity::Error,
                            );
                        }
                        changed = true;
                    }
                    if changed {
                        app.sync_all_views(window, cx);
                    } else if shell_only_changed {
                        app.sync_shell_from_store(cx);
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        });
        self._background_tasks.push(loop_task);
    }

    fn handle_window_should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let outcome = self
            .controller
            .borrow_mut()
            .try_prepare_close(Duration::from_millis(CLOSE_LEASE_TIMEOUT_MS));
        match outcome {
            ClosePreparationOutcome::ReadyToClose => true,
            ClosePreparationOutcome::BlockedByLeases(labels) => {
                let msg = format!(
                    "Please wait for in-progress operations to finish before closing: {}.",
                    labels.join(", ")
                );
                self.controller.borrow_mut().store.set_notice(
                    "Operation in progress",
                    msg,
                    NoticeSeverity::Warning,
                );
                self.sync_shell_from_store(cx);
                let _ = window;
                false
            }
            ClosePreparationOutcome::BlockedBySaveError(err) => {
                self.controller.borrow_mut().store.set_notice(
                    "Unsaved document changes",
                    err,
                    NoticeSeverity::Error,
                );
                self.sync_all_views(window, cx);
                false
            }
            ClosePreparationOutcome::BlockedByQuickNotes(err) => {
                self.controller.borrow_mut().store.set_notice(
                    "Quick Notes needs attention",
                    err,
                    NoticeSeverity::Warning,
                );
                self.sync_shell_from_store(cx);
                false
            }
        }
    }

    fn install_shell_callbacks(&mut self, cx: &mut Context<Self>) {
        let app_weak = cx.entity().downgrade();
        let make = || app_weak.clone();

        // All shell action callbacks can fire while `CollectivesShellView` is leased
        // (via `v.update(...)` or `cx.listener(...)`). Deferring through `win.defer`
        // runs `CollectivesApp` immediately after the shell lease releases, preventing
        // GPUI double-lease panics when `sync_shell_from_store` updates `self.shell`.
        let callbacks = ShellCallbacks {
            on_new_note: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.open_new_note_modal(win, cx));
                    });
                }))
            },
            on_quick_open: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.shell.update(cx, |s, cx| s.focus_file_search(win, cx));
                        });
                    });
                }))
            },
            on_content_search: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_content_search_modal(None, win, cx);
                        });
                    });
                }))
            },
            on_open_settings: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.toggle_settings_modal(win, cx));
                    });
                }))
            },
            on_open_quick_notes: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |_win, cx| {
                        let _ = w.update(cx, |this, cx| this.toggle_quick_notes_companion(cx));
                    });
                }))
            },
            on_new_collection: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.open_new_collection_modal(win, cx));
                    });
                }))
            },
            on_import_folder: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.start_import_folder_flow(win, cx));
                    });
                }))
            },
            on_import_zip: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.start_import_zip_flow(win, cx));
                    });
                }))
            },
            on_export_zip: {
                let w = make();
                Some(Rc::new(move |collection_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.start_export_zip_flow(&collection_id, win, cx);
                        });
                    });
                }))
            },
            on_delete_collection: {
                let w = make();
                Some(Rc::new(move |collection_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_delete_collection_modal(collection_id, win, cx);
                        });
                    });
                }))
            },
            on_rename_collection: {
                let w = make();
                Some(Rc::new(move |collection_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_rename_collection_modal(collection_id, win, cx);
                        });
                    });
                }))
            },
            on_relink_collection: {
                let w = make();
                Some(Rc::new(move |collection_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.relink_missing_collection(&collection_id, win, cx);
                        });
                    });
                }))
            },
            on_switch_collection: {
                let w = make();
                Some(Rc::new(move |collection_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let res = this
                                .controller
                                .borrow_mut()
                                .store
                                .open_collection(&collection_id);
                            match res {
                                Ok(true) => this.sync_all_views(win, cx),
                                Ok(false) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Unsaved changes",
                                        "Resolve or save the open note before switching collections.",
                                        NoticeSeverity::Warning,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                                Err(err) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Could not open collection",
                                        err,
                                        NoticeSeverity::Error,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                            }
                        });
                    });
                }))
            },
            on_close_collection: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let res = this.controller.borrow_mut().store.close_collection();
                            match res {
                                Ok(true) => {
                                    this.sync_all_views(win, cx);
                                    this.spawn_background_watch_clear(cx);
                                }
                                Ok(false) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Unsaved changes",
                                        "Resolve or save the open note before closing this collection.",
                                        NoticeSeverity::Warning,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                                Err(err) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Could not close collection",
                                        err,
                                        NoticeSeverity::Error,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                            }
                        });
                    });
                }))
            },
            on_open_file_path: {
                let w = make();
                Some(Rc::new(move |entry_id, _path, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let res = this
                                .controller
                                .borrow_mut()
                                .store
                                .select_entry(Some(entry_id));
                            match res {
                                Ok(true) => this.sync_all_views(win, cx),
                                Ok(false) => this.sync_shell_from_store(cx),
                                Err(err) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Could not open file",
                                        err,
                                        NoticeSeverity::Error,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                            }
                        });
                    });
                }))
            },
            on_close_tab: {
                let w = make();
                Some(Rc::new(move |tab: TabItem, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let res = this.controller.borrow_mut().store.close_tab(&tab.path);
                            match res {
                                Ok(_) => this.sync_all_views(win, cx),
                                Err(err) => {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Could not close tab",
                                        err,
                                        NoticeSeverity::Error,
                                    );
                                    this.sync_shell_from_store(cx);
                                }
                            }
                        });
                    });
                }))
            },
            on_navigate_back: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            if this
                                .controller
                                .borrow_mut()
                                .store
                                .navigate_history(HistoryDirection::Back)
                                .unwrap_or(false)
                            {
                                this.sync_all_views(win, cx);
                            }
                        });
                    });
                }))
            },
            on_navigate_forward: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            if this
                                .controller
                                .borrow_mut()
                                .store
                                .navigate_history(HistoryDirection::Forward)
                                .unwrap_or(false)
                            {
                                this.sync_all_views(win, cx);
                            }
                        });
                    });
                }))
            },
            on_save_document: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            if let Err(err) = this.controller.borrow_mut().save_active_document() {
                                this.controller.borrow_mut().store.set_notice(
                                    "Save failed",
                                    err,
                                    NoticeSeverity::Error,
                                );
                            }
                            this.sync_all_views(win, cx);
                        });
                    });
                }))
            },
            on_request_close_window: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let can_close = w
                            .update(cx, |this, cx| this.handle_window_should_close(win, cx))
                            .unwrap_or(true);
                        if can_close {
                            win.remove_window();
                        }
                    });
                }))
            },
            on_refresh_render: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.reload_active_document(win, cx));
                    });
                }))
            },
            on_format_document: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let res = this.editor.update(cx, |ed, cx| ed.format_document(win, cx));
                            if let Err(err) = res {
                                this.controller.borrow_mut().store.set_notice(
                                    "Format failed",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        });
                    });
                }))
            },
            on_jump_heading: {
                let w = make();
                Some(Rc::new(move |heading: OutlineHeading, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.editor.update(cx, |ed, cx| {
                                ed.smooth_scroll_to_line(heading.line, false, win, cx);
                            });
                        });
                    });
                }))
            },
            on_jump_search_match: {
                let w = make();
                Some(Rc::new(move |line, col_utf16, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.editor.update(cx, |ed, cx| {
                                ed.navigate_to_position(line, col_utf16, win, cx);
                            });
                        });
                    });
                }))
            },
            on_replace_document_content: {
                let w = make();
                Some(Rc::new(move |new_content, cursor_byte, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let can_edit = {
                                let ctrl = this.controller.borrow();
                                ctrl.store.document.open_file_path.is_some()
                                    && !ctrl.store.document.is_read_only
                            };
                            if !can_edit {
                                return;
                            }
                            this.editor.update(cx, |ed, cx| {
                                ed.apply_search_replace(
                                    new_content,
                                    cursor_byte..cursor_byte,
                                    win,
                                    cx,
                                );
                            });
                        });
                    });
                }))
            },
            on_open_backlink: {
                let w = make();
                Some(Rc::new(move |item: BacklinkItem, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            if this
                                .controller
                                .borrow_mut()
                                .store
                                .select_entry(Some(item.entry_id))
                                .unwrap_or(false)
                            {
                                this.sync_all_views(win, cx);
                                this.editor.update(cx, |ed, cx| {
                                    ed.navigate_to_position(item.line, 0, win, cx);
                                });
                            }
                        });
                    });
                }))
            },
            on_review_recovery: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.open_recovery_modal(win, cx));
                    });
                }))
            },
            on_review_move_prompt: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ =
                            w.update(cx, |this, cx| this.open_move_relink_prompt_modal(win, cx));
                    });
                }))
            },
            on_add_files: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.handle_add_files_via_rfd(win, cx));
                    });
                }))
            },
            on_add_folder: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| this.handle_add_folder_via_rfd(win, cx));
                    });
                }))
            },
            on_move_entry: {
                let w = make();
                Some(Rc::new(move |entry_id, label, is_group, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_move_entry_modal(entry_id, label, is_group, win, cx);
                        });
                    });
                }))
            },
            on_remove_entry: {
                let w = make();
                Some(Rc::new(move |entry_id, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_remove_entry_modal(entry_id, win, cx);
                        });
                    });
                }))
            },
            on_rename_file: {
                let w = make();
                Some(Rc::new(move |entry_id, path, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_rename_file_modal(entry_id, path, win, cx);
                        });
                    });
                }))
            },
            on_delete_file: {
                let w = make();
                Some(Rc::new(move |entry_id, path, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_delete_file_modal(entry_id, path, win, cx);
                        });
                    });
                }))
            },
            on_delete_group: {
                let w = make();
                Some(Rc::new(move |group_id, group_name, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_delete_group_modal(group_id, group_name, win, cx);
                        });
                    });
                }))
            },
            on_relink_entry: {
                let w = make();
                Some(Rc::new(move |entry_id, is_dir, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.handle_relink_entry_via_rfd(&entry_id, is_dir, win, cx);
                        });
                    });
                }))
            },
            on_toggle_folder_ref: {
                let w = make();
                Some(Rc::new(move |entry_id, _path, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |_win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.controller.borrow_mut().store.toggle_expand(&entry_id);
                            this.sync_shell_from_store(cx);
                        });
                    });
                }))
            },
            on_retry_folder_ref_child: {
                let w = make();
                Some(Rc::new(move |_fr_id, child_path, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let _ = this
                                .controller
                                .borrow_mut()
                                .store
                                .select_entry(Some(child_path));
                            this.sync_all_views(win, cx);
                        });
                    });
                }))
            },
            on_collections_mutated: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            let _ = ctrl.store.collections.load_collections(&services);
                            ctrl.store.navigation.invalidate_link_cache();
                            drop(ctrl);
                            this.sync_all_views(win, cx);
                        });
                    });
                }))
            },
            on_toggle_sidebar: {
                let w = make();
                Some(Rc::new(move |open, win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |_win, cx| {
                        let _ = w.update(cx, |this, _cx| {
                            this.controller.borrow_mut().store.is_sidebar_open = open;
                        });
                    });
                }))
            },
            on_dismiss_notice: {
                let w = make();
                Some(Rc::new(move |win, cx| {
                    let w = w.clone();
                    win.defer(cx, move |_win, cx| {
                        let _ = w.update(cx, |this, _cx| {
                            this.controller.borrow_mut().store.clear_notice();
                        });
                    });
                }))
            },
            render_editor_slot: {
                let w = make();
                Some(Rc::new(move |_win, cx| {
                    w.upgrade()
                        .map(|entity| entity.read(cx).render_editor_slot_content(w.clone(), cx))
                        .unwrap_or_else(|| div().into_any_element())
                }))
            },
        };

        self.shell
            .update(cx, |shell, _| shell.set_callbacks(callbacks));
    }

    fn render_editor_slot_content(
        &self,
        app_weak: gpui_kit::WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let ctrl = self.controller.borrow();
        let save_notice = ctrl.store.document.save_notice.clone();
        let conflict_kind = ctrl.store.document.conflict_kind;
        let doc_error = ctrl.store.document.error.clone();
        let is_saving = ctrl.store.document.is_saving;
        let show_conflict_banner = conflict_kind.is_some() || doc_error.is_some();
        drop(ctrl);

        if save_notice.is_none() && !show_conflict_banner {
            return self.editor.clone().into_any_element();
        }

        let mut container = div().size_full().flex().flex_col().min_h_0();

        if let Some(notice_msg) = save_notice {
            let ctrl_dismiss = self.controller.clone();
            let shell = self.shell.clone();
            container = container.child(div().px_4().pt_2().child(render_save_notice_banner(
                notice_msg,
                move |win, cx| {
                    let ctrl = ctrl_dismiss.clone();
                    let shell = shell.clone();
                    win.defer(cx, move |_win, cx| {
                        ctrl.borrow_mut().store.document.dismiss_save_notice();
                        shell.update(cx, |s, cx| {
                            let c = ctrl.borrow();
                            s.sync_from_store(&c.store, c.theme_tokens.clone(), cx);
                        });
                    });
                },
                cx,
            )));
        }

        if show_conflict_banner {
            let is_file_conflict = conflict_kind == Some(DocumentConflictKind::File);
            let ctrl_retry = self.controller.clone();
            let ctrl_copy = self.controller.clone();
            let app_weak_compare = app_weak;
            let ctrl_keep = self.controller.clone();
            let ctrl_reload = self.controller.clone();
            let editor_reload = self.editor.clone();
            let shell_retry = self.shell.clone();
            let shell_copy = self.shell.clone();
            let shell_keep = self.shell.clone();
            let shell_reload = self.shell.clone();

            container = container.child(div().px_4().pt_2().child(render_editor_conflict_banner(
                is_file_conflict,
                doc_error.as_deref(),
                is_saving,
                move |win, cx| {
                    let ctrl = ctrl_retry.clone();
                    let shell = shell_retry.clone();
                    win.defer(cx, move |_win, cx| {
                        let _ = ctrl.borrow_mut().save_active_document();
                        let c = ctrl.borrow();
                        shell.update(cx, |s, cx| {
                            s.sync_from_store(&c.store, c.theme_tokens.clone(), cx);
                        });
                    });
                },
                move |win, cx| {
                    let ctrl = ctrl_copy.clone();
                    let shell = shell_copy.clone();
                    win.defer(cx, move |_win, cx| {
                        let default_name = ctrl
                            .borrow()
                            .store
                            .document
                            .current_file_name()
                            .map(|n| format!("{n}-copy.md"))
                            .unwrap_or_else(|| "note-copy.md".into());
                        if let Some(dest) = NativeDialogs::save_document_dialog(
                            "Save a copy of your draft",
                            &default_name,
                        ) {
                            let dest_str = path_to_string(&dest);
                            if let Err(err) = ctrl.borrow_mut().save_conflict_draft_copy(&dest_str)
                            {
                                ctrl.borrow_mut().store.set_notice(
                                    "Could not save copy",
                                    err,
                                    NoticeSeverity::Error,
                                );
                            }
                            let c = ctrl.borrow();
                            shell.update(cx, |s, cx| {
                                s.sync_from_store(&c.store, c.theme_tokens.clone(), cx);
                            });
                        }
                    });
                },
                move |win, cx| {
                    // DEC-006: open explicit Draft vs. Disk comparison modal instead of overwriting disk directly.
                    let w = app_weak_compare.clone();
                    win.defer(cx, move |win, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_conflict_compare_modal(win, cx);
                        });
                    });
                },
                move |win, cx| {
                    let ctrl = ctrl_keep.clone();
                    let shell = shell_keep.clone();
                    win.defer(cx, move |_win, cx| {
                        ctrl.borrow_mut().store.document.keep_editing();
                        let c = ctrl.borrow();
                        shell.update(cx, |s, cx| {
                            s.sync_from_store(&c.store, c.theme_tokens.clone(), cx);
                        });
                    });
                },
                move |win, cx| {
                    let ctrl = ctrl_reload.clone();
                    let editor = editor_reload.clone();
                    let shell = shell_reload.clone();
                    win.defer(cx, move |win, cx| {
                        if let Ok(true) = ctrl.borrow_mut().reload_external_conflict() {
                            let (sk, path, kind, content, ro) = {
                                let c = ctrl.borrow();
                                (
                                    c.store.document.session_key(),
                                    c.store.document.open_file_path.clone(),
                                    c.store
                                        .document
                                        .file_kind
                                        .unwrap_or(DocumentFileKind::Markdown),
                                    c.store.document.current_content.clone(),
                                    c.store.document.is_read_only,
                                )
                            };
                            editor.update(cx, |ed, cx| {
                                ed.open_document(sk, path, kind, content, ro, win, cx);
                            });
                        }
                        let c = ctrl.borrow();
                        shell.update(cx, |s, cx| {
                            s.sync_from_store(&c.store, c.theme_tokens.clone(), cx);
                        });
                    });
                },
                cx,
            )));
        }

        container
            .child(div().flex_1().min_h_0().w_full().child(self.editor.clone()))
            .into_any_element()
    }

    fn sync_shell_from_store(&mut self, cx: &mut Context<Self>) {
        let ctrl = self.controller.borrow();
        let tokens = ctrl.theme_tokens.clone();
        let qn_open = self.quick_notes_open;
        self.shell.update(cx, |shell, cx| {
            shell.sync_from_store(&ctrl.store, tokens, cx);
            shell.set_quick_notes_open(qn_open, cx);
        });
        cx.notify();
    }

    /// Reload active file from disk if clean, refresh rendered blocks/preview, and drain backend events (`Ctrl+R`).
    fn reload_active_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let should_reload_disk = {
            let ctrl = self.controller.borrow();
            ctrl.store.document.open_file_path.is_some()
                && !ctrl.store.document.is_dirty
                && ctrl.store.document.conflict_kind.is_none()
        };
        if should_reload_disk
            && let Err(err) = self.controller.borrow_mut().reload_external_conflict()
        {
            self.controller.borrow_mut().store.set_notice(
                "Reload failed",
                err,
                NoticeSeverity::Warning,
            );
        }
        let _ = self.controller.borrow_mut().store.poll_backend_events();
        self.sync_all_views(window, cx);
        self.editor.update(cx, |ed, cx| ed.refresh_render(cx));
    }

    fn sync_all_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_shell_from_store(cx);
        self.sync_editor_from_store(window, cx);
    }

    fn sync_editor_from_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (
            session_key,
            path,
            file_kind,
            content,
            read_only,
            mode,
            tokens,
            templates,
            link_map,
            collection_paths,
            fallback_attachment_dir,
        ) = {
            let mut ctrl = self.controller.borrow_mut();
            let sk = ctrl.store.document.session_key();
            let path = ctrl.store.document.open_file_path.clone();
            let kind = ctrl
                .store
                .document
                .file_kind
                .unwrap_or(DocumentFileKind::Markdown);
            let content = ctrl.store.document.current_content.clone();
            let ro = ctrl.store.document.is_read_only;
            let mode = ctrl.store.document.mode;
            let tokens = ctrl.theme_tokens.clone();
            let templates = ctrl.list_custom_templates_for_editor();
            let link_map = if path.is_some() && kind == DocumentFileKind::Markdown {
                ctrl.build_wikilink_status_map()
            } else {
                HashMap::new()
            };
            let collection_paths = ctrl.active_collection_file_paths();
            let fallback_attachment_dir = ctrl.active_collection_fallback_attachment_dir();
            (
                sk,
                path,
                kind,
                content,
                ro,
                mode,
                tokens,
                templates,
                link_map,
                collection_paths,
                fallback_attachment_dir,
            )
        };

        let session_changed = self.synced_session_key != session_key;
        let content_changed = self.synced_content != content;
        let wikilinks_changed = self.synced_wikilink_statuses.as_ref() != Some(&link_map);
        self.synced_session_key = session_key.clone();
        self.synced_content = content.clone();
        let next_resolver = if wikilinks_changed {
            self.synced_wikilink_statuses = Some(link_map.clone());
            Some(Arc::new(move |name: &str| {
                link_map
                    .get(&name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(WikiLinkStatus::Missing)
            })
                as Arc<dyn Fn(&str) -> WikiLinkStatus + Send + Sync>)
        } else {
            None
        };

        self.editor.update(cx, |ed, cx| {
            ed.set_theme_tokens(tokens, cx);
            ed.set_custom_templates(templates, cx);
            ed.set_collection_media_context(collection_paths, fallback_attachment_dir, cx);
            if let Some(resolver) = next_resolver {
                ed.set_wikilink_status_resolver(resolver, cx);
            }
            if session_changed {
                ed.open_document(session_key, path, file_kind, content, read_only, window, cx);
                if ed.mode() != mode {
                    ed.set_mode(mode, window, cx);
                }
            } else if content_changed {
                ed.update_document_content_preserving_scroll(content, window, cx);
                if ed.mode() != mode {
                    ed.set_mode(mode, window, cx);
                }
            }
        });
    }

    fn handle_editor_event(
        &mut self,
        event: EditorViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorViewEvent::ContentChanged {
                session_key,
                content,
            } => {
                self.synced_content = content.clone();
                let before = {
                    let ctrl = self.controller.borrow();
                    (
                        ctrl.store.document.is_dirty,
                        ctrl.store.document.is_saving,
                        ctrl.store.document.conflict_kind,
                        ctrl.store.navigation.active_outline.clone(),
                    )
                };
                if self.controller.borrow_mut().on_editor_content_changed(
                    &session_key,
                    content.clone(),
                    Instant::now(),
                ) {
                    self.shell.update(cx, |s, cx| {
                        s.set_active_document_content(content, cx);
                    });
                    let changed = {
                        let ctrl = self.controller.borrow();
                        let after = (
                            ctrl.store.document.is_dirty,
                            ctrl.store.document.is_saving,
                            ctrl.store.document.conflict_kind,
                            &ctrl.store.navigation.active_outline,
                        );
                        before.0 != after.0
                            || before.1 != after.1
                            || before.2 != after.2
                            || &before.3 != after.3
                    };
                    if changed {
                        self.sync_shell_from_store(cx);
                    }
                }
            }
            EditorViewEvent::ModeChanged { mode } => {
                self.controller.borrow_mut().store.document.set_mode(mode);
                self.sync_shell_from_store(cx);
            }
            EditorViewEvent::SaveRequested => {
                if let Err(err) = self.controller.borrow_mut().save_active_document() {
                    self.controller.borrow_mut().store.set_notice(
                        "Save failed",
                        err,
                        NoticeSeverity::Error,
                    );
                }
                self.sync_shell_from_store(cx);
            }
            EditorViewEvent::WikiLinkClicked { token } => {
                let resolution = self.controller.borrow_mut().resolve_wikilink_action(&token);
                match resolution {
                    Ok(WikiLinkAction::OpenUnique { target_line, .. }) => {
                        self.sync_all_views(window, cx);
                        if let Some(line) = target_line {
                            self.editor.update(cx, |ed, cx| {
                                ed.navigate_to_position(line, 0, window, cx);
                            });
                        }
                    }
                    Ok(WikiLinkAction::ChooseAmbiguous {
                        note_name,
                        fragment,
                        candidates,
                    }) => {
                        self.open_note_link_candidates_modal(
                            note_name, fragment, candidates, window, cx,
                        );
                    }
                    Ok(WikiLinkAction::Missing { note_name }) => {
                        self.open_missing_wikilink_modal(note_name, window, cx);
                    }
                    Err(err) => {
                        self.controller.borrow_mut().store.set_notice(
                            "Could not resolve note link",
                            err,
                            NoticeSeverity::Warning,
                        );
                        self.sync_shell_from_store(cx);
                    }
                }
            }
            EditorViewEvent::SearchInNotesRequested { query } => {
                self.open_content_search_modal(Some(query), window, cx);
            }
            EditorViewEvent::SaveSelectionAsTemplateRequested { content } => {
                self.open_save_selection_template_modal(content, window, cx);
            }
            EditorViewEvent::EditChartRequested {
                session_key,
                yaml_range,
                yaml,
                ..
            } => {
                self.pending_chart_edit = Some(PendingChartEdit {
                    session_key,
                    yaml_range,
                });
                self.open_chart_editor_modal(yaml, window, cx);
            }
            EditorViewEvent::MediaFilesPasted { paths } => {
                let res = self
                    .controller
                    .borrow_mut()
                    .register_pasted_media_in_active_collection(&paths);
                if let Err(err) = res {
                    self.controller.borrow_mut().store.set_notice(
                        "Media paste",
                        err,
                        NoticeSeverity::Warning,
                    );
                }
                let (collection_paths, fallback_dir) = {
                    let ctrl = self.controller.borrow();
                    (
                        ctrl.active_collection_file_paths(),
                        ctrl.active_collection_fallback_attachment_dir(),
                    )
                };
                self.editor.update(cx, |ed, cx| {
                    ed.set_collection_media_context(collection_paths, fallback_dir, cx);
                });
                self.sync_shell_from_store(cx);
            }
            EditorViewEvent::OpenMediaPathRequested { path } => {
                let open_res = self
                    .controller
                    .borrow_mut()
                    .open_media_path_in_active_collection(&path);
                match open_res {
                    Ok(true) => {
                        self.sync_all_views(window, cx);
                    }
                    Ok(false) => {
                        self.controller.borrow_mut().store.set_notice(
                            "Media",
                            format!("Could not open media file: {path}"),
                            NoticeSeverity::Warning,
                        );
                        self.sync_shell_from_store(cx);
                    }
                    Err(err) => {
                        self.controller.borrow_mut().store.set_notice(
                            "Media",
                            err,
                            NoticeSeverity::Error,
                        );
                        self.sync_shell_from_store(cx);
                    }
                }
            }
            EditorViewEvent::Notice { message } => {
                self.controller.borrow_mut().store.set_notice(
                    "Editor",
                    message,
                    NoticeSeverity::Info,
                );
                self.sync_shell_from_store(cx);
            }
        }
    }

    // --- Modal Stack Helpers ---

    fn present_modal(
        &mut self,
        kind: ModalKind,
        max_width: f32,
        content_builder: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) {
        self.present_modal_with_placement(
            ModalPlacement::Centered,
            kind,
            max_width,
            content_builder,
            cx,
        );
    }

    fn present_modal_with_placement(
        &mut self,
        placement: ModalPlacement,
        kind: ModalKind,
        max_width: f32,
        content_builder: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) {
        let is_settings = kind == ModalKind::Settings;
        self.controller.borrow_mut().store.set_modal(kind);
        self.modal_stack.acquire(Some(self.focus_handle.clone()));
        self.shell.update(cx, |s, cx| {
            s.set_modal_open(true);
            s.set_settings_open(is_settings, cx);
        });
        let app_weak = cx.entity().downgrade();
        let layer = cx.new(|cx| {
            ModalLayerView::with_placement(
                placement,
                false,
                max_width,
                move |window, cx| {
                    let w = app_weak.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = w.update(cx, |this, cx| this.dismiss_modal(window, cx));
                    });
                },
                content_builder,
                cx,
            )
        });
        self.modal_layer = Some(layer);
        cx.notify();
    }

    /// Explicit side-by-side Draft vs. Disk comparison modal (`DEC-006`).
    fn open_conflict_compare_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let (path, draft_content, disk_result) = {
            let ctrl = self.controller.borrow();
            let path = ctrl
                .store
                .document
                .open_file_path
                .clone()
                .unwrap_or_default();
            let draft = ctrl.store.document.current_content.clone();
            let disk = if path.is_empty() {
                Err("No active file path.".to_string())
            } else {
                services::read_file(&ctrl.store.runtime.services, path.clone())
                    .map(|f| f.content)
                    .map_err(|e| format!("{}: {}", e.code, e.message))
            };
            (path, draft, disk)
        };
        let disk_text =
            disk_result.unwrap_or_else(|err| format!("(Could not read disk file: {err})"));
        let app_overwrite = cx.entity().downgrade();
        let app_reload = cx.entity().downgrade();
        let app_save_copy = cx.entity().downgrade();
        let app_cancel = cx.entity().downgrade();

        self.present_modal(
            ModalKind::Confirm,
            1080.0,
            move |_, cx| {
                let theme = cx.theme().clone();
                let app_ow = app_overwrite.clone();
                let app_rl = app_reload.clone();
                let app_sc = app_save_copy.clone();
                let app_cn = app_cancel.clone();
                div()
                    .w_full()
                    .p_5()
                    .rounded_xl()
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Compare versions"),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                SharedString::from(format!(
                                    "Review your draft against the version on disk: {path}"
                                )),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .h(px(380.0))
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
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Your draft"),
                                    )
                                    .child(
                                        div()
                                            .id("compare-draft-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .p_3()
                                            .rounded_md()
                                            .bg(theme.secondary)
                                            .border_1()
                                            .border_color(theme.border)
                                            .font_family(theme.mono_font_family.clone())
                                            .text_xs()
                                            .child(SharedString::from(draft_content.clone())),
                                    ),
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
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child("Disk version"),
                                    )
                                    .child(
                                        div()
                                            .id("compare-disk-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .p_3()
                                            .rounded_md()
                                            .bg(theme.secondary)
                                            .border_1()
                                            .border_color(theme.border)
                                            .font_family(theme.mono_font_family.clone())
                                            .text_xs()
                                            .child(SharedString::from(disk_text.clone())),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("cmp-cancel").ghost().label("Cancel").on_click(
                                move |_, win, cx| {
                                    let w = app_cn.clone();
                                    win.defer(cx, move |win, cx| {
                                        let _ = w.update(cx, |this, cx| {
                                            this.dismiss_modal(win, cx);
                                        });
                                    });
                                },
                            ))
                            .child(
                                Button::new("cmp-save-copy")
                                    .outline()
                                    .label("Save a copy")
                                    .on_click(move |_, win, cx| {
                                        let w = app_sc.clone();
                                        win.defer(cx, move |win, cx| {
                                            let _ = w.update(cx, |this, cx| {
                                                let default_name = this
                                                    .controller
                                                    .borrow()
                                                    .store
                                                    .document
                                                    .current_file_name()
                                                    .map(|n| format!("{n}-copy.md"))
                                                    .unwrap_or_else(|| "note-copy.md".into());
                                                if let Some(dest) =
                                                    NativeDialogs::save_document_dialog(
                                                        "Save a copy of your draft",
                                                        &default_name,
                                                    )
                                                {
                                                    let dest_str = path_to_string(&dest);
                                                    let _ = this
                                                        .controller
                                                        .borrow_mut()
                                                        .save_conflict_draft_copy(&dest_str);
                                                    this.sync_shell_from_store(cx);
                                                }
                                                let _ = win;
                                            });
                                        });
                                    }),
                            )
                            .child(
                                Button::new("cmp-reload-disk")
                                    .outline()
                                    .label("Reload disk version")
                                    .on_click(move |_, win, cx| {
                                        let w = app_rl.clone();
                                        win.defer(cx, move |win, cx| {
                                            let _ = w.update(cx, |this, cx| {
                                                let _ = this
                                                    .controller
                                                    .borrow_mut()
                                                    .reload_external_conflict();
                                                this.dismiss_modal(win, cx);
                                                this.sync_all_views(win, cx);
                                            });
                                        });
                                    }),
                            )
                            .child(
                                Button::new("cmp-keep-draft")
                                    .primary()
                                    .label("Keep my draft (overwrite disk)")
                                    .on_click(move |_, win, cx| {
                                        let w = app_ow.clone();
                                        win.defer(cx, move |win, cx| {
                                            let _ = w.update(cx, |this, cx| {
                                                if let Err(err) = this
                                                    .controller
                                                    .borrow_mut()
                                                    .overwrite_external_conflict()
                                                {
                                                    this.controller.borrow_mut().store.set_notice(
                                                        "Overwrite conflict",
                                                        err,
                                                        NoticeSeverity::Error,
                                                    );
                                                }
                                                this.dismiss_modal(win, cx);
                                                this.sync_all_views(win, cx);
                                            });
                                        });
                                    }),
                            ),
                    )
                    .into_any_element()
            },
            cx,
        );
    }

    fn dismiss_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal_layer = None;
        self.pending_chart_edit = None;
        self.controller.borrow_mut().store.close_modal();
        let restored = self.modal_stack.release();
        self.shell.update(cx, |s, cx| {
            s.set_modal_open(self.modal_stack.is_root_inert());
            s.set_settings_open(false, cx);
        });
        if let Some(handle) = restored {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn toggle_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = should_close_settings_on_toggle(
            &self.controller.borrow().store.active_modal,
            self.modal_layer.is_some(),
        );
        if is_open {
            self.dismiss_modal(window, cx);
            self.sync_all_views(window, cx);
        } else {
            self.open_settings_modal(window, cx);
        }
    }

    // --- Specific Dialog Launchers ---

    fn open_content_search_modal(
        &mut self,
        initial_query: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(col_id) = self
            .controller
            .borrow()
            .store
            .collections
            .active_collection_id
            .clone()
        else {
            return;
        };
        let services = self.controller.borrow().store.runtime.services.clone();
        let ctrl_open = self.controller.clone();
        let pending_jump: Rc<RefCell<Option<(usize, usize)>>> = Rc::new(RefCell::new(None));
        let pending_jump_close = pending_jump.clone();
        let app_weak_close = cx.entity().downgrade();

        let dialog = cx.new(|cx| {
            ContentSearchDialog::new(
                initial_query,
                move |query, offset, limit| {
                    let page = services::search_note_content(
                        &services,
                        col_id.clone(),
                        query.to_string(),
                        offset,
                        limit,
                    )?;
                    Ok(ContentSearchPage {
                        results: page
                            .results
                            .into_iter()
                            .map(|r| ContentSearchMatch {
                                display_name: r.display_name,
                                entry_id: r.entry_id,
                                path: r.path,
                                snippet: r.snippet,
                                line_number: r.line_number,
                                column_utf16: r.column_utf16,
                                match_start_utf16: r.match_start_utf16,
                                match_end_utf16: r.match_end_utf16,
                            })
                            .collect(),
                        offset: page.offset,
                        total: page.total,
                        has_more: page.has_more,
                        truncated: page.truncated,
                        scanned_files: page.scanned_files,
                        skipped_files: page.skipped_files,
                    })
                },
                move |hit| {
                    *pending_jump.borrow_mut() = Some((hit.line_number, hit.column_utf16));
                    let mut ctrl = ctrl_open.borrow_mut();
                    let target = ctrl
                        .store
                        .collections
                        .active_collection()
                        .and_then(|c| find_entry_by_id(&c.entries, &hit.entry_id))
                        .map(|_| hit.entry_id.clone())
                        .unwrap_or_else(|| hit.path.clone());
                    ctrl.store.select_entry(Some(target))
                },
                move |window, cx| {
                    let jump = pending_jump_close.borrow_mut().take();
                    let _ = app_weak_close.update(cx, |this, cx| {
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                        if let Some((line, col)) = jump {
                            this.editor.update(cx, |ed, cx| {
                                ed.navigate_to_position(line, col, window, cx);
                            });
                        }
                    });
                },
                window,
                cx,
            )
        });

        self.present_modal(
            ModalKind::ContentSearch,
            820.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_new_note_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "New Note",
                Some("Enter a name for the new Markdown note.".into()),
                SimpleDialogMode::Input,
                None,
                Some("Untitled".into()),
                "Create",
                "Cancel",
                move |value, window, cx| {
                    let Some(name) = value.filter(|s| !s.is_empty()) else {
                        return;
                    };
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = this
                            .controller
                            .borrow_mut()
                            .create_note_in_active_collection(&name, None, "");
                        match res {
                            Ok(_) => {
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not create note",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::NewNote,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_missing_wikilink_modal(
        &mut self,
        note_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let name_for_create = note_name.clone();
        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "Note not found",
                Some(format!(
                    "No note named “{note_name}” exists in this collection. Would you like to create it?"
                )),
                SimpleDialogMode::Confirm,
                None,
                None,
                "Create note",
                "Cancel",
                move |_, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        let initial = format!("# {name_for_create}\n\n");
                        let res = this
                            .controller
                            .borrow_mut()
                            .create_note_in_active_collection(&name_for_create, None, &initial);
                        match res {
                            Ok(_) => {
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not create note",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::MissingWikiLink,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_note_link_candidates_modal(
        &mut self,
        note_name: String,
        fragment: Option<WikiLinkFragment>,
        candidates: Vec<NoteLinkCandidate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items: Vec<NoteLinkCandidateItem> = candidates
            .iter()
            .map(|c| NoteLinkCandidateItem {
                entry_id: c.entry_id.clone(),
                display_name: c.display_name.clone(),
                path: c.path.clone(),
                entry_type: c.entry_type.clone(),
            })
            .collect();
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|_| {
            NoteLinkCandidatesDialog::new(
                note_name,
                items,
                move |chosen, window, cx| {
                    let matched = candidates
                        .iter()
                        .find(|c| c.entry_id == chosen.entry_id && c.path == chosen.path)
                        .cloned();
                    let _ = app_weak.update(cx, |this, cx| {
                        if let Some(cand) = matched {
                            let res = this
                                .controller
                                .borrow_mut()
                                .open_wikilink_candidate(&cand, fragment.as_ref());
                            if let Ok(line) = res {
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                                if let Some(ln) = line {
                                    this.editor.update(cx, |ed, cx| {
                                        ed.navigate_to_position(ln, 0, window, cx);
                                    });
                                }
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
            )
        });
        let _ = window;
        self.present_modal(
            ModalKind::NoteLinkCandidates,
            540.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_new_collection_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "New Collection",
                Some("Choose a name for the new collection.".into()),
                SimpleDialogMode::Input,
                None,
                Some("My Collection".into()),
                "Create",
                "Cancel",
                move |value, window, cx| {
                    let Some(name) = value.filter(|s| !s.is_empty()) else {
                        return;
                    };
                    let _ = app_weak.update(cx, |this, cx| {
                        let created = {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            ctrl.store.collections.create_collection(&services, &name)
                        };
                        match created {
                            Ok(col) => {
                                let _ = this.controller.borrow_mut().store.open_collection(&col.id);
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not create collection",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::NewCollection,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_rename_collection_modal(
        &mut self,
        collection_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_name = self
            .controller
            .borrow()
            .store
            .collections
            .get_collection(&collection_id)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "Rename Collection",
                None,
                SimpleDialogMode::Input,
                Some(current_name),
                Some("Collection name".into()),
                "Rename",
                "Cancel",
                move |value, window, cx| {
                    let Some(new_name) = value.filter(|s| !s.is_empty()) else {
                        return;
                    };
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            ctrl.store.collections.rename_collection(
                                &services,
                                &collection_id,
                                &new_name,
                            )
                        };
                        match res {
                            Ok(()) => {
                                this.dismiss_modal(window, cx);
                                this.sync_shell_from_store(cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not rename collection",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn spawn_background_watch_clear(&self, cx: &mut Context<Self>) {
        let (services, watch) = {
            let ctrl = self.controller.borrow();
            (
                ctrl.store.runtime.services.clone(),
                ctrl.store.runtime.watch_state.clone(),
            )
        };
        cx.background_executor()
            .spawn(async move {
                let _ = services::clear_watches(&services, &watch);
            })
            .detach();
    }

    fn spawn_background_watch_sync(&self, cx: &mut Context<Self>) {
        let (services, watch, payload) = {
            let ctrl = self.controller.borrow();
            let expanded = ctrl.store.expanded_nodes.clone();
            (
                ctrl.store.runtime.services.clone(),
                ctrl.store.runtime.watch_state.clone(),
                ctrl.store.collections.active_watch_sync_payload(&expanded),
            )
        };
        if let Some((col_id, specs, _sig)) = payload {
            cx.background_executor()
                .spawn(async move {
                    let _ = services::sync_collection_watches(&services, &watch, col_id, specs);
                })
                .detach();
        }
    }

    fn open_delete_collection_modal(
        &mut self,
        collection_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .controller
            .borrow()
            .store
            .collections
            .get_collection(&collection_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "this collection".into());
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            let mut v = SimpleDialogView::new(
                "Delete Collection",
                Some(format!(
                    "Delete “{name}” from Collectives? Your Markdown files on disk will NOT be deleted."
                )),
                SimpleDialogMode::Confirm,
                None,
                None,
                "Delete",
                "Cancel",
                move |_, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            let ui = ctrl.store.runtime.ui_state_store.clone();
                            ctrl.store
                                .collections
                                .delete_collection_deferred_watch(&services, &ui, &collection_id)
                        };
                        match res {
                            Ok(needs_clear_watches) => {
                                let (services, ui) = {
                                    let ctrl = this.controller.borrow();
                                    (
                                        ctrl.store.runtime.services.clone(),
                                        ctrl.store.runtime.ui_state_store.clone(),
                                    )
                                };
                                let _ = this
                                    .controller
                                    .borrow_mut()
                                    .store
                                    .document
                                    .close_file(&services, &ui, true);
                                if needs_clear_watches
                                    || this.controller.borrow().store.file_cache.collection_id()
                                        == Some(collection_id.as_str())
                                {
                                    this.controller
                                        .borrow_mut()
                                        .store
                                        .file_cache
                                        .release_collection();
                                }
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                                if needs_clear_watches {
                                    this.spawn_background_watch_clear(cx);
                                }
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not delete collection",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            );
            v.destructive = true;
            v
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn start_import_folder_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = NativeDialogs::pick_directory("Select Folder to Import") else {
            return;
        };
        let default_name = folder
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Collection")
            .to_string();
        let folder_str = path_to_string(&folder);
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();

        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "Import Folder as Collection",
                Some(format!("Folder: {folder_str}")),
                SimpleDialogMode::Input,
                Some(default_name),
                Some("Collection name".into()),
                "Import",
                "Cancel",
                move |value, window, cx| {
                    let Some(name) = value.filter(|s| !s.is_empty()) else {
                        return;
                    };
                    let _ = app_weak.update(cx, |this, cx| {
                        let imported = {
                            let mut ctrl = this.controller.borrow_mut();
                            let _lease = ctrl.store.leases.acquire("archive");
                            let services = ctrl.store.runtime.services.clone();
                            ctrl.store
                                .collections
                                .import_folder(&services, &folder_str, &name)
                        };
                        match imported {
                            Ok(col) => {
                                let _ = this.controller.borrow_mut().store.open_collection(&col.id);
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not import folder",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::ImportFolderName,
            480.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn start_import_zip_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(zip_file) = NativeDialogs::pick_zip_file("Select Collection ZIP Archive") else {
            return;
        };
        let Some(dest_dir) =
            NativeDialogs::pick_directory("Select Destination Folder for Extracted Notes")
        else {
            return;
        };
        let zip_str = path_to_string(&zip_file);
        let dest_str = path_to_string(&dest_dir);

        let conflicts_res = {
            let ctrl = self.controller.borrow();
            ctrl.store.collections.check_zip_conflicts(
                &ctrl.store.runtime.services,
                &zip_str,
                &dest_str,
            )
        };
        match conflicts_res {
            Ok(conflicts) if conflicts.is_empty() => {
                if let Err(err) = self.controller.borrow_mut().import_collection_zip(
                    &zip_str,
                    &dest_str,
                    HashMap::new(),
                ) {
                    self.controller.borrow_mut().store.set_notice(
                        "ZIP import failed",
                        err,
                        NoticeSeverity::Error,
                    );
                }
                self.sync_all_views(window, cx);
            }
            Ok(conflicts) => {
                let items: Vec<ZipConflictItem> = conflicts
                    .into_iter()
                    .map(|c| ZipConflictItem {
                        conflict_id: c.conflict_id,
                        entry_id: c.entry_id,
                        display_name: c.display_name,
                        target_path: c.target_path,
                        origin_members: c.origin_members,
                        allowed_resolutions: c
                            .allowed_resolutions
                            .into_iter()
                            .filter_map(|r| match r.as_str() {
                                "overwrite" => Some(ZipResolution::Overwrite),
                                "rename" => Some(ZipResolution::Rename),
                                "skip" => Some(ZipResolution::Skip),
                                _ => None,
                            })
                            .collect(),
                        kind: c.kind,
                    })
                    .collect();

                let app_weak = cx.entity().downgrade();
                let app_weak_close = cx.entity().downgrade();
                let dialog = cx.new(|_| {
                    ZipConflictDialog::new(
                        items,
                        move |resolutions, window, cx| {
                            let _ = app_weak.update(cx, |this, cx| {
                                let res = this.controller.borrow_mut().import_collection_zip(
                                    &zip_str,
                                    &dest_str,
                                    resolutions,
                                );
                                match res {
                                    Ok(_) => {
                                        this.dismiss_modal(window, cx);
                                        this.sync_all_views(window, cx);
                                    }
                                    Err(err) => {
                                        this.controller.borrow_mut().store.set_notice(
                                            "ZIP import failed",
                                            err,
                                            NoticeSeverity::Error,
                                        );
                                        this.sync_shell_from_store(cx);
                                    }
                                }
                            });
                        },
                        move |window, cx| {
                            let _ = app_weak_close
                                .update(cx, |this, cx| this.dismiss_modal(window, cx));
                        },
                    )
                });
                self.present_modal(
                    ModalKind::ZipConflicts,
                    680.0,
                    move |_, _| dialog.clone().into_any_element(),
                    cx,
                );
            }
            Err(err) => {
                self.controller.borrow_mut().store.set_notice(
                    "Could not inspect ZIP archive",
                    err,
                    NoticeSeverity::Error,
                );
                self.sync_shell_from_store(cx);
            }
        }
    }

    fn start_export_zip_flow(
        &mut self,
        collection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dest) = NativeDialogs::save_zip_dialog("Export Collection as ZIP") else {
            return;
        };
        let dest_str = path_to_string(&dest);
        if let Err(err) = self
            .controller
            .borrow_mut()
            .export_collection_zip(collection_id, &dest_str)
        {
            self.controller.borrow_mut().store.set_notice(
                "ZIP export failed",
                err,
                NoticeSeverity::Error,
            );
        }
        self.sync_all_views(window, cx);
    }

    fn relink_missing_collection(
        &mut self,
        collection_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(new_dir) = NativeDialogs::pick_directory("Select New Folder Location") else {
            return;
        };
        let new_root = path_to_string(&new_dir);
        let mut updated_count = 0usize;
        {
            let mut ctrl = self.controller.borrow_mut();
            let broken = ctrl.store.collections.broken_entries.clone();
            let services = ctrl.store.runtime.services.clone();
            let watch = ctrl.store.runtime.watch_state.clone();
            let id_cache = ctrl.store.runtime.identity_cache.clone();
            let expanded = ctrl.store.expanded_nodes.clone();
            for entry in broken {
                if let Some(file_name) = Path::new(&entry.path).file_name() {
                    let candidate = Path::new(&new_root).join(file_name);
                    if candidate.exists() {
                        let candidate_str = path_to_string(&candidate);
                        if ctrl
                            .store
                            .collections
                            .relink_entry(
                                &services,
                                &watch,
                                &id_cache,
                                &entry.id,
                                &candidate_str,
                                &expanded,
                            )
                            .is_ok()
                        {
                            updated_count += 1;
                        }
                    }
                }
            }
            let _ = collection_id;
            ctrl.store.set_notice(
                "Relink complete",
                format!("Relinked {updated_count} missing entries."),
                NoticeSeverity::Info,
            );
        }
        self.sync_all_views(window, cx);
    }

    fn handle_add_files_via_rfd(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = NativeDialogs::pick_files("Add Notes or Text Files") else {
            return;
        };
        let paths: Vec<String> = files.iter().map(|p| path_to_string(p)).collect();
        if let Err(err) = ensure_picked_markdown_files_exist(&paths) {
            self.controller.borrow_mut().store.set_notice(
                "Could not prepare selected files",
                err,
                NoticeSeverity::Error,
            );
            self.sync_shell_from_store(cx);
            return;
        }
        let res = {
            let mut ctrl = self.controller.borrow_mut();
            let services = ctrl.store.runtime.services.clone();
            let watch = ctrl.store.runtime.watch_state.clone();
            let id_cache = ctrl.store.runtime.identity_cache.clone();
            let expanded = ctrl.store.expanded_nodes.clone();
            ctrl.store
                .collections
                .add_markdown_files_exclusive(&services, &watch, &id_cache, &paths, None, &expanded)
        };
        if let Err(err) = res {
            self.controller.borrow_mut().store.set_notice(
                "Could not add files",
                err,
                NoticeSeverity::Error,
            );
        } else {
            self.controller
                .borrow_mut()
                .store
                .start_active_collection_preload();
        }
        self.sync_all_views(window, cx);
    }

    fn handle_add_folder_via_rfd(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = NativeDialogs::pick_directory("Select Folder to Reference") else {
            return;
        };
        let path = path_to_string(&dir);
        let res = {
            let mut ctrl = self.controller.borrow_mut();
            let services = ctrl.store.runtime.services.clone();
            let watch = ctrl.store.runtime.watch_state.clone();
            let id_cache = ctrl.store.runtime.identity_cache.clone();
            let expanded = ctrl.store.expanded_nodes.clone();
            ctrl.store
                .collections
                .add_folder_ref(&services, &watch, &id_cache, &path, &expanded)
        };
        if let Err(err) = res {
            self.controller.borrow_mut().store.set_notice(
                "Could not add folder reference",
                err,
                NoticeSeverity::Error,
            );
        } else {
            self.controller
                .borrow_mut()
                .store
                .start_active_collection_preload();
        }
        self.sync_all_views(window, cx);
    }

    fn handle_relink_entry_via_rfd(
        &mut self,
        entry_id: &str,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = if is_dir {
            NativeDialogs::pick_directory("Relink Folder")
        } else {
            NativeDialogs::pick_files("Relink File").and_then(|mut v| v.pop())
        };
        let Some(target) = picked else {
            return;
        };
        let new_path = path_to_string(&target);
        let res = {
            let mut ctrl = self.controller.borrow_mut();
            let services = ctrl.store.runtime.services.clone();
            let watch = ctrl.store.runtime.watch_state.clone();
            let id_cache = ctrl.store.runtime.identity_cache.clone();
            let expanded = ctrl.store.expanded_nodes.clone();
            ctrl.store
                .collections
                .relink_entry(&services, &watch, &id_cache, entry_id, &new_path, &expanded)
        };
        if let Err(err) = res {
            self.controller.borrow_mut().store.set_notice(
                "Could not relink entry",
                err,
                NoticeSeverity::Error,
            );
        }
        self.sync_all_views(window, cx);
    }

    fn open_move_entry_modal(
        &mut self,
        entry_id: String,
        label: String,
        is_group: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options: Vec<MoveTargetOption> = {
            let ctrl = self.controller.borrow();
            let Some(active) = ctrl.store.collections.active_collection() else {
                return;
            };
            let excluded_path = if is_group {
                find_group_index_path(&active.entries, &entry_id)
            } else {
                None
            };
            collect_move_targets(
                &active.entries,
                is_group.then_some(entry_id.as_str()),
                excluded_path.as_deref(),
            )
            .into_iter()
            .map(|opt| MoveTargetOption {
                id: opt.id,
                name: opt.name,
                path: opt.path,
            })
            .collect()
        };
        let initial_id = options
            .first()
            .map(|o| o.id.clone())
            .unwrap_or_else(|| "root".into());
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();

        let dialog_title = if is_group {
            "Move Group"
        } else if self
            .controller
            .borrow()
            .store
            .collections
            .active_collection()
            .and_then(|c| find_entry_by_id(&c.entries, &entry_id))
            .is_some_and(|e| matches!(e, Entry::FolderRef { .. }))
        {
            "Move Folder Reference"
        } else {
            "Move File"
        };

        let dialog = cx.new(|_| {
            MoveEntryDialog::new(
                dialog_title,
                label,
                options,
                initial_id,
                move |target_id, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = {
                            let mut ctrl = this.controller.borrow_mut();
                            let Some(active) = ctrl.store.collections.active_collection().cloned()
                            else {
                                return;
                            };
                            let parent_path = if target_id == "root" {
                                Vec::new()
                            } else {
                                find_group_index_path(&active.entries, &target_id)
                                    .unwrap_or_default()
                            };
                            let services = ctrl.store.runtime.services.clone();
                            let watch = ctrl.store.runtime.watch_state.clone();
                            let expanded = ctrl.store.expanded_nodes.clone();
                            services::move_entry(
                                &services,
                                active.id.clone(),
                                entry_id.clone(),
                                parent_path,
                                0,
                            )
                            .and_then(|_| {
                                ctrl.store
                                    .collections
                                    .reconcile_collection_snapshot(
                                        &services, &watch, &active.id, &expanded,
                                    )
                                    .map(|_| ())
                            })
                        };
                        if let Err(err) = res {
                            this.controller.borrow_mut().store.set_notice(
                                "Could not move entry",
                                err,
                                NoticeSeverity::Error,
                            );
                        }
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
            )
        });
        let _ = window;
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_remove_entry_modal(
        &mut self,
        entry_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry_name = {
            let ctrl = self.controller.borrow();
            ctrl.store
                .collections
                .active_collection()
                .and_then(|c| find_entry_by_id(&c.entries, &entry_id))
                .map(|e| match e {
                    Entry::File { path, .. } | Entry::FolderRef { path, .. } => {
                        tab_label_for_path(path)
                    }
                    Entry::Group { name, .. } => name.clone(),
                })
                .unwrap_or_else(|| "this entry".into())
        };
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            let mut v = SimpleDialogView::new(
                "Remove from collection",
                Some(format!(
                    "Remove “{entry_name}” from this collection? The underlying file on disk is kept intact."
                )),
                SimpleDialogMode::Confirm,
                None,
                None,
                "Remove",
                "Cancel",
                move |_, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            ctrl.store
                                .collections
                                .remove_entry_deferred_watch(&services, &entry_id)
                        };
                        match res {
                            Ok(deltas) => {
                                let mut ctrl = this.controller.borrow_mut();
                                let selected = ctrl.store.selected_entry_id.clone();
                                let services = ctrl.store.runtime.services.clone();
                                let ui = ctrl.store.runtime.ui_state_store.clone();
                                for delta in &deltas {
                                    if let Some(ref p) = delta.path {
                                        ctrl.store.file_cache.invalidate_path(p);
                                    }
                                }
                                let _ = ctrl.store.document.apply_metadata_continuity(
                                    &services,
                                    &ui,
                                    selected.as_deref(),
                                    &deltas,
                                );
                                drop(ctrl);
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                                this.spawn_background_watch_sync(cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not remove entry",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.dismiss_modal(window, cx);
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            );
            v.destructive = true;
            v
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_rename_file_modal(
        &mut self,
        entry_id: Option<String>,
        old_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_name = std::path::Path::new(&old_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tab_label_for_path(&old_path));
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            SimpleDialogView::new(
                "Rename file",
                Some("Enter a new filename. The file will be renamed on disk.".into()),
                SimpleDialogMode::Input,
                Some(current_name.clone()),
                Some("Filename…".into()),
                "Rename",
                "Cancel",
                move |raw_input, window, cx| {
                    let Some(raw) = raw_input else {
                        return;
                    };
                    let _ = app_weak.update(cx, |this, cx| {
                        let old_p = std::path::Path::new(&old_path);
                        let new_p = match resolve_renamed_file_path(old_p, &raw) {
                            Ok(p) => p,
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Invalid filename",
                                    err,
                                    NoticeSeverity::Warning,
                                );
                                this.dismiss_modal(window, cx);
                                this.sync_shell_from_store(cx);
                                return;
                            }
                        };
                        let new_path = path_to_string(&new_p);
                        if new_path == old_path {
                            this.dismiss_modal(window, cx);
                            return;
                        }
                        // Flush active document first if it is the file being renamed and has unsaved edits.
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let is_open = paths_equal(
                                ctrl.store.document.open_file_path.as_deref(),
                                Some(&old_path),
                            );
                            if is_open && ctrl.store.document.is_dirty {
                                let services = ctrl.store.runtime.services.clone();
                                let ui = ctrl.store.runtime.ui_state_store.clone();
                                if let Err(err) =
                                    ctrl.store.document.save_file(&services, &ui, None)
                                {
                                    ctrl.store.set_notice(
                                        "Could not save before renaming",
                                        err,
                                        NoticeSeverity::Error,
                                    );
                                    drop(ctrl);
                                    this.dismiss_modal(window, cx);
                                    this.sync_shell_from_store(cx);
                                    return;
                                }
                            }
                        }
                        if let Err(err) = std::fs::rename(&old_path, &new_p) {
                            this.controller.borrow_mut().store.set_notice(
                                "Could not rename file",
                                err.to_string(),
                                NoticeSeverity::Error,
                            );
                            this.dismiss_modal(window, cx);
                            this.sync_shell_from_store(cx);
                            return;
                        }
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            if let Some(eid) = &entry_id {
                                let _ = ctrl
                                    .store
                                    .collections
                                    .relink_entry_deferred_watch(&services, eid, &new_path);
                            }
                            if let Some(parent) = old_p.parent() {
                                let parent_str = path_to_string(parent);
                                let _ = ctrl
                                    .store
                                    .collections
                                    .refresh_cached_folder_ref_dir(&services, &parent_str);
                            }
                            ctrl.store.file_cache.rename_path(&old_path, &new_path);
                            if let Some(col_id) =
                                ctrl.store.collections.active_collection_id.clone()
                            {
                                ctrl.store
                                    .navigation
                                    .tabs
                                    .update_tab_path(&col_id, &old_path, &new_path);
                            }
                            if paths_equal(
                                ctrl.store.document.open_file_path.as_deref(),
                                Some(&old_path),
                            ) {
                                ctrl.store.document.open_file_path = Some(new_path.clone());
                                ctrl.store.document.file_kind =
                                    DocumentFileKind::classify_path(&new_path);
                                if paths_equal(
                                    ctrl.store.selected_entry_id.as_deref(),
                                    Some(&old_path),
                                ) {
                                    ctrl.store
                                        .set_persisted_selected_entry(Some(new_path.clone()));
                                }
                            }
                        }
                        this.shell.update(cx, |shell, cx| {
                            shell.refresh_folder_cache_for_path(&old_path, cx);
                        });
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                        this.spawn_background_watch_sync(cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_delete_file_modal(
        &mut self,
        entry_id: Option<String>,
        file_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file_name = std::path::Path::new(&file_path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tab_label_for_path(&file_path));
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            let mut v = SimpleDialogView::new(
                "Delete file permanently",
                Some(format!(
                    "Permanently delete “{file_name}” from disk? This cannot be undone."
                )),
                SimpleDialogMode::Confirm,
                None,
                None,
                "Delete permanently",
                "Cancel",
                move |_, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        // Force-close if currently open so autosave never resurrects the deleted file.
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            let ui = ctrl.store.runtime.ui_state_store.clone();
                            if paths_equal(
                                ctrl.store.document.open_file_path.as_deref(),
                                Some(&file_path),
                            ) {
                                let _ = ctrl.store.document.close_file(&services, &ui, true);
                                ctrl.store.set_persisted_selected_entry(None);
                                ctrl.store.navigation.clear_reference_panels();
                            }
                            if let Some(col_id) =
                                ctrl.store.collections.active_collection_id.clone()
                            {
                                ctrl.store.navigation.tabs.remove_tab(&col_id, &file_path);
                            }
                            ctrl.store.file_cache.invalidate_path(&file_path);
                        }
                        if let Err(err) = std::fs::remove_file(&file_path)
                            && err.kind() != std::io::ErrorKind::NotFound
                        {
                            this.controller.borrow_mut().store.set_notice(
                                "Could not delete file",
                                err.to_string(),
                                NoticeSeverity::Error,
                            );
                            this.dismiss_modal(window, cx);
                            this.sync_all_views(window, cx);
                            return;
                        }
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            if let Some(eid) = &entry_id {
                                let _ = ctrl
                                    .store
                                    .collections
                                    .remove_entry_deferred_watch(&services, eid);
                            }
                            if let Some(parent) = std::path::Path::new(&file_path).parent() {
                                let parent_str = path_to_string(parent);
                                let _ = ctrl
                                    .store
                                    .collections
                                    .refresh_cached_folder_ref_dir(&services, &parent_str);
                            }
                        }
                        this.shell.update(cx, |shell, cx| {
                            shell.refresh_folder_cache_for_path(&file_path, cx);
                        });
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                        this.spawn_background_watch_sync(cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            );
            v.destructive = true;
            v
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_delete_group_modal(
        &mut self,
        group_id: String,
        group_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app_weak = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            let mut v = SimpleDialogView::new(
                "Delete Group",
                Some(format!(
                    "Delete group “{group_name}”? Notes inside this group will be moved up to the parent level."
                )),
                SimpleDialogMode::Confirm,
                None,
                None,
                "Delete group",
                "Cancel",
                move |_, window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        let res = {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            ctrl.store
                                .collections
                                .delete_group_deferred_watch(&services, &group_id)
                        };
                        match res {
                            Ok(_) => {
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                                this.spawn_background_watch_sync(cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Could not delete group",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.dismiss_modal(window, cx);
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            );
            v.destructive = true;
            v
        });
        self.present_modal(
            ModalKind::Confirm,
            460.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_recovery_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.controller.borrow_mut().store.refresh_recovery_drafts();
        let drafts: Vec<RecoveryDraftItem> = self
            .controller
            .borrow()
            .store
            .pending_recovery_drafts
            .iter()
            .map(|d| RecoveryDraftItem {
                id: d.id.clone(),
                path: d.path.clone(),
                content: d.content.clone(),
                updated_at_label: format_epoch_millis(d.updated_at),
            })
            .collect();
        if drafts.is_empty() {
            return;
        }
        let ctrl_restore = self.controller.clone();
        let app_weak_discard = cx.entity().downgrade();
        let app_weak_later = cx.entity().downgrade();

        let dialog = cx.new(|cx| {
            RecoveryDialog::new(
                drafts,
                move |item| {
                    ctrl_restore
                        .borrow_mut()
                        .restore_recovery_draft(&item.id)
                        .map(|_| ())
                },
                move |item, window, cx| {
                    let _ = app_weak_discard.update(cx, |this, cx| {
                        let _ = this
                            .controller
                            .borrow_mut()
                            .discard_recovery_draft(&item.id);
                        let has_more = {
                            let mut ctrl = this.controller.borrow_mut();
                            ctrl.store.refresh_recovery_drafts();
                            !ctrl.store.pending_recovery_drafts.is_empty()
                        };
                        this.dismiss_modal(window, cx);
                        if has_more {
                            this.open_recovery_modal(window, cx);
                        }
                        this.sync_all_views(window, cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_later.update(cx, |this, cx| {
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::RecoveryDrafts,
            660.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_move_relink_prompt_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self
            .controller
            .borrow()
            .store
            .collections
            .move_prompt
            .clone()
        else {
            return;
        };
        let app_weak_upd = cx.entity().downgrade();
        let app_weak_rem = cx.entity().downgrade();
        let app_weak_lat = cx.entity().downgrade();
        let entry_id_upd = prompt.entry_id.clone();
        let new_path_upd = prompt.new_path.clone();
        let entry_id_rem = prompt.entry_id.clone();

        let dialog = cx.new(|_| {
            MoveRelinkPromptDialog::new(
                prompt.file_name,
                prompt.new_path,
                move |window, cx| {
                    let _ = app_weak_upd.update(cx, |this, cx| {
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            let watch = ctrl.store.runtime.watch_state.clone();
                            let id_cache = ctrl.store.runtime.identity_cache.clone();
                            let expanded = ctrl.store.expanded_nodes.clone();
                            let _ = ctrl.store.collections.relink_entry(
                                &services,
                                &watch,
                                &id_cache,
                                &entry_id_upd,
                                &new_path_upd,
                                &expanded,
                            );
                            ctrl.store.collections.clear_move_prompt();
                        }
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_rem.update(cx, |this, cx| {
                        {
                            let mut ctrl = this.controller.borrow_mut();
                            let services = ctrl.store.runtime.services.clone();
                            let watch = ctrl.store.runtime.watch_state.clone();
                            let id_cache = ctrl.store.runtime.identity_cache.clone();
                            let expanded = ctrl.store.expanded_nodes.clone();
                            let _ = ctrl.store.collections.remove_entry(
                                &services,
                                &watch,
                                &id_cache,
                                &entry_id_rem,
                                &expanded,
                            );
                            ctrl.store.collections.clear_move_prompt();
                        }
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                },
                move |window, cx| {
                    let _ = app_weak_lat.update(cx, |this, cx| {
                        this.controller
                            .borrow_mut()
                            .store
                            .collections
                            .defer_move_prompt();
                        this.dismiss_modal(window, cx);
                        this.sync_shell_from_store(cx);
                    });
                },
            )
        });
        let _ = window;
        self.present_modal(
            ModalKind::MovePrompt,
            480.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_chart_editor_modal(
        &mut self,
        yaml: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app_weak_save = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let ctrl_save = self.controller.clone();
        let pending = self.pending_chart_edit.clone();

        let dialog = cx.new(|cx| {
            ChartEditorDialog::new(
                yaml,
                move |updated_yaml| {
                    let Some(edit) = pending.clone() else {
                        return false;
                    };
                    ctrl_save
                        .borrow_mut()
                        .apply_chart_edit(&edit.session_key, edit.yaml_range, &updated_yaml)
                        .unwrap_or(false)
                },
                move |window, cx| {
                    let _ = app_weak_close.update(cx, |this, cx| {
                        this.pending_chart_edit = None;
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                    let _ = app_weak_save;
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::ChartEditor,
            960.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn build_template_callbacks(&self, cx: &mut Context<Self>) -> TemplateCallbacks {
        let c_list = self.controller.clone();
        let c_create = self.controller.clone();
        let c_update = self.controller.clone();
        let c_overwrite = self.controller.clone();
        let c_rename = self.controller.clone();
        let c_replace = self.controller.clone();
        let c_delete = self.controller.clone();
        let _ = cx;

        TemplateCallbacks {
            on_list: Some(Rc::new(move || {
                c_list.borrow().list_custom_template_records()
            })),
            on_create: Some(Rc::new(move |name, content| {
                c_create.borrow_mut().create_custom_template(name, content)
            })),
            on_update: Some(Rc::new(move |id, rev, content| {
                c_update
                    .borrow_mut()
                    .update_custom_template(id, rev, content)
            })),
            on_overwrite: Some(Rc::new(move |id, rev, content, confirmed| {
                c_overwrite
                    .borrow_mut()
                    .overwrite_custom_template(id, rev, content, confirmed)
            })),
            on_rename: Some(Rc::new(move |id, rev, new_name| {
                c_rename
                    .borrow_mut()
                    .rename_custom_template(id, rev, new_name)
            })),
            on_replace_from_rename: Some(Rc::new(
                move |src_id, src_rev, tgt_id, tgt_rev, name, confirmed| {
                    c_replace.borrow_mut().replace_custom_template_from_rename(
                        src_id, src_rev, tgt_id, tgt_rev, name, confirmed,
                    )
                },
            )),
            on_delete: Some(Rc::new(move |id, rev, confirmed| {
                c_delete
                    .borrow_mut()
                    .delete_custom_template(id, rev, confirmed)
            })),
        }
    }

    fn open_save_selection_template_modal(
        &mut self,
        selection: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let callbacks = self.build_template_callbacks(cx);
        let app_weak = cx.entity().downgrade();
        let view = cx.new(|cx| {
            TemplateManagerView::new(
                Some(selection),
                callbacks,
                Some(Rc::new(move |window, cx| {
                    let _ = app_weak.update(cx, |this, cx| {
                        this.dismiss_modal(window, cx);
                        this.sync_all_views(window, cx);
                    });
                })),
                None,
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::SaveSelectionTemplate,
            580.0,
            move |_, _| {
                div()
                    .w_full()
                    .p_5()
                    .rounded_xl()
                    .child(view.clone())
                    .into_any_element()
            },
            cx,
        );
    }

    fn open_settings_recovery_modal(
        &mut self,
        issue: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app_weak_rec = cx.entity().downgrade();
        let app_weak_keep = cx.entity().downgrade();
        let dialog = cx.new(|cx| {
            SimpleDialogView::settings_recovery(
                &issue,
                None,
                false,
                move |window, cx| {
                    let _ = app_weak_rec.update(cx, |this, cx| {
                        let res = this
                            .controller
                            .borrow_mut()
                            .store
                            .save_settings(Settings::default(), true);
                        match res {
                            Ok(backup) => {
                                this.controller.borrow_mut().recompute_theme_tokens();
                                let tokens = this.controller.borrow().theme_tokens.clone();
                                apply_theme_to_gpui(&tokens, cx);
                                if let Some(path) = backup {
                                    this.controller.borrow_mut().store.set_notice(
                                        "Settings recovered",
                                        format!("Previous settings file backed up to {path}."),
                                        NoticeSeverity::Info,
                                    );
                                }
                                this.dismiss_modal(window, cx);
                                this.sync_all_views(window, cx);
                            }
                            Err(err) => {
                                this.controller.borrow_mut().store.set_notice(
                                    "Settings recovery failed",
                                    err,
                                    NoticeSeverity::Error,
                                );
                                this.sync_shell_from_store(cx);
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = app_weak_keep.update(cx, |this, cx| this.dismiss_modal(window, cx));
                },
                window,
                cx,
            )
        });
        self.present_modal(
            ModalKind::SettingsRecovery,
            480.0,
            move |_, _| dialog.clone().into_any_element(),
            cx,
        );
    }

    fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (initial, system_is_dark, app_data_dir) = {
            let ctrl = self.controller.borrow();
            (
                ctrl.store.settings.clone(),
                ctrl.system_is_dark,
                ctrl.store.runtime.paths.root().to_path_buf(),
            )
        };
        let templates = self.build_template_callbacks(cx);
        let ctrl_apply = self.controller.clone();
        let app_weak_applied = cx.entity().downgrade();
        let app_weak_pending = cx.entity().downgrade();
        let app_weak_close = cx.entity().downgrade();
        let export_dir = app_data_dir.clone();
        let import_dir = app_data_dir;

        let callbacks = SettingsCallbacks {
            on_apply: Some(Rc::new(move |next, pending_fonts, imported_theme_fonts| {
                ctrl_apply.borrow_mut().apply_settings_and_fonts(
                    next,
                    pending_fonts,
                    imported_theme_fonts,
                )
            })),
            on_applied: Some(Rc::new(move |window, cx| {
                let _ = app_weak_applied.update(cx, |this, cx| {
                    let (tokens, fonts, root) = {
                        let ctrl = this.controller.borrow();
                        (
                            ctrl.theme_tokens.clone(),
                            ctrl.store.settings.custom_fonts.clone().unwrap_or_default(),
                            ctrl.store.runtime.paths.root().to_path_buf(),
                        )
                    };
                    apply_theme_to_gpui(&tokens, cx);
                    if !fonts.is_empty() {
                        load_custom_fonts_into_gpui(&fonts, &root, cx);
                    }
                    this.sync_all_views(window, cx);
                });
            })),
            on_pending_change: Some(Rc::new(move |pending, _window, cx| {
                let _ = app_weak_pending.update(cx, |this, cx| {
                    if let Some(layer) = &this.modal_layer {
                        layer.update(cx, |l, cx| l.set_pending(pending, cx));
                    }
                });
            })),
            on_close: Some(Rc::new(move |window, cx| {
                let _ = app_weak_close.update(cx, |this, cx| {
                    this.dismiss_modal(window, cx);
                    this.sync_all_views(window, cx);
                });
            })),
            on_pick_font: Some(Rc::new(|| {
                NativeDialogs::pick_font_file("Select Font File")
            })),
            on_export_theme: Some(Rc::new(move |settings| {
                let Some(dest) = NativeDialogs::save_theme_dialog("Export Theme JSON") else {
                    return Ok(());
                };
                export_theme_to_file(&export_dir, settings, &dest)
            })),
            on_import_theme: Some(Rc::new(move || {
                let Some(src) = NativeDialogs::pick_theme_file("Import Theme JSON") else {
                    return Ok(None);
                };
                let imported = import_theme_from_file(&import_dir, &src)?;
                Ok(Some((imported.settings, imported.fonts)))
            })),
            templates,
        };

        let settings_view =
            cx.new(|cx| SettingsView::new(initial, system_is_dark, callbacks, window, cx));
        self.present_modal_with_placement(
            ModalPlacement::RightDrawer,
            ModalKind::Settings,
            720.0,
            move |_, _| settings_view.clone().into_any_element(),
            cx,
        );
    }

    // --- Singleton Quick Notes Companion Window ---

    fn toggle_or_focus_quick_notes_companion(&mut self, cx: &mut Context<Self>) {
        if !toggle_existing_quick_notes_window(cx) {
            self.open_quick_notes_companion(cx);
        } else {
            let open = is_quick_notes_window_open(cx);
            self.quick_notes_open = open;
            self.shell
                .update(cx, |s, cx| s.set_quick_notes_open(open, cx));
            cx.notify();
        }
    }

    fn toggle_quick_notes_companion(&mut self, cx: &mut Context<Self>) {
        if close_quick_notes_window_if_open(cx) {
            let open = is_quick_notes_window_open(cx);
            self.quick_notes_open = open;
            self.shell
                .update(cx, |s, cx| s.set_quick_notes_open(open, cx));
            cx.notify();
            return;
        }
        self.open_quick_notes_companion(cx);
    }

    fn open_quick_notes_companion(&mut self, cx: &mut Context<Self>) {
        let (stored_pos, always_on_top, notes, active, recoveries) = {
            let mut ctrl = self.controller.borrow_mut();
            let repo = ctrl.store.runtime.services.quick_notes.clone();
            let ui_store = ctrl.store.runtime.ui_state_store.clone();
            let _ = ctrl.store.quick_notes.open(&repo, &ui_store);
            let persisted = ui_store.load_ui_state();
            (
                persisted.quick_notes_position,
                persisted.quick_notes_always_on_top,
                ctrl.quick_note_summaries(),
                ctrl.quick_note_active_state(),
                ctrl.store.quick_notes.recoveries.clone(),
            )
        };

        let callbacks = self.build_quick_notes_callbacks(cx);
        if let Err(err) = open_or_focus_quick_notes_window(
            stored_pos,
            always_on_top,
            notes,
            active,
            recoveries,
            callbacks,
            cx,
        ) {
            self.controller.borrow_mut().store.set_notice(
                "Could not open Quick Notes",
                err.to_string(),
                NoticeSeverity::Error,
            );
            self.sync_shell_from_store(cx);
            return;
        }
        let open = is_quick_notes_window_open(cx);
        self.quick_notes_open = open;
        self.shell
            .update(cx, |s, cx| s.set_quick_notes_open(open, cx));
        cx.notify();
    }

    fn build_quick_notes_callbacks(&self, cx: &Context<Self>) -> QuickNotesCallbacks {
        let app_weak_closed = cx.entity().downgrade();
        let c_create = self.controller.clone();
        let c_select = self.controller.clone();
        let c_save = self.controller.clone();
        let c_rename = self.controller.clone();
        let c_delete = self.controller.clone();
        let c_delete_selected = self.controller.clone();
        let c_delete_all = self.controller.clone();
        let c_close = self.controller.clone();
        let c_keep = self.controller.clone();
        let c_use = self.controller.clone();
        let c_orphan = self.controller.clone();
        let c_discard = self.controller.clone();
        let c_topmost = self.controller.clone();
        let c_pos = self.controller.clone();
        let c_refresh = self.controller.clone();

        QuickNotesCallbacks {
            on_create: Some(Rc::new(move || {
                let mut ctrl = c_create.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                let ok = ctrl.store.quick_notes.create(&repo, &ui)?;
                if !ok {
                    return Err(ctrl
                        .store
                        .quick_notes
                        .error
                        .clone()
                        .unwrap_or_else(|| "Could not create a new quick note.".into()));
                }
                ctrl.quick_note_active_state()
                    .ok_or_else(|| "Active quick note missing after create.".into())
            })),
            on_select: Some(Rc::new(move |id| {
                let mut ctrl = c_select.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                let ok = ctrl.store.quick_notes.select(&repo, &ui, id)?;
                if !ok {
                    return Err(ctrl
                        .store
                        .quick_notes
                        .error
                        .clone()
                        .unwrap_or_else(|| "Could not open the selected quick note.".into()));
                }
                ctrl.quick_note_active_state()
                    .ok_or_else(|| "Active quick note missing after select.".into())
            })),
            on_save: Some(Rc::new(move |active| {
                let mut ctrl = c_save.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                let key = ctrl.store.quick_notes.active_key;
                ctrl.store.quick_notes.edit(
                    &ui,
                    active.content.clone(),
                    Some(active.title.clone()),
                    key,
                );
                let saved = ctrl.store.quick_notes.flush(&repo, &ui);
                let next = ctrl.quick_note_active_state().unwrap_or_else(|| {
                    let mut fallback = active.clone();
                    fallback.status = if saved {
                        QuickNoteSaveStatus::Saved
                    } else {
                        QuickNoteSaveStatus::Error
                    };
                    fallback
                });
                Ok(next)
            })),
            on_rename: Some(Rc::new(move |_id, _rev, title| {
                let mut ctrl = c_rename.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                ctrl.store.quick_notes.rename(&repo, &ui, title.as_deref());
                ctrl.quick_note_active_state()
                    .ok_or_else(|| "Active quick note missing after rename.".into())
            })),
            on_delete: Some(Rc::new(move |_id, _rev| {
                let mut ctrl = c_delete.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                if let Some(target) = ctrl.store.quick_notes.prepare_delete(&repo, &ui)? {
                    let deleted = ctrl
                        .store
                        .quick_notes
                        .delete_confirmed(&repo, &ui, &target)?;
                    if !deleted {
                        return Err(ctrl
                            .store
                            .quick_notes
                            .error
                            .clone()
                            .unwrap_or_else(|| "Could not delete quick note.".into()));
                    }
                }
                Ok(())
            })),
            on_delete_selected: Some(Rc::new(move |ids| {
                let mut ctrl = c_delete_selected.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                let _ = ctrl
                    .store
                    .quick_notes
                    .delete_many_confirmed(&repo, &ui, ids)?;
                Ok(BulkDeleteViewUpdate {
                    notes: ctrl.quick_note_summaries(),
                    active: ctrl.quick_note_active_state(),
                    recoveries: ctrl.store.quick_notes.recoveries.clone(),
                    recovery_errors: ctrl.store.quick_notes.recovery_errors.clone(),
                })
            })),
            on_delete_all: Some(Rc::new(move || {
                let mut ctrl = c_delete_all.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                let _ = ctrl.store.quick_notes.delete_all_confirmed(&repo, &ui)?;
                Ok(BulkDeleteViewUpdate {
                    notes: ctrl.quick_note_summaries(),
                    active: ctrl.quick_note_active_state(),
                    recoveries: ctrl.store.quick_notes.recoveries.clone(),
                    recovery_errors: ctrl.store.quick_notes.recovery_errors.clone(),
                })
            })),
            on_close: Some(Rc::new(move || {
                let mut ctrl = c_close.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                if !ctrl.store.quick_notes.close(&repo, &ui) {
                    return Err(ctrl.store.quick_notes.error.clone().unwrap_or_else(|| {
                        "Save needs attention. Your note is kept open.".into()
                    }));
                }
                Ok(())
            })),
            on_keep_draft: Some(Rc::new(move |_active| {
                let mut ctrl = c_keep.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                if !ctrl.store.quick_notes.keep_draft(&repo, &ui) {
                    return Err(ctrl.store.quick_notes.error.clone().unwrap_or_else(|| {
                        "Could not replace the saved version with your draft.".into()
                    }));
                }
                ctrl.quick_note_active_state()
                    .ok_or_else(|| "Active quick note missing after rebase.".into())
            })),
            on_use_saved: Some(Rc::new(move |_id| {
                let mut ctrl = c_use.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                ctrl.store.quick_notes.use_saved_after_review(&repo, &ui)?;
                Ok(ctrl.quick_note_active_state())
            })),
            on_save_orphan: Some(Rc::new(move |entry| {
                let mut ctrl = c_orphan.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                ctrl.store.quick_notes.orphan = Some(entry.clone());
                ctrl.store.quick_notes.save_orphan_as_new(&repo, &ui)?;
                ctrl.quick_note_active_state()
                    .ok_or_else(|| "Failed to save recovered draft as new note.".into())
            })),
            on_discard_recovery: Some(Rc::new(move |key| {
                let mut ctrl = c_discard.borrow_mut();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                ui.remove_quick_note_recovery(key)?;
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let _ = ctrl.store.quick_notes.refresh(&repo, &ui);
                Ok(())
            })),
            on_set_topmost: Some(Rc::new(move |pinned| {
                let ctrl = c_topmost.borrow();
                let mut state = ctrl.store.runtime.ui_state_store.load_ui_state();
                state.quick_notes_always_on_top = pinned;
                ctrl.store.runtime.ui_state_store.save_ui_state(&state)
            })),
            on_save_position: Some(Rc::new(move |pos| {
                let ctrl = c_pos.borrow();
                let mut state = ctrl.store.runtime.ui_state_store.load_ui_state();
                state.quick_notes_position = Some(pos);
                ctrl.store.runtime.ui_state_store.save_ui_state(&state)
            })),
            on_refresh: Some(Rc::new(move || {
                let mut ctrl = c_refresh.borrow_mut();
                let repo = ctrl.store.runtime.services.quick_notes.clone();
                let ui = ctrl.store.runtime.ui_state_store.clone();
                ctrl.store.quick_notes.refresh(&repo, &ui)?;
                Ok((
                    ctrl.quick_note_summaries(),
                    ctrl.store.quick_notes.recoveries.clone(),
                    ctrl.store.quick_notes.recovery_errors.clone(),
                ))
            })),
            on_closed: Some(Rc::new(move |cx| {
                let _ = app_weak_closed.update(cx, |this, cx| {
                    let open = is_quick_notes_window_open(cx);
                    this.quick_notes_open = open;
                    this.shell
                        .update(cx, |s, cx| s.set_quick_notes_open(open, cx));
                    cx.notify();
                });
            })),
        }
    }
}

/// Pure toggle predicate for Settings drawer (`Ctrl+,` and topbar button).
pub fn should_close_settings_on_toggle(
    active_modal: &ModalKind,
    modal_layer_present: bool,
) -> bool {
    *active_modal == ModalKind::Settings && modal_layer_present
}

/// Validate a user-entered rename filename and resolve the destination path in the same folder.
/// Preserves the original file extension if the user omits one; rejects empty names, path
/// separators, invalid Windows filename characters, and collisions with existing sibling files
/// (while allowing case-only renames).
pub fn resolve_renamed_file_path(
    old_path: &std::path::Path,
    raw_name: &str,
) -> Result<std::path::PathBuf, String> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err("Filename cannot be empty.".into());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Filename cannot be '.' or '..'.".into());
    }
    if trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err("Filename contains invalid path characters.".into());
    }
    let parent = old_path
        .parent()
        .ok_or_else(|| "File has no parent directory.".to_string())?;
    let mut final_name = trimmed.to_string();
    let has_ext = std::path::Path::new(&final_name).extension().is_some();
    if !has_ext
        && let Some(old_ext) = old_path.extension().and_then(|e| e.to_str())
        && !old_ext.is_empty()
    {
        final_name.push('.');
        final_name.push_str(old_ext);
    }
    let dest = parent.join(&final_name);
    let is_case_only_rename = old_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|old_n| old_n.eq_ignore_ascii_case(&final_name));
    if !is_case_only_rename && dest.exists() {
        return Err(format!("A file named “{final_name}” already exists."));
    }
    Ok(dest)
}

impl Render for CollectivesApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .relative()
            .size_full()
            .on_action(cx.listener(|this, _: &OpenSettings, win, cx| {
                this.toggle_settings_modal(win, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenQuickNotes, _win, cx| {
                this.toggle_quick_notes_companion(cx);
            }))
            .child(self.shell.clone());

        if let Some(modal) = &self.modal_layer {
            root = root.child(modal.clone());
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_toggle_predicate_closes_only_when_settings_drawer_is_open() {
        assert!(!should_close_settings_on_toggle(&ModalKind::None, false));
        assert!(!should_close_settings_on_toggle(
            &ModalKind::Settings,
            false
        ));
        assert!(!should_close_settings_on_toggle(&ModalKind::Confirm, true));
        assert!(should_close_settings_on_toggle(&ModalKind::Settings, true));
    }

    #[test]
    fn resolve_renamed_file_path_validates_preserves_ext_and_detects_collisions() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("Hehe.md");
        let b = tmp.path().join("Other.md");
        std::fs::write(&a, "# A").unwrap();
        std::fs::write(&b, "# B").unwrap();

        // Preserves extension when omitted
        assert_eq!(
            resolve_renamed_file_path(&a, "Renamed").unwrap(),
            tmp.path().join("Renamed.md")
        );
        // Allows explicit extension change
        assert_eq!(
            resolve_renamed_file_path(&a, "Renamed.txt").unwrap(),
            tmp.path().join("Renamed.txt")
        );
        // Allows case-only rename of same file
        assert_eq!(
            resolve_renamed_file_path(&a, "hehe.md").unwrap(),
            tmp.path().join("hehe.md")
        );
        // Rejects collision with existing sibling
        assert!(resolve_renamed_file_path(&a, "Other").is_err());
        // Rejects invalid / empty / path traversal names
        assert!(resolve_renamed_file_path(&a, "   ").is_err());
        assert!(resolve_renamed_file_path(&a, "..").is_err());
        assert!(resolve_renamed_file_path(&a, "sub/file.md").is_err());
        assert!(resolve_renamed_file_path(&a, "bad:name.md").is_err());
    }

    #[test]
    fn paste_media_to_collection_creates_file_inserts_embed_and_registers_in_group() {
        use crate::editor::{
            ClipboardMediaPayload, MarkdownBlockKind, parse_markdown_blocks, save_pasted_media,
        };
        use crate::types::EditorMode;
        use image::{ImageBuffer, Rgba};
        use std::io::Cursor;

        let temp = tempfile::tempdir().unwrap();
        let app_root = temp.path().join("appdata");
        let notes_dir = temp.path().join("notes");
        std::fs::create_dir_all(&notes_dir).unwrap();

        let runtime = BackendRuntime::initialize(
            tauri_app_lib::platform_paths::AppPaths::from_root(&app_root),
        )
        .unwrap();
        let mut ctrl = CollectivesController::new(runtime, true);
        let col = ctrl
            .store
            .collections
            .create_collection(&ctrl.store.runtime.services, "Media Workspace")
            .unwrap();
        let _ = ctrl.store.open_collection(&col.id).unwrap();

        // Create a group and a note inside that group
        let group = ctrl
            .store
            .collections
            .create_group(
                &ctrl.store.runtime.services,
                &ctrl.store.runtime.watch_state,
                "Research",
                Vec::new(),
                &ctrl.store.expanded_nodes,
            )
            .unwrap();
        let group_id = match group {
            Entry::Group { id, .. } => id,
            _ => panic!("expected group"),
        };
        let note_path = notes_dir.join("Lab.md");
        std::fs::write(&note_path, "# Lab\n\n").unwrap();
        let note_str = path_to_string(&note_path);
        ctrl.store
            .collections
            .add_files(
                &ctrl.store.runtime.services,
                &ctrl.store.runtime.watch_state,
                &ctrl.store.runtime.identity_cache,
                std::slice::from_ref(&note_str),
                Some(&group_id),
                &ctrl.store.expanded_nodes,
            )
            .unwrap();
        let note_entry_id = ctrl
            .store
            .collections
            .active_collection()
            .and_then(|c| crate::state::find_entry_id_by_path(&c.entries, &note_str))
            .unwrap();
        assert!(ctrl.store.select_entry(Some(note_entry_id)).unwrap());

        // Simulate pasting a clipboard PNG image into the active note
        let mut png_buf = Cursor::new(Vec::new());
        ImageBuffer::from_pixel(4, 4, Rgba([20u8, 120, 220, 255]))
            .write_to(&mut png_buf, image::ImageFormat::Png)
            .unwrap();
        let pasted = save_pasted_media(
            ClipboardMediaPayload::Image {
                bytes: png_buf.into_inner(),
                extension: "png",
            },
            &notes_dir,
        )
        .unwrap();
        assert_eq!(pasted.len(), 1);
        assert!(pasted[0].path.is_file());

        // Insert Markdown embed into active note & verify MarkdownBlockKind::MediaEmbed parsing
        let updated_md = format!("# Lab\n\n{}\n", pasted[0].markdown_embed);
        let sk = ctrl.store.document.session_key();
        assert!(ctrl.on_editor_content_changed(&sk, updated_md.clone(), Instant::now()));
        let blocks = parse_markdown_blocks(&updated_md);
        assert!(
            blocks
                .iter()
                .any(|b| matches!(b.kind, MarkdownBlockKind::MediaEmbed(_)))
        );

        // Register pasted file into active collection (same group as note) & verify deduplication
        let pasted_path_str = path_to_string(&pasted[0].path);
        let added = ctrl
            .register_pasted_media_in_active_collection(std::slice::from_ref(&pasted_path_str))
            .unwrap();
        assert_eq!(added, 1);
        let dup_added = ctrl
            .register_pasted_media_in_active_collection(std::slice::from_ref(&pasted_path_str))
            .unwrap();
        assert_eq!(dup_added, 0);

        let media_entry_id = ctrl
            .store
            .collections
            .active_collection()
            .and_then(|c| crate::state::find_entry_id_by_path(&c.entries, &pasted_path_str))
            .expect("pasted PNG must be registered in active collection");
        assert_eq!(
            ctrl.store.collections.get_parent_group_id(&media_entry_id),
            Some(group_id)
        );

        // Opening the registered PNG switches DocumentSession cleanly to Image View mode without UTF-8 error
        assert!(
            ctrl.open_media_path_in_active_collection(&pasted_path_str)
                .unwrap()
        );
        assert_eq!(ctrl.store.document.file_kind, Some(DocumentFileKind::Image));
        assert_eq!(ctrl.store.document.mode, EditorMode::View);
        assert!(!ctrl.store.document.is_dirty);
        ctrl.store
            .document
            .update_content(&ctrl.store.runtime.ui_state_store, "ignored".into());
        assert!(!ctrl.store.document.is_dirty);
    }
}
