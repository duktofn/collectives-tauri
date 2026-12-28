use crate::platform::{EditorRecoveryDraft, UiStateStore};
use crate::types::{
    DocumentConflictKind, DocumentFileKind, EditorMode, SaveStatusKind, WikiLinkFragment,
    is_html_file_path, is_html_preview_mode,
};
use std::collections::VecDeque;
use std::path::Path;
use tauri_app_lib::application::domain::FileSnapshot;
use tauri_app_lib::application::services::{self, AppServices};
use tauri_app_lib::repositories::documents::{DocumentWriteReceipt, WritePrecondition};
use tauri_app_lib::safety_error::SafetyError;

const MAX_COMMITTED_TOKEN_HISTORY: usize = 16;

/// Cross-platform path normalization for display/storage comparisons.
/// On Windows, compares case-insensitively; on Unix/Linux, preserves exact case.
pub fn normalize_path_key(path: &str) -> String {
    let mut normalized = path.replace('\\', "/");
    while normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    #[cfg(windows)]
    {
        normalized.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        normalized
    }
}

/// Platform-aware path equality helper (case-insensitive on Windows, case-sensitive on Linux/Unix).
pub fn paths_equal(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (Some(a), Some(b)) => normalize_path_key(a) == normalize_path_key(b),
        _ => false,
    }
}

/// Composite recovery draft key matching `makeRecoveryDraftId` in `src/features/editor/recovery.ts`.
pub fn make_recovery_draft_id(collection_id: &str, entry_id: &str, path: &str) -> String {
    format!("{collection_id}\0{entry_id}\0{}", normalize_path_key(path))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPosition {
    pub path: String,
    pub line_number: usize,
    pub column_utf16: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataDeltaKind {
    Added,
    Updated,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataEntryDelta {
    pub entry_id: String,
    pub kind: MetadataDeltaKind,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilesystemChangeAction {
    Ignore,
    ReloadClean,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOutcome {
    pub written: bool,
    pub version_token: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct SaveSnapshot {
    path: String,
    generation: u64,
    revision: u64,
    content: String,
    expected_token: String,
    precondition: Option<WritePrecondition>,
    recovery_session_id: String,
}

impl SaveSnapshot {
    fn same_identity(&self, other: &Self) -> bool {
        self.path == other.path
            && self.generation == other.generation
            && self.revision == other.revision
    }
}

/// Sole owner of active document identity, BLAKE3 preconditions, serialized save queue,
/// conflict state, and recovery draft coordination (ported from `documentSession.ts`).
#[derive(Debug, Clone)]
pub struct DocumentSession {
    pub open_file_path: Option<String>,
    pub open_entry_id: Option<String>,
    pub open_file_content: String,
    pub current_content: String,
    pub is_dirty: bool,
    pub mode: EditorMode,
    pub is_saving: bool,
    pub is_read_only: bool,
    pub error: Option<String>,
    pub save_notice: Option<String>,
    pub conflict_kind: Option<DocumentConflictKind>,
    pub pending_navigation: Option<WikiLinkFragment>,
    pub pending_search_position: Option<SearchPosition>,
    pub pending_selection: Option<String>,
    pub version_token: String,
    pub generation: u64,
    pub revision: u64,
    pub recovery_session_id: String,
    pub recovery_collection_id: String,
    pub file_kind: Option<DocumentFileKind>,
    pub last_markdown_mode: EditorMode,
    pub last_html_mode: EditorMode,

    save_queue: VecDeque<SaveSnapshot>,
    active_save_snapshot: Option<SaveSnapshot>,
    committed_tokens: VecDeque<String>,
    filesystem_conflict_epoch: u64,
    open_request_seq: u64,
}

impl Default for DocumentSession {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentSession {
    pub fn new() -> Self {
        Self {
            open_file_path: None,
            open_entry_id: None,
            open_file_content: String::new(),
            current_content: String::new(),
            is_dirty: false,
            mode: EditorMode::EditRender,
            is_saving: false,
            is_read_only: false,
            error: None,
            save_notice: None,
            conflict_kind: None,
            pending_navigation: None,
            pending_search_position: None,
            pending_selection: None,
            version_token: String::new(),
            generation: 0,
            revision: 0,
            recovery_session_id: String::new(),
            recovery_collection_id: String::new(),
            file_kind: None,
            last_markdown_mode: EditorMode::EditRender,
            last_html_mode: EditorMode::View,
            save_queue: VecDeque::new(),
            active_save_snapshot: None,
            committed_tokens: VecDeque::new(),
            filesystem_conflict_epoch: 0,
            open_request_seq: 0,
        }
    }

    pub fn session_key(&self) -> String {
        format!(
            "{}:{}",
            self.generation,
            self.open_file_path.as_deref().unwrap_or("")
        )
    }

    pub fn current_file_name(&self) -> Option<String> {
        let path = self.open_file_path.as_deref()?;
        let name = Path::new(path)
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or(path);
        let stripped = name
            .strip_suffix(".md")
            .or_else(|| name.strip_suffix(".MD"))
            .unwrap_or(name);
        Some(stripped.to_string())
    }

    pub fn is_html_preview(&self) -> bool {
        is_html_preview_mode(self.file_kind, self.open_file_path.as_deref(), self.mode)
    }

    pub fn is_pdf(&self) -> bool {
        self.file_kind == Some(DocumentFileKind::Pdf)
    }

    pub fn is_render_mode(&self) -> bool {
        self.open_file_path.is_some()
            && ((self.file_kind == Some(DocumentFileKind::Markdown)
                && self.mode != EditorMode::EditSource)
                || self.is_html_preview()
                || self.is_pdf())
    }

    pub fn save_status(&self) -> SaveStatusKind {
        if self.is_read_only {
            return SaveStatusKind::ReadOnly;
        }
        match self.conflict_kind {
            Some(DocumentConflictKind::File) => return SaveStatusKind::ConflictFile,
            Some(DocumentConflictKind::Metadata) => return SaveStatusKind::ConflictMetadata,
            None => {}
        }
        if self.is_saving {
            SaveStatusKind::Saving
        } else if self.error.is_some() {
            SaveStatusKind::Error
        } else if self.is_dirty {
            SaveStatusKind::Dirty
        } else if self.save_notice.is_some() {
            SaveStatusKind::Warning
        } else {
            SaveStatusKind::Saved
        }
    }

    pub fn dismiss_save_notice(&mut self) {
        self.save_notice = None;
    }

    pub fn keep_editing(&mut self) {
        // Clears banner text while retaining `conflict_kind` so automatic saves stay blocked.
        self.error = None;
    }

    pub fn set_recovery_collection_id(&mut self, collection_id: Option<&str>) {
        self.recovery_collection_id = collection_id.unwrap_or("").to_string();
    }

    pub fn navigate_to(&mut self, fragment: WikiLinkFragment) {
        self.pending_navigation = Some(fragment);
    }

    pub fn clear_pending_navigation(&mut self) {
        self.pending_navigation = None;
    }

    pub fn navigate_to_position(&mut self, path: String, line_number: usize, column_utf16: usize) {
        self.pending_search_position = Some(SearchPosition {
            path,
            line_number: line_number.max(1),
            column_utf16,
        });
    }

    pub fn clear_pending_search_position(&mut self) {
        self.pending_search_position = None;
    }

    fn initial_mode_for(
        &self,
        path: &str,
        file_kind: Option<DocumentFileKind>,
        read_only: bool,
    ) -> EditorMode {
        if read_only {
            return EditorMode::View;
        }
        match file_kind {
            Some(
                DocumentFileKind::Image
                | DocumentFileKind::Audio
                | DocumentFileKind::Video
                | DocumentFileKind::Pdf,
            ) => EditorMode::View,
            Some(DocumentFileKind::TextSource) => {
                if is_html_file_path(Some(path)) {
                    EditorMode::View
                } else {
                    EditorMode::EditSource
                }
            }
            Some(DocumentFileKind::Markdown) | None => self.last_markdown_mode,
        }
    }

    /// Enforce mode transition rules for Markdown, standalone HTML, PDF, media, text-source, and read-only files.
    pub fn set_mode(&mut self, mode: EditorMode) -> bool {
        if self.file_kind.is_some_and(DocumentFileKind::is_media)
            || self.file_kind == Some(DocumentFileKind::Pdf)
        {
            if mode != EditorMode::View {
                return false;
            }
            self.mode = EditorMode::View;
            return true;
        }
        if self.file_kind == Some(DocumentFileKind::TextSource) {
            if is_html_file_path(self.open_file_path.as_deref()) {
                if mode != EditorMode::View && mode != EditorMode::EditSource {
                    return false;
                }
                if self.is_read_only && mode != EditorMode::View {
                    return false;
                }
                self.mode = mode;
                self.last_html_mode = mode;
                return true;
            }
            if mode != EditorMode::EditSource {
                return false;
            }
        }
        if self.is_read_only && mode != EditorMode::View {
            return false;
        }
        self.mode = mode;
        if self.file_kind != Some(DocumentFileKind::TextSource) {
            self.last_markdown_mode = mode;
        }
        true
    }

    /// Open a document from disk after flushing any currently dirty document.
    pub fn open_file(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        path: &str,
        entry_id: Option<String>,
        read_only: bool,
    ) -> Result<bool, String> {
        Ok(self
            .open_file_returning_snapshot(services, ui_state, path, entry_id, read_only)?
            .is_some())
    }

    /// Open a document from disk after flushing any dirty document, returning its loaded `FileSnapshot`.
    pub fn open_file_returning_snapshot(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        path: &str,
        entry_id: Option<String>,
        read_only: bool,
    ) -> Result<Option<FileSnapshot>, String> {
        self.open_request_seq = self.open_request_seq.saturating_add(1);
        let request_seq = self.open_request_seq;

        if self.open_file_path.is_some()
            && self.is_dirty
            && !self.is_read_only
            && let Err(error) = self.save_file(services, ui_state, None)
        {
            self.error = Some(error);
            return Ok(None);
        }
        if request_seq != self.open_request_seq {
            return Ok(None);
        }

        let generation = self.generation;
        let snapshot = match services::read_file(services, path.to_string()) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let formatted = format_safety_error(&error);
                if self.open_file_path.is_none()
                    || paths_equal(self.open_file_path.as_deref(), Some(path))
                {
                    self.error = Some(formatted.clone());
                }
                return Err(formatted);
            }
        };

        if generation != self.generation || request_seq != self.open_request_seq {
            return Ok(None);
        }

        if !self.flush_pending_save(services, ui_state) {
            return Ok(None);
        }

        let cached_copy = snapshot.clone();
        self.apply_opened_snapshot(path, entry_id, snapshot, read_only, generation + 1);
        Ok(Some(cached_copy))
    }

    /// Open a document immediately from an in-memory cached `FileSnapshot` after flushing any dirty document.
    pub fn open_file_from_snapshot(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        path: &str,
        entry_id: Option<String>,
        snapshot: FileSnapshot,
        read_only: bool,
    ) -> Result<bool, String> {
        self.open_request_seq = self.open_request_seq.saturating_add(1);
        let request_seq = self.open_request_seq;

        if self.open_file_path.is_some()
            && self.is_dirty
            && !self.is_read_only
            && let Err(error) = self.save_file(services, ui_state, None)
        {
            self.error = Some(error);
            return Ok(false);
        }
        if request_seq != self.open_request_seq {
            return Ok(false);
        }

        let generation = self.generation;
        if !self.flush_pending_save(services, ui_state) {
            return Ok(false);
        }
        if generation != self.generation || request_seq != self.open_request_seq {
            return Ok(false);
        }

        self.apply_opened_snapshot(path, entry_id, snapshot, read_only, generation + 1);
        Ok(true)
    }

    fn apply_opened_snapshot(
        &mut self,
        path: &str,
        entry_id: Option<String>,
        snapshot: FileSnapshot,
        read_only: bool,
        next_generation: u64,
    ) {
        let next_file_kind = snapshot
            .file_kind
            .as_deref()
            .and_then(DocumentFileKind::from_wire)
            .or_else(|| DocumentFileKind::classify_path(path));
        let effective_read_only = read_only || next_file_kind == Some(DocumentFileKind::Pdf);
        let next_mode = self.initial_mode_for(path, next_file_kind, effective_read_only);

        self.open_file_path = Some(path.to_string());
        self.open_entry_id = entry_id;
        self.open_file_content = snapshot.content.clone();
        self.current_content = snapshot.content;
        self.is_dirty = false;
        self.is_read_only = effective_read_only;
        self.mode = next_mode;
        self.is_saving = false;
        self.version_token = snapshot.version_token;
        self.revision = 0;
        self.file_kind = next_file_kind;
        self.recovery_session_id = uuid::Uuid::new_v4().to_string();
        self.generation = next_generation;
        self.error = None;
        self.save_notice = None;
        self.conflict_kind = None;
        self.save_queue.clear();
        self.committed_tokens.clear();
    }

    /// Prepare session for an async FolderRef readiness check, incrementing generation to fence stale reads.
    pub fn begin_folder_ref_snapshot(&mut self) -> u64 {
        self.open_request_seq = self.open_request_seq.saturating_add(1);
        self.generation = self.generation.saturating_add(1);
        self.open_file_path = None;
        self.open_entry_id = None;
        self.open_file_content.clear();
        self.current_content.clear();
        self.is_dirty = false;
        self.is_read_only = false;
        self.is_saving = false;
        self.error = None;
        self.save_notice = None;
        self.conflict_kind = None;
        self.pending_navigation = None;
        self.pending_search_position = None;
        self.pending_selection = None;
        self.version_token.clear();
        self.revision = 0;
        self.file_kind = None;
        self.last_html_mode = EditorMode::View;
        self.recovery_session_id.clear();
        self.save_queue.clear();
        self.committed_tokens.clear();
        self.generation
    }

    /// Commit a validated FolderRef snapshot if the generation still matches.
    pub fn commit_folder_ref_snapshot(
        &mut self,
        path: &str,
        entry_id: Option<String>,
        snapshot: FileSnapshot,
        expected_generation: u64,
        read_only: bool,
    ) -> bool {
        if expected_generation != self.generation {
            return false;
        }
        self.apply_opened_snapshot(path, entry_id, snapshot, read_only, expected_generation);
        true
    }

    /// Record local content edit, mark dirty, and persist/clear the editor recovery draft.
    pub fn update_content(&mut self, ui_state: &UiStateStore, content: String) {
        if self.is_read_only || self.file_kind.is_some_and(DocumentFileKind::is_media) {
            return;
        }
        self.revision = self.revision.saturating_add(1);
        self.is_dirty = content != self.open_file_content;
        self.current_content = content;

        let Some(path) = self.open_file_path.clone() else {
            return;
        };
        if self.recovery_session_id.is_empty() || self.recovery_collection_id.is_empty() {
            return;
        }
        if !self.is_dirty {
            let _ =
                ui_state.clear_editor_recovery_draft(&path, &self.recovery_session_id, u64::MAX);
            return;
        }
        let entry_id = self.open_entry_id.clone().unwrap_or_else(|| path.clone());
        let draft = EditorRecoveryDraft {
            id: make_recovery_draft_id(&self.recovery_collection_id, &entry_id, &path),
            collection_id: self.recovery_collection_id.clone(),
            entry_id,
            path,
            base_version_token: self.version_token.clone(),
            content: self.current_content.clone(),
            revision: self.revision,
            session_id: self.recovery_session_id.clone(),
            updated_at: chrono::Utc::now().timestamp_millis(),
        };
        let _ = ui_state.upsert_editor_recovery_draft(draft);
    }

    fn current_save_snapshot(
        &self,
        precondition: Option<WritePrecondition>,
    ) -> Option<SaveSnapshot> {
        let path = self.open_file_path.as_ref()?;
        if self.is_read_only
            || !self.is_dirty
            || self.file_kind.is_some_and(DocumentFileKind::is_media)
        {
            return None;
        }
        Some(SaveSnapshot {
            path: path.clone(),
            generation: self.generation,
            revision: self.revision,
            content: self.current_content.clone(),
            expected_token: self.version_token.clone(),
            precondition,
            recovery_session_id: self.recovery_session_id.clone(),
        })
    }

    fn enqueue_snapshot(&mut self, snapshot: SaveSnapshot) {
        if self
            .active_save_snapshot
            .as_ref()
            .is_some_and(|active| active.same_identity(&snapshot))
        {
            return;
        }
        self.save_queue.retain(|queued| {
            queued.path != snapshot.path || queued.generation != snapshot.generation
        });
        self.save_queue.push_back(snapshot);
    }

    fn record_committed_token(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        self.committed_tokens.push_back(token.to_string());
        while self.committed_tokens.len() > MAX_COMMITTED_TOKEN_HISTORY {
            self.committed_tokens.pop_front();
        }
    }

    /// Execute the serialized CAS save queue using BLAKE3 preconditions.
    pub fn save_file(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        precondition: Option<WritePrecondition>,
    ) -> Result<SaveOutcome, String> {
        let is_explicit_overwrite =
            matches!(precondition, Some(WritePrecondition::Overwrite { .. }));
        if self.conflict_kind.is_some() && !is_explicit_overwrite {
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "Resolve the current conflict before saving".into()));
        }
        let Some(snapshot) = self.current_save_snapshot(precondition) else {
            return Ok(SaveOutcome {
                written: false,
                version_token: self.version_token.clone(),
                warnings: Vec::new(),
            });
        };

        self.enqueue_snapshot(snapshot);
        self.is_saving = true;
        self.save_notice = None;
        self.error = None;
        if is_explicit_overwrite {
            self.conflict_kind = None;
        }

        let drain_result = self.drain_save_queue(services, ui_state);
        self.is_saving = false;
        drain_result
    }

    fn drain_save_queue(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
    ) -> Result<SaveOutcome, String> {
        let mut last_persisted_token: Option<String> = None;
        let mut last_warnings: Vec<String> = Vec::new();
        let mut wrote_any = false;

        while let Some(mut snapshot) = self.save_queue.pop_front() {
            if let Some(ref chained) = last_persisted_token
                && self.open_file_path.as_deref() == Some(snapshot.path.as_str())
            {
                snapshot.expected_token = chained.clone();
                snapshot.precondition = Some(WritePrecondition::Version {
                    token: chained.clone(),
                });
            }
            self.active_save_snapshot = Some(snapshot.clone());

            let precondition =
                snapshot
                    .precondition
                    .clone()
                    .unwrap_or_else(|| WritePrecondition::Version {
                        token: snapshot.expected_token.clone(),
                    });
            let conflict_epoch_at_start = self.filesystem_conflict_epoch;
            let write_result = services::write_file(
                services,
                snapshot.path.clone(),
                snapshot.content.clone(),
                precondition,
            );

            match write_result {
                Ok(receipt) => {
                    wrote_any = true;
                    let persisted_token = receipt.version_token.clone();
                    self.record_committed_token(&persisted_token);
                    last_persisted_token = Some(persisted_token.clone());

                    if self.filesystem_conflict_epoch != conflict_epoch_at_start
                        && snapshot.generation == self.generation
                        && self.open_file_path.as_deref() == Some(snapshot.path.as_str())
                    {
                        if let Ok(current_disk) =
                            services::read_file(services, snapshot.path.clone())
                            && current_disk.version_token != persisted_token
                        {
                            self.open_file_content = current_disk.content;
                            self.is_dirty = self.current_content != self.open_file_content;
                            self.version_token = if current_disk.version_token.is_empty() {
                                persisted_token
                            } else {
                                current_disk.version_token
                            };
                            let message = "external_change_conflict: the file changed while the save was completing; the draft was retained".to_string();
                            self.error = Some(message.clone());
                            self.conflict_kind = Some(DocumentConflictKind::File);
                            self.active_save_snapshot = None;
                            return Err(message);
                        }
                        if self.conflict_kind == Some(DocumentConflictKind::File) {
                            self.error = None;
                            self.save_notice = None;
                            self.conflict_kind = None;
                        }
                    }

                    let _ = ui_state.clear_editor_recovery_draft(
                        &snapshot.path,
                        &snapshot.recovery_session_id,
                        snapshot.revision,
                    );

                    last_warnings = apply_post_commit_receipt(self, &snapshot, &receipt);

                    // Save barrier: if edits arrived mid-drain and no metadata conflict is active, re-enqueue.
                    if self.conflict_kind != Some(DocumentConflictKind::Metadata)
                        && let Some(latest) = self.current_save_snapshot(None)
                    {
                        self.enqueue_snapshot(latest);
                    }
                    self.active_save_snapshot = None;
                }
                Err(safety_error) => {
                    self.active_save_snapshot = None;
                    if let Some(latest) = self.current_save_snapshot(None)
                        && !self
                            .save_queue
                            .iter()
                            .any(|queued| queued.same_identity(&latest))
                    {
                        self.save_queue.push_front(latest);
                    }
                    let formatted = format_safety_error(&safety_error);
                    self.error = Some(formatted.clone());
                    if safety_error.code == "external_change_conflict" {
                        self.conflict_kind = Some(DocumentConflictKind::File);
                    }
                    return Err(formatted);
                }
            }
        }

        Ok(SaveOutcome {
            written: wrote_any,
            version_token: last_persisted_token.unwrap_or_else(|| self.version_token.clone()),
            warnings: last_warnings,
        })
    }

    /// Flush any dirty draft to disk; returns `true` iff clean and error-free.
    pub fn flush_pending_save(&mut self, services: &AppServices, ui_state: &UiStateStore) -> bool {
        if !self.is_dirty || self.is_read_only {
            return true;
        }
        match self.save_file(services, ui_state, None) {
            Ok(_) => self.error.is_none() && !self.is_dirty,
            Err(_) => false,
        }
    }

    /// Close the active document, flushing dirty edits unless `discard == true`.
    pub fn close_file(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        discard: bool,
    ) -> bool {
        let closing_path = self.open_file_path.clone();
        let closing_session = self.recovery_session_id.clone();
        self.open_request_seq = self.open_request_seq.saturating_add(1);

        if self.is_dirty
            && !self.is_read_only
            && !discard
            && self.save_file(services, ui_state, None).is_err()
        {
            return false;
        }

        if discard
            && let Some(ref path) = closing_path
            && !closing_session.is_empty()
        {
            let _ = ui_state.clear_editor_recovery_draft(path, &closing_session, u64::MAX);
        }

        self.open_file_path = None;
        self.open_entry_id = None;
        self.open_file_content.clear();
        self.current_content.clear();
        self.is_dirty = false;
        self.is_read_only = false;
        self.mode = EditorMode::EditRender;
        self.is_saving = false;
        self.error = None;
        self.save_notice = None;
        self.conflict_kind = None;
        self.pending_navigation = None;
        self.pending_search_position = None;
        self.pending_selection = None;
        self.version_token.clear();
        self.generation = self.generation.saturating_add(1);
        self.revision = 0;
        self.file_kind = None;
        self.last_html_mode = EditorMode::View;
        self.recovery_session_id.clear();
        self.save_queue.clear();
        self.committed_tokens.clear();
        true
    }

    /// Discard local draft & conflicts and reload fresh content from disk.
    pub fn reload_and_discard(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
    ) -> Result<bool, String> {
        let Some(path) = self.open_file_path.clone() else {
            return Ok(true);
        };
        let snapshot = match services::read_file(services, path.clone()) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let formatted = format_safety_error(&error);
                self.error = Some(formatted.clone());
                return Err(formatted);
            }
        };
        self.save_queue.clear();
        if !self.recovery_session_id.is_empty() {
            let _ =
                ui_state.clear_editor_recovery_draft(&path, &self.recovery_session_id, u64::MAX);
        }
        self.open_file_content = snapshot.content.clone();
        self.current_content = snapshot.content;
        self.version_token = snapshot.version_token;
        self.is_dirty = false;
        self.error = None;
        self.save_notice = None;
        self.conflict_kind = None;
        self.generation = self.generation.saturating_add(1);
        self.revision = 0;
        self.recovery_session_id = uuid::Uuid::new_v4().to_string();
        self.committed_tokens.clear();
        Ok(true)
    }

    /// Explicitly overwrite external changes only if the disk token still matches the reviewed token.
    pub fn overwrite_external_version(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        compared_disk_token: &str,
    ) -> Result<bool, String> {
        let Some(path) = self.open_file_path.clone() else {
            return Ok(false);
        };
        if !self.is_dirty
            || self.is_read_only
            || self.is_saving
            || self.conflict_kind != Some(DocumentConflictKind::File)
        {
            return Ok(false);
        }
        let disk = services::read_file(services, path.clone()).map_err(|error| {
            let formatted = format_safety_error(&error);
            self.error = Some(formatted.clone());
            formatted
        })?;
        if disk.version_token != compared_disk_token {
            let msg = "external_change_conflict: the file changed again after comparison; compare the current versions before overwriting".to_string();
            self.error = Some(msg.clone());
            return Err(msg);
        }
        if disk.version_token.is_empty() {
            let msg = "external_change_conflict: the current disk version has no version token; the draft was retained".to_string();
            self.error = Some(msg.clone());
            return Err(msg);
        }

        let current_generation = self.generation;
        self.save_queue
            .retain(|queued| queued.path != path || queued.generation != current_generation);
        self.version_token = disk.version_token.clone();
        self.error = None;
        self.save_notice = None;
        self.conflict_kind = None;

        self.save_file(
            services,
            ui_state,
            Some(WritePrecondition::Overwrite {
                observed_disk_token: disk.version_token,
            }),
        )?;
        Ok(!self.is_dirty && self.error.is_none())
    }

    /// Save a copy of the current buffer to a brand-new exclusive file path.
    pub fn save_draft_copy(
        &mut self,
        services: &AppServices,
        destination_path: &str,
    ) -> Result<DocumentWriteReceipt, String> {
        services::create_file(
            services,
            destination_path.to_string(),
            self.current_content.clone(),
        )
        .map_err(|error| {
            let formatted = format_safety_error(&error);
            self.error = Some(formatted.clone());
            formatted
        })
    }

    /// Classify an incoming filesystem change event for `path` (filtering own writes vs external edits).
    pub fn handle_filesystem_change(
        &mut self,
        services: &AppServices,
        path: &str,
    ) -> FilesystemChangeAction {
        if !paths_equal(self.open_file_path.as_deref(), Some(path)) {
            return FilesystemChangeAction::Ignore;
        }

        let snapshot = match services::read_file(services, path.to_string()) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                if self.is_dirty || self.is_saving {
                    if self.is_saving {
                        self.filesystem_conflict_epoch =
                            self.filesystem_conflict_epoch.saturating_add(1);
                    }
                    self.error = Some(
                        "external_change_conflict: file changed outside the app; the current version could not be read, so the draft was retained".into(),
                    );
                    self.conflict_kind = Some(DocumentConflictKind::File);
                    return FilesystemChangeAction::Conflict;
                }
                self.error = Some(format_safety_error(&error));
                return FilesystemChangeAction::Ignore;
            }
        };

        // Own-write filter #1: matches active in-flight write
        if self.active_save_snapshot.as_ref().is_some_and(|active| {
            paths_equal(Some(&active.path), Some(path))
                && active.generation == self.generation
                && active.content == snapshot.content
        }) {
            return FilesystemChangeAction::Ignore;
        }

        // Own-write filter #2: matches current or recently committed BLAKE3 token
        if !snapshot.version_token.is_empty()
            && (snapshot.version_token == self.version_token
                || self
                    .committed_tokens
                    .iter()
                    .any(|token| token == &snapshot.version_token))
        {
            return FilesystemChangeAction::Ignore;
        }

        // Own-write filter #3: fallback content equality when clean
        if snapshot.version_token.is_empty()
            && snapshot.content == self.open_file_content
            && !self.is_dirty
        {
            return FilesystemChangeAction::Ignore;
        }

        if self.is_dirty || self.is_saving {
            if self.is_saving {
                self.filesystem_conflict_epoch = self.filesystem_conflict_epoch.saturating_add(1);
            }
            self.error = Some(
                "external_change_conflict: file changed outside the app; use Reload and discard local draft or overwrite the version currently on disk".into(),
            );
            self.conflict_kind = Some(DocumentConflictKind::File);
            return FilesystemChangeAction::Conflict;
        }

        FilesystemChangeAction::ReloadClean
    }

    /// Apply collection metadata entry deltas to preserve open-file continuity or flag metadata conflict.
    pub fn apply_metadata_continuity(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        selected_entry_id: Option<&str>,
        changes: &[MetadataEntryDelta],
    ) -> bool {
        let Some(selected_id) = selected_entry_id else {
            return true;
        };
        let mut next_path = self.open_file_path.clone();
        let mut should_close = false;

        for change in changes {
            if change.entry_id != selected_id {
                continue;
            }
            match change.kind {
                MetadataDeltaKind::Updated => {
                    if let Some(ref updated_path) = change.path
                        && self.open_file_path.is_some()
                    {
                        if self.is_dirty {
                            self.error = Some(
                                "metadata_conflict: collection metadata changed while a local draft is open; reload before switching entries".into(),
                            );
                            self.conflict_kind = Some(DocumentConflictKind::Metadata);
                            return false;
                        }
                        next_path = Some(updated_path.clone());
                    }
                }
                MetadataDeltaKind::Removed => {
                    if self.is_dirty {
                        self.error = Some(
                            "metadata_conflict: collection metadata changed while a local draft is open; reload before switching entries".into(),
                        );
                        self.conflict_kind = Some(DocumentConflictKind::Metadata);
                        return false;
                    }
                    should_close = true;
                }
                MetadataDeltaKind::Added => {}
            }
        }

        if let Some(updated_path) = next_path
            && self.open_file_path.as_deref() != Some(updated_path.as_str())
            && !self.is_dirty
        {
            self.open_file_path = Some(updated_path);
        }
        if should_close {
            return self.close_file(services, ui_state, false);
        }
        true
    }

    /// Load recovery drafts from `UiStateStore`, pruning drafts that already match disk byte-for-byte.
    pub fn list_pending_recovery_drafts(
        services: &AppServices,
        ui_state: &UiStateStore,
    ) -> Vec<EditorRecoveryDraft> {
        let stored = ui_state.list_editor_recovery_drafts();
        let mut pending = Vec::new();
        for draft in stored {
            match services::read_file(services, draft.path.clone()) {
                Ok(disk)
                    if disk.version_token == draft.base_version_token
                        && disk.content == draft.content =>
                {
                    let _ = ui_state.remove_editor_recovery_draft(&draft.id);
                }
                _ => pending.push(draft),
            }
        }
        pending
    }

    /// Restore a persisted recovery draft into the session, flagging a conflict if disk diverged.
    pub fn restore_recovered_draft(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        draft: &EditorRecoveryDraft,
        entry_id: Option<String>,
    ) -> Result<bool, String> {
        if !self.flush_pending_save(services, ui_state) {
            return Ok(false);
        }

        let (disk, read_error) = match services::read_file(services, draft.path.clone()) {
            Ok(snapshot) => (Some(snapshot), None),
            Err(error) => (None, Some(error)),
        };

        let conflict = match &disk {
            None => true,
            Some(snapshot) => {
                draft.base_version_token.is_empty()
                    || snapshot.version_token != draft.base_version_token
            }
        };
        let error_message = match (&disk, &read_error) {
            (None, Some(err)) => Some(format!(
                "recovered_file_missing: the original file is unavailable; the recovered draft is preserved. {}",
                format_safety_error(err)
            )),
            (None, None) => Some(
                "recovered_file_missing: the original file is unavailable; the recovered draft is preserved.".into(),
            ),
            (Some(_), _) if conflict => Some(
                "external_change_conflict: the file changed since this draft was recovered; compare versions or save a copy".into(),
            ),
            _ => None,
        };

        let next_file_kind = disk
            .as_ref()
            .and_then(|s| s.file_kind.as_deref())
            .and_then(DocumentFileKind::from_wire)
            .or_else(|| DocumentFileKind::classify_path(&draft.path));

        let disk_content = disk.as_ref().map(|s| s.content.clone()).unwrap_or_default();
        let disk_token = disk
            .as_ref()
            .map(|s| s.version_token.clone())
            .unwrap_or_default();

        self.open_file_path = Some(draft.path.clone());
        self.open_entry_id = entry_id.or_else(|| Some(draft.entry_id.clone()));
        self.open_file_content = disk_content.clone();
        self.current_content = draft.content.clone();
        self.is_dirty = draft.content != disk_content;
        self.is_read_only = false;
        self.mode = if next_file_kind == Some(DocumentFileKind::Pdf) {
            EditorMode::View
        } else if next_file_kind == Some(DocumentFileKind::TextSource) {
            if is_html_file_path(Some(&draft.path)) {
                EditorMode::View
            } else {
                EditorMode::EditSource
            }
        } else {
            EditorMode::EditRender
        };
        self.is_saving = false;
        self.error = error_message;
        self.save_notice = None;
        self.conflict_kind = if conflict {
            Some(DocumentConflictKind::File)
        } else {
            None
        };
        self.pending_navigation = None;
        self.pending_search_position = None;
        self.pending_selection = None;
        self.version_token = disk_token;
        self.generation = self.generation.saturating_add(1);
        self.revision = draft.revision.saturating_add(1);
        self.file_kind = next_file_kind;
        self.recovery_session_id = draft.session_id.clone();
        self.recovery_collection_id = draft.collection_id.clone();
        self.save_queue.clear();

        if !conflict {
            let mut updated = draft.clone();
            updated.revision = self.revision;
            updated.updated_at = chrono::Utc::now().timestamp_millis();
            let _ = ui_state.upsert_editor_recovery_draft(updated);
        }
        Ok(true)
    }

    pub fn discard_recovered_draft(ui_state: &UiStateStore, draft_id: &str) -> Result<(), String> {
        ui_state.remove_editor_recovery_draft(draft_id)
    }
}

fn apply_post_commit_receipt(
    session: &mut DocumentSession,
    snapshot: &SaveSnapshot,
    receipt: &DocumentWriteReceipt,
) -> Vec<String> {
    let warnings: Vec<String> = receipt
        .warnings
        .iter()
        .map(|warning| warning.message.clone())
        .collect();
    if snapshot.generation == session.generation
        && session.open_file_path.as_deref() == Some(snapshot.path.as_str())
    {
        let retained_conflict = if session.conflict_kind == Some(DocumentConflictKind::Metadata) {
            Some(DocumentConflictKind::Metadata)
        } else {
            None
        };
        session.open_file_content = snapshot.content.clone();
        session.is_dirty = session.current_content != snapshot.content;
        session.version_token = receipt.version_token.clone();
        session.save_notice = if warnings.is_empty() {
            None
        } else {
            Some(format!("Saved successfully. {}", warnings.join(" ")))
        };
        session.conflict_kind = retained_conflict;
    }
    warnings
}

fn format_safety_error(error: &SafetyError) -> String {
    format!("{}: {}", error.code, error.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BackendRuntime;
    use tauri_app_lib::platform_paths::AppPaths;

    #[test]
    fn open_edit_save_and_own_write_filtering_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let note_path = temp.path().join("hello.md");
        std::fs::write(&note_path, "# Hello\n").unwrap();
        let path_str = note_path.to_string_lossy().into_owned();

        let mut session = DocumentSession::new();
        session.set_recovery_collection_id(Some("col-1"));

        assert!(
            session
                .open_file(
                    &runtime.services,
                    &runtime.ui_state_store,
                    &path_str,
                    Some("entry-1".into()),
                    false,
                )
                .unwrap()
        );
        assert_eq!(session.file_kind, Some(DocumentFileKind::Markdown));
        assert_eq!(session.mode, EditorMode::EditRender);
        assert!(!session.is_dirty);

        session.update_content(&runtime.ui_state_store, "# Hello\nUpdated body\n".into());
        assert!(session.is_dirty);
        assert_eq!(
            runtime.ui_state_store.list_editor_recovery_drafts().len(),
            1
        );

        let outcome = session
            .save_file(&runtime.services, &runtime.ui_state_store, None)
            .unwrap();
        assert!(outcome.written);
        assert!(!session.is_dirty);
        assert_eq!(session.save_status(), SaveStatusKind::Saved);
        assert!(
            runtime
                .ui_state_store
                .list_editor_recovery_drafts()
                .is_empty()
        );

        // Own write arriving from filesystem watcher must be ignored.
        assert_eq!(
            session.handle_filesystem_change(&runtime.services, &path_str),
            FilesystemChangeAction::Ignore
        );
    }

    #[test]
    fn html_and_text_source_mode_rules_enforced() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();

        let html_path = temp.path().join("preview.html");
        std::fs::write(&html_path, "<h1>Preview</h1>").unwrap();
        let html_str = html_path.to_string_lossy().into_owned();

        let mut session = DocumentSession::new();
        session
            .open_file(
                &runtime.services,
                &runtime.ui_state_store,
                &html_str,
                None,
                false,
            )
            .unwrap();
        assert_eq!(session.file_kind, Some(DocumentFileKind::TextSource));
        assert_eq!(session.mode, EditorMode::View);
        assert!(session.is_html_preview());
        // EditRender is disallowed for standalone HTML.
        assert!(!session.set_mode(EditorMode::EditRender));
        assert!(session.set_mode(EditorMode::EditSource));
        assert!(session.set_mode(EditorMode::View));

        let rs_path = temp.path().join("main.rs");
        std::fs::write(&rs_path, "fn main() {}\n").unwrap();
        let rs_str = rs_path.to_string_lossy().into_owned();
        session
            .open_file(
                &runtime.services,
                &runtime.ui_state_store,
                &rs_str,
                None,
                false,
            )
            .unwrap();
        assert_eq!(session.file_kind, Some(DocumentFileKind::TextSource));
        assert_eq!(session.mode, EditorMode::EditSource);
        assert!(!session.set_mode(EditorMode::EditRender));
    }

    #[test]
    fn external_change_conflict_retains_draft_and_supports_overwrite_or_reload() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let note_path = temp.path().join("conflict.md");
        std::fs::write(&note_path, "original").unwrap();
        let path_str = note_path.to_string_lossy().into_owned();

        let mut session = DocumentSession::new();
        session
            .open_file(
                &runtime.services,
                &runtime.ui_state_store,
                &path_str,
                None,
                false,
            )
            .unwrap();
        session.update_content(&runtime.ui_state_store, "local draft".into());

        // External process modifies disk.
        std::fs::write(&note_path, "external edit").unwrap();
        assert_eq!(
            session.handle_filesystem_change(&runtime.services, &path_str),
            FilesystemChangeAction::Conflict
        );
        assert_eq!(session.conflict_kind, Some(DocumentConflictKind::File));
        assert!(session.is_dirty);

        // Normal save is blocked until resolved.
        assert!(
            session
                .save_file(&runtime.services, &runtime.ui_state_store, None)
                .is_err()
        );

        // Overwrite with stale token is rejected.
        assert!(
            session
                .overwrite_external_version(
                    &runtime.services,
                    &runtime.ui_state_store,
                    "wrong-token"
                )
                .is_err()
        );

        // Overwrite with observed disk token succeeds.
        let disk = services::read_file(&runtime.services, path_str.clone()).unwrap();
        assert!(
            session
                .overwrite_external_version(
                    &runtime.services,
                    &runtime.ui_state_store,
                    &disk.version_token,
                )
                .unwrap()
        );
        assert!(!session.is_dirty);
        assert_eq!(std::fs::read_to_string(&note_path).unwrap(), "local draft");
    }

    #[test]
    fn missing_parent_retains_dirty_draft_and_recovery_restores_cleanly() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let folder = temp.path().join("vanishing");
        std::fs::create_dir_all(&folder).unwrap();
        let note_path = folder.join("note.md");
        std::fs::write(&note_path, "v1").unwrap();
        let path_str = note_path.to_string_lossy().into_owned();

        let mut session = DocumentSession::new();
        session.set_recovery_collection_id(Some("col-1"));
        session
            .open_file(
                &runtime.services,
                &runtime.ui_state_store,
                &path_str,
                Some("e1".into()),
                false,
            )
            .unwrap();
        session.update_content(&runtime.ui_state_store, "unsaved v2".into());

        // Remove parent folder so save fails with parent_missing.
        std::fs::remove_dir_all(&folder).unwrap();
        let err = session
            .save_file(&runtime.services, &runtime.ui_state_store, None)
            .unwrap_err();
        assert!(err.contains("parent_missing"), "unexpected error: {err}");
        assert!(session.is_dirty);

        // Recovery draft remains available and restores with conflict flag because file is missing.
        let pending = DocumentSession::list_pending_recovery_drafts(
            &runtime.services,
            &runtime.ui_state_store,
        );
        assert_eq!(pending.len(), 1);

        let mut fresh = DocumentSession::new();
        assert!(
            fresh
                .restore_recovered_draft(
                    &runtime.services,
                    &runtime.ui_state_store,
                    &pending[0],
                    None,
                )
                .unwrap()
        );
        assert_eq!(fresh.current_content, "unsaved v2");
        assert_eq!(fresh.conflict_kind, Some(DocumentConflictKind::File));
        assert!(
            fresh
                .error
                .as_deref()
                .is_some_and(|msg| msg.contains("recovered_file_missing"))
        );
    }

    #[test]
    fn post_commit_receipt_warnings_set_dismissible_save_notice_and_advance_state() {
        let mut session = DocumentSession::new();
        session.open_file_path = Some("/notes/warn.md".into());
        session.current_content = "updated".into();
        session.is_dirty = true;
        session.generation = 3;

        let snapshot = SaveSnapshot {
            path: "/notes/warn.md".into(),
            generation: 3,
            revision: 1,
            content: "updated".into(),
            expected_token: "old-token".into(),
            precondition: None,
            recovery_session_id: "sess".into(),
        };
        let receipt = DocumentWriteReceipt {
            version_token: "new-token".into(),
            warnings: vec![
                tauri_app_lib::repositories::documents::DocumentWriteWarning {
                    code: "backup_cleanup_failed".into(),
                    message: "Backup cleanup failed".into(),
                },
            ],
        };

        let warnings = apply_post_commit_receipt(&mut session, &snapshot, &receipt);
        assert_eq!(warnings, vec!["Backup cleanup failed"]);
        assert!(!session.is_dirty);
        assert_eq!(session.version_token, "new-token");
        assert_eq!(session.save_status(), SaveStatusKind::Warning);
        assert!(
            session
                .save_notice
                .as_deref()
                .is_some_and(|n| n.contains("Saved successfully."))
        );
        session.dismiss_save_notice();
        assert_eq!(session.save_status(), SaveStatusKind::Saved);
    }

    #[test]
    fn opening_pdf_sets_read_only_view_mode_without_utf8_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(dir.path().join("app"))).unwrap();
        let pdf_path = dir.path().join("guide.pdf");
        let raw_bytes: &[u8] = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n\x00stream\n%%EOF\n";
        std::fs::write(&pdf_path, raw_bytes).unwrap();

        let mut session = DocumentSession::new();
        let opened = session
            .open_file(
                &runtime.services,
                &runtime.ui_state_store,
                &pdf_path.to_string_lossy(),
                Some("pdf-entry-1".into()),
                false,
            )
            .expect("opening PDF in DocumentSession must succeed");
        assert!(opened);
        assert_eq!(session.file_kind, Some(DocumentFileKind::Pdf));
        assert!(session.is_pdf());
        assert!(session.is_read_only);
        assert_eq!(session.mode, EditorMode::View);
        assert!(session.current_content.is_empty());
        assert!(!session.set_mode(EditorMode::EditSource));
        assert!(!session.set_mode(EditorMode::EditRender));
        assert!(session.set_mode(EditorMode::View));
    }
}
