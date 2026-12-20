use crate::platform::{QuickNoteJournalEntry, QuickNoteRecoveryDraft, UiStateStore};
use crate::types::QuickNoteSaveStatus;
use std::time::{Duration, Instant};
use tauri_app_lib::repositories::quick_notes::{
    DeleteQuickNoteResult, QuickNote, QuickNoteRepository, QuickNoteSummary, WriteQuickNoteResult,
};

/// Debounced autosave delay matching `src/features/quickNotes/application.ts`.
pub const QUICK_NOTE_DEBOUNCE_MS: u64 = 200;

/// Lineage replay classification matching `recoveryRelation` in `recoveryJournal.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryRelation {
    Base,
    OwnCommit,
    Committed,
    Conflict,
}

/// Derive Quick Note display title: trimmed title, else first non-empty trimmed line, else `"Untitled"`.
pub fn quick_note_display_title(title: Option<&str>, content: &str) -> String {
    if let Some(t) = title.filter(|value| !value.trim().is_empty()) {
        return t.to_string();
    }
    content
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
        .unwrap_or_else(|| "Untitled".to_string())
}

/// Exact 5-rule lineage replay check (`DEC-021`).
pub fn classify_recovery_relation(
    draft: &QuickNoteRecoveryDraft,
    native: &QuickNote,
) -> RecoveryRelation {
    if native.id != draft.note_id {
        return RecoveryRelation::Conflict;
    }
    if native.write_id == draft.operation_id
        && native.content == draft.content
        && native.title == draft.title
    {
        return RecoveryRelation::Committed;
    }
    if native.revision == draft.base_revision {
        return RecoveryRelation::Base;
    }
    if native.revision == draft.base_revision.saturating_add(1)
        && draft
            .pending_write_id
            .as_deref()
            .is_some_and(|pending| pending == native.write_id)
    {
        return RecoveryRelation::OwnCommit;
    }
    RecoveryRelation::Conflict
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickNoteBlockedKind {
    Conflict,
    Missing,
}

/// Snapshot view of one active Quick Note session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickNoteSessionState {
    pub note: QuickNote,
    pub title: Option<String>,
    pub content: String,
    pub dirty: bool,
    pub saving: bool,
    pub journal_safe: bool,
    pub can_close: bool,
    pub status: QuickNoteSaveStatus,
    pub error: Option<String>,
}

/// Owns one active Quick Note with 200ms debounced CAS writes and non-evicting recovery journaling.
#[derive(Debug, Clone)]
pub struct QuickNoteSession {
    native: QuickNote,
    journal_key: String,
    draft: QuickNoteRecoveryDraft,
    dirty: bool,
    saving: bool,
    journal_safe: bool,
    disposed: bool,
    issue: Option<String>,
    blocked: Option<QuickNoteBlockedKind>,
    debounce_deadline: Option<Instant>,
}

impl QuickNoteSession {
    pub fn new(
        note: QuickNote,
        ui_state: &UiStateStore,
        recovery: Option<&QuickNoteJournalEntry>,
    ) -> Self {
        let journal_key = recovery
            .map(|entry| entry.key.clone())
            .unwrap_or_else(UiStateStore::new_quick_note_journal_key);
        let draft = recovery
            .map(|entry| entry.draft.clone())
            .unwrap_or_else(|| QuickNoteRecoveryDraft {
                version: 1,
                note_id: note.id.clone(),
                base_revision: note.revision,
                operation_id: uuid::Uuid::new_v4().to_string(),
                pending_write_id: None,
                title: note.title.clone(),
                content: note.content.clone(),
            });
        let mut session = Self {
            native: note,
            journal_key,
            draft,
            dirty: recovery.is_some(),
            saving: false,
            journal_safe: true,
            disposed: false,
            issue: None,
            blocked: None,
            debounce_deadline: None,
        };
        if recovery.is_some() {
            let current = session.native.clone();
            if session.reconcile(ui_state, Some(current)) && session.dirty {
                session.record(ui_state);
                session.schedule_debounce(Instant::now());
            }
        }
        session
    }

    pub fn state(&self) -> QuickNoteSessionState {
        let status = match self.blocked {
            Some(QuickNoteBlockedKind::Conflict) => QuickNoteSaveStatus::Conflict,
            Some(QuickNoteBlockedKind::Missing) => QuickNoteSaveStatus::Missing,
            None if self.saving => QuickNoteSaveStatus::Saving,
            None if !self.dirty => QuickNoteSaveStatus::Saved,
            None if self.issue.is_some() => QuickNoteSaveStatus::Error,
            None if self.journal_safe => QuickNoteSaveStatus::Journaled,
            None => QuickNoteSaveStatus::Unsafe,
        };
        QuickNoteSessionState {
            note: self.native.clone(),
            title: self.draft.title.clone(),
            content: self.draft.content.clone(),
            dirty: self.dirty,
            saving: self.saving,
            journal_safe: self.journal_safe,
            can_close: !self.dirty && !self.saving && self.blocked.is_none(),
            status,
            error: self.issue.clone(),
        }
    }

    pub fn is_debounce_due(&self, now: Instant) -> bool {
        self.debounce_deadline
            .is_some_and(|deadline| now >= deadline)
    }

    pub fn debounce_deadline(&self) -> Option<Instant> {
        self.debounce_deadline
    }

    fn schedule_debounce(&mut self, now: Instant) {
        self.debounce_deadline = Some(now + Duration::from_millis(QUICK_NOTE_DEBOUNCE_MS));
    }

    fn record(&mut self, ui_state: &UiStateStore) {
        match ui_state.write_quick_note_recovery(&self.journal_key, &self.draft) {
            Ok(()) => {
                self.journal_safe = true;
            }
            Err(cause) => {
                self.journal_safe = false;
                self.issue = Some(format!("Recovery is not safe yet: {cause}"));
            }
        }
    }

    fn clear_record(&mut self, ui_state: &UiStateStore) {
        match ui_state.remove_quick_note_recovery(&self.journal_key) {
            Ok(()) => {
                self.journal_safe = true;
            }
            Err(cause) => {
                self.issue = Some(format!("Saved, but recovery cleanup failed: {cause}"));
            }
        }
    }

    fn reconcile(&mut self, ui_state: &UiStateStore, current: Option<QuickNote>) -> bool {
        let Some(current) = current else {
            self.blocked = Some(QuickNoteBlockedKind::Missing);
            self.issue = Some("This note was deleted. The recovery text is retained.".into());
            return false;
        };
        match classify_recovery_relation(&self.draft, &current) {
            RecoveryRelation::Conflict => {
                self.blocked = Some(QuickNoteBlockedKind::Conflict);
                self.issue = Some(
                    "A newer native revision exists. Review both versions before replacing either."
                        .into(),
                );
                self.native = current;
                false
            }
            RecoveryRelation::Committed => {
                self.native = current;
                self.dirty = false;
                self.clear_record(ui_state);
                true
            }
            RecoveryRelation::OwnCommit => {
                self.native = current;
                self.draft.base_revision = self.native.revision;
                self.draft.pending_write_id = None;
                self.record(ui_state);
                true
            }
            RecoveryRelation::Base => {
                self.native = current;
                true
            }
        }
    }

    /// Accept user edits, write synchronously to recovery journal, and arm 200ms debounce timer.
    pub fn accept(
        &mut self,
        ui_state: &UiStateStore,
        content: String,
        title: Option<String>,
    ) -> Result<QuickNoteSessionState, String> {
        if self.disposed {
            return Err("Quick Note session is closed".into());
        }
        self.draft.title = title;
        self.draft.content = content;
        self.draft.operation_id = uuid::Uuid::new_v4().to_string();
        self.dirty = true;
        self.issue = None;
        self.record(ui_state);
        if self.blocked.is_none() {
            self.schedule_debounce(Instant::now());
        }
        Ok(self.state())
    }

    /// Execute one CAS write transaction against `QuickNoteRepository`.
    pub fn commit(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        if !self.dirty || self.disposed || self.blocked.is_some() {
            return !self.dirty && self.blocked.is_none();
        }
        self.debounce_deadline = None;
        self.saving = true;
        self.issue = None;

        let current = match repo.read(&self.native.id) {
            Ok(note) => note,
            Err(cause) => {
                self.issue = Some(cause);
                self.saving = false;
                return false;
            }
        };
        if !self.reconcile(ui_state, current) {
            self.saving = false;
            return false;
        }
        if !self.dirty {
            self.saving = false;
            return true;
        }

        let snapshot = self.draft.clone();
        // Persist acknowledgement lineage BEFORE dispatching the native SQLite transaction.
        self.draft.pending_write_id = Some(snapshot.operation_id.clone());
        self.record(ui_state);

        let write_result = repo.write(
            &self.native.id,
            self.native.revision,
            snapshot.title.clone(),
            snapshot.content.clone(),
            &snapshot.operation_id,
        );

        let succeeded = match write_result {
            Ok(WriteQuickNoteResult::Saved { note }) => {
                self.native = note;
                if self.draft.operation_id == snapshot.operation_id {
                    self.dirty = false;
                    self.clear_record(ui_state);
                } else {
                    self.draft.base_revision = self.native.revision;
                    self.draft.pending_write_id = None;
                    self.record(ui_state);
                }
                true
            }
            Ok(WriteQuickNoteResult::Stale { current }) => {
                self.blocked = Some(QuickNoteBlockedKind::Conflict);
                self.native = current;
                self.issue = Some("Native content changed. Review both versions.".into());
                false
            }
            Ok(WriteQuickNoteResult::NotFound { .. }) => {
                self.blocked = Some(QuickNoteBlockedKind::Missing);
                self.issue = Some("This note was deleted. Your draft is retained.".into());
                false
            }
            Err(cause) => {
                self.issue = Some(cause);
                false
            }
        };

        self.saving = false;
        succeeded
    }

    /// Flush all pending edits before switching notes or closing the companion window.
    pub fn flush(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        self.debounce_deadline = None;
        while self.dirty {
            if !self.commit(repo, ui_state) {
                return false;
            }
        }
        self.blocked.is_none()
    }

    pub fn close(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        if !self.flush(repo, ui_state) {
            return false;
        }
        self.disposed = true;
        self.debounce_deadline = None;
        true
    }

    /// Explicit review rebase onto the exact reviewed revision (keeps CAS protection active).
    pub fn rebase_after_review(
        &mut self,
        ui_state: &UiStateStore,
        reviewed_note: QuickNote,
    ) -> Result<(), String> {
        if self.disposed {
            return Err("Quick Note session is closed".into());
        }
        if reviewed_note.id != self.draft.note_id {
            return Err("Wrong note identity".into());
        }
        self.native = reviewed_note;
        self.draft.base_revision = self.native.revision;
        self.draft.pending_write_id = None;
        self.draft.operation_id = uuid::Uuid::new_v4().to_string();
        self.blocked = None;
        self.dirty = true;
        self.issue = None;
        self.record(ui_state);
        self.schedule_debounce(Instant::now());
        Ok(())
    }

    pub fn discard_after_review(&mut self, ui_state: &UiStateStore) -> Result<(), String> {
        self.debounce_deadline = None;
        ui_state.remove_quick_note_recovery(&self.journal_key)?;
        self.disposed = true;
        self.dirty = false;
        Ok(())
    }

    pub fn retire_deleted(&mut self, receipt_id: &str) -> Result<(), String> {
        if receipt_id != self.native.id || self.dirty || self.saving {
            return Err("Cannot retire an active or unrelated note".into());
        }
        self.debounce_deadline = None;
        self.disposed = true;
        Ok(())
    }
}

/// Companion Quick Notes workspace controller (ported from `createQuickNotesWorkspace`).
#[derive(Debug, Clone, Default)]
pub struct QuickNotesWorkspace {
    pub is_open: bool,
    pub notes: Vec<QuickNoteSummary>,
    pub active: Option<QuickNoteSession>,
    pub active_key: u64,
    pub recoveries: Vec<QuickNoteJournalEntry>,
    pub recovery_errors: Vec<String>,
    pub orphan: Option<QuickNoteJournalEntry>,
    pub error: Option<String>,
}

impl QuickNotesWorkspace {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_state(&self) -> Option<QuickNoteSessionState> {
        self.active.as_ref().map(QuickNoteSession::state)
    }

    fn reload_recoveries(&mut self, ui_state: &UiStateStore) {
        let read = ui_state.read_quick_note_recoveries();
        self.recoveries = read.entries;
        self.recovery_errors = read.errors;
    }

    fn sync_summary(&mut self, note: &QuickNote) {
        let summary = QuickNoteSummary {
            id: note.id.clone(),
            display_title: quick_note_display_title(note.title.as_deref(), &note.content),
            title: note.title.clone(),
            revision: note.revision,
            updated_at: note.updated_at,
        };
        self.notes.retain(|item| item.id != summary.id);
        self.notes.push(summary);
        self.notes.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    fn attach(
        &mut self,
        note: QuickNote,
        ui_state: &UiStateStore,
        recovery: Option<&QuickNoteJournalEntry>,
    ) {
        let session = QuickNoteSession::new(note, ui_state, recovery);
        let state = session.state();
        if state.can_close {
            self.sync_summary(&state.note);
        }
        self.active_key = self.active_key.saturating_add(1);
        self.orphan = None;
        self.active = Some(session);
        self.reload_recoveries(ui_state);
    }

    fn flush_active(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        let Some(session) = self.active.as_mut() else {
            return true;
        };
        if session.flush(repo, ui_state) {
            let note = session.state().note;
            self.sync_summary(&note);
            self.reload_recoveries(ui_state);
            true
        } else {
            self.is_open = true;
            self.error = Some("Save needs attention. Review the open note before closing.".into());
            false
        }
    }

    fn release(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        if let Some(session) = self.active.as_mut() {
            if !session.close(repo, ui_state) {
                self.error = Some("Save needs attention. Your note is kept open.".into());
                return false;
            }
            let note = session.state().note;
            self.sync_summary(&note);
        }
        self.active = None;
        self.orphan = None;
        true
    }

    /// Open the companion workspace, load notes + recoveries, and create a fresh blank capture note.
    pub fn open(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<bool, String> {
        if self.is_open && self.active.is_some() {
            return Ok(true);
        }
        self.is_open = true;
        self.error = None;
        self.reload_recoveries(ui_state);
        self.notes = repo.list()?;
        if !self.flush_active(repo, ui_state) {
            return Ok(false);
        }
        let note = repo.create(None, String::new())?;
        if !self.release(repo, ui_state) {
            return Ok(false);
        }
        self.attach(note, ui_state, None);
        Ok(true)
    }

    pub fn refresh(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<(), String> {
        self.error = None;
        self.notes = repo.list()?;
        self.reload_recoveries(ui_state);
        Ok(())
    }

    pub fn create(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<bool, String> {
        self.error = None;
        if !self.flush_active(repo, ui_state) {
            return Ok(false);
        }
        let note = repo.create(None, String::new())?;
        if !self.release(repo, ui_state) {
            return Ok(false);
        }
        self.attach(note, ui_state, None);
        Ok(true)
    }

    pub fn select(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        id: &str,
    ) -> Result<bool, String> {
        self.error = None;
        self.reload_recoveries(ui_state);
        let matching: Vec<QuickNoteJournalEntry> = self
            .recoveries
            .iter()
            .filter(|entry| entry.draft.note_id == id)
            .cloned()
            .collect();
        let single_recovery = if matching.len() == 1 {
            matching.first()
        } else {
            None
        };
        self.select_with_recovery(repo, ui_state, id, single_recovery)
    }

    pub fn recover(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        entry: &QuickNoteJournalEntry,
    ) -> Result<bool, String> {
        self.error = None;
        self.select_with_recovery(repo, ui_state, &entry.draft.note_id, Some(entry))
    }

    fn select_with_recovery(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        id: &str,
        recovery: Option<&QuickNoteJournalEntry>,
    ) -> Result<bool, String> {
        if recovery.is_none()
            && self
                .active
                .as_ref()
                .is_some_and(|session| session.state().note.id == id)
        {
            return Ok(true);
        }
        if !self.flush_active(repo, ui_state) {
            return Ok(false);
        }
        let note = repo.read(id)?;
        if note.is_none() && recovery.is_none() {
            self.error = Some("This note was deleted. Refresh the list.".into());
            return Ok(false);
        }
        if !self.release(repo, ui_state) {
            return Ok(false);
        }
        if let Some(note) = note {
            self.attach(note, ui_state, recovery);
        } else {
            self.orphan = recovery.cloned();
        }
        Ok(true)
    }

    pub fn edit(
        &mut self,
        ui_state: &UiStateStore,
        content: String,
        title: Option<Option<String>>,
        active_key: u64,
    ) -> bool {
        if active_key != self.active_key {
            return false;
        }
        let Some(session) = self.active.as_mut() else {
            return false;
        };
        let next_title = match title {
            Some(explicit) => explicit,
            None => session.state().title,
        };
        session.accept(ui_state, content, next_title).is_ok()
    }

    pub fn rename(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        title: Option<&str>,
    ) -> bool {
        let Some(session) = self.active.as_mut() else {
            return false;
        };
        let normalized = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let content = session.state().content;
        if session.accept(ui_state, content, normalized).is_err() {
            return false;
        }
        self.flush_active(repo, ui_state)
    }

    /// Drive debounced 200ms autosave from a UI timer tick.
    pub fn tick_debounce(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        now: Instant,
    ) -> bool {
        let Some(session) = self.active.as_mut() else {
            return false;
        };
        if !session.is_debounce_due(now) {
            return false;
        }
        let saved = session.commit(repo, ui_state);
        if saved {
            let note = session.state().note;
            self.sync_summary(&note);
            self.reload_recoveries(ui_state);
        }
        saved
    }

    pub fn prepare_delete(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<Option<QuickNote>, String> {
        if self.active.is_none() || !self.flush_active(repo, ui_state) {
            return Ok(None);
        }
        let id = self.active.as_ref().unwrap().state().note.id;
        repo.read(&id)
    }

    pub fn delete_confirmed(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
        target: &QuickNote,
    ) -> Result<bool, String> {
        let can_delete = self.active.as_ref().is_some_and(|session| {
            let st = session.state();
            st.note.id == target.id && st.can_close
        });
        if !can_delete {
            self.error = Some("The note changed. Review deletion again.".into());
            return Ok(false);
        }
        match repo.delete(&target.id, target.revision, true)? {
            DeleteQuickNoteResult::Deleted { id } => {
                if let Some(session) = self.active.as_mut() {
                    session.retire_deleted(&id)?;
                }
                self.active = None;
                self.notes.retain(|note| note.id != target.id);
                if let Err(cause) = ui_state.remove_quick_note_recoveries_for_note(&target.id) {
                    self.error = Some(format!(
                        "Note deleted, but recovery cleanup needs attention: {cause}"
                    ));
                }
                self.reload_recoveries(ui_state);
                Ok(true)
            }
            _ => {
                self.error = Some(
                    "The note changed or was deleted elsewhere. Review deletion again.".into(),
                );
                self.notes = repo.list()?;
                Ok(false)
            }
        }
    }

    pub fn keep_draft(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        let Some(session) = self.active.as_mut() else {
            return false;
        };
        let reviewed = session.state();
        if reviewed.status != QuickNoteSaveStatus::Conflict {
            return false;
        }
        if session
            .rebase_after_review(ui_state, reviewed.note)
            .is_err()
        {
            return false;
        }
        self.flush_active(repo, ui_state)
    }

    pub fn use_saved_after_review(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<bool, String> {
        let Some(id) = self.active.as_ref().map(|s| s.state().note.id) else {
            return Ok(false);
        };
        let current = repo.read(&id)?;
        if let Some(session) = self.active.as_mut() {
            session.discard_after_review(ui_state)?;
        }
        self.active = None;
        if let Some(note) = current {
            self.attach(note, ui_state, None);
        } else {
            self.reload_recoveries(ui_state);
        }
        Ok(true)
    }

    pub fn discard_recovery_after_review(
        &mut self,
        ui_state: &UiStateStore,
        entry: &QuickNoteJournalEntry,
    ) -> Result<(), String> {
        ui_state.remove_quick_note_recovery(&entry.key)?;
        self.orphan = None;
        self.reload_recoveries(ui_state);
        Ok(())
    }

    /// Save an orphaned recovery draft under a brand-new note ID (never recreates deleted ID).
    pub fn save_orphan_as_new(
        &mut self,
        repo: &QuickNoteRepository,
        ui_state: &UiStateStore,
    ) -> Result<bool, String> {
        let Some(entry) = self.orphan.clone() else {
            return Ok(false);
        };
        let note = repo.create(entry.draft.title.clone(), entry.draft.content.clone())?;
        if let Err(cause) = ui_state.remove_quick_note_recovery(&entry.key) {
            self.error = Some(format!(
                "New note saved; old recovery cleanup failed: {cause}"
            ));
        }
        self.attach(note, ui_state, None);
        Ok(true)
    }

    pub fn flush(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        self.flush_active(repo, ui_state)
    }

    pub fn close(&mut self, repo: &QuickNoteRepository, ui_state: &UiStateStore) -> bool {
        if !self.release(repo, ui_state) {
            return false;
        }
        self.is_open = false;
        self.reload_recoveries(ui_state);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BackendRuntime;
    use tauri_app_lib::platform_paths::AppPaths;

    #[test]
    fn quick_note_lineage_replay_classification_covers_all_cases() {
        let base_note = QuickNote {
            id: "n1".into(),
            title: Some("T".into()),
            content: "hello".into(),
            revision: 2,
            updated_at: 100,
            write_id: "op-2".into(),
        };
        let mut draft = QuickNoteRecoveryDraft {
            version: 1,
            note_id: "n1".into(),
            base_revision: 2,
            operation_id: "op-3".into(),
            pending_write_id: Some("op-2".into()),
            title: Some("T".into()),
            content: "hello world".into(),
        };
        assert_eq!(
            classify_recovery_relation(&draft, &base_note),
            RecoveryRelation::Base
        );

        // Own commit advanced revision by 1 with matching pending_write_id.
        draft.base_revision = 1;
        assert_eq!(
            classify_recovery_relation(&draft, &base_note),
            RecoveryRelation::OwnCommit
        );

        // Exact committed draft.
        let committed = QuickNoteRecoveryDraft {
            operation_id: "op-2".into(),
            content: "hello".into(),
            ..draft.clone()
        };
        assert_eq!(
            classify_recovery_relation(&committed, &base_note),
            RecoveryRelation::Committed
        );

        // Unrelated writer -> Conflict.
        let external = QuickNote {
            write_id: "other-writer".into(),
            ..base_note.clone()
        };
        assert_eq!(
            classify_recovery_relation(&draft, &external),
            RecoveryRelation::Conflict
        );
    }

    #[test]
    fn quick_notes_workspace_debounced_save_conflict_rebase_and_orphan_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let repo = &runtime.services.quick_notes;
        let ui = &runtime.ui_state_store;

        let mut ws = QuickNotesWorkspace::new();
        assert!(ws.open(repo, ui).unwrap());
        let key = ws.active_key;
        assert!(ws.edit(ui, "First line\nSecond line".into(), None, key));
        assert_eq!(
            ws.active_state().unwrap().status,
            QuickNoteSaveStatus::Journaled
        );

        // Debounce tick past 200ms commits to SQLite and clears journal.
        let later = Instant::now() + Duration::from_millis(QUICK_NOTE_DEBOUNCE_MS + 50);
        assert!(ws.tick_debounce(repo, ui, later));
        let st = ws.active_state().unwrap();
        assert_eq!(st.status, QuickNoteSaveStatus::Saved);
        assert_eq!(st.note.revision, 2);
        assert!(ui.read_quick_note_recoveries().entries.is_empty());

        // Simulate external concurrent edit -> conflict -> keep_draft rebases & saves.
        let note_id = st.note.id.clone();
        assert!(ws.edit(ui, "My local edit".into(), None, key));
        repo.write(
            &note_id,
            2,
            None,
            "External concurrent edit".into(),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
        assert!(!ws.flush(repo, ui));
        assert_eq!(
            ws.active_state().unwrap().status,
            QuickNoteSaveStatus::Conflict
        );
        assert!(ws.keep_draft(repo, ui));
        assert_eq!(ws.active_state().unwrap().note.revision, 4);
        assert_eq!(ws.active_state().unwrap().content, "My local edit");

        // Revision-checked delete and orphan new-identity recovery.
        let target = ws.prepare_delete(repo, ui).unwrap().unwrap();
        assert!(ws.delete_confirmed(repo, ui, &target).unwrap());
        assert!(ws.active.is_none());

        let orphan_key = UiStateStore::new_quick_note_journal_key();
        let orphan_draft = QuickNoteRecoveryDraft {
            version: 1,
            note_id: target.id.clone(),
            base_revision: 4,
            operation_id: uuid::Uuid::new_v4().to_string(),
            pending_write_id: None,
            title: Some("Recovered".into()),
            content: "Never lost".into(),
        };
        ui.write_quick_note_recovery(&orphan_key, &orphan_draft)
            .unwrap();
        let entry = QuickNoteJournalEntry {
            key: orphan_key,
            draft: orphan_draft,
        };
        assert!(ws.recover(repo, ui, &entry).unwrap());
        assert!(ws.orphan.is_some());
        assert!(ws.save_orphan_as_new(repo, ui).unwrap());
        let saved = ws.active_state().unwrap().note;
        assert_ne!(saved.id, target.id);
        assert_eq!(saved.title.as_deref(), Some("Recovered"));
        assert!(ws.close(repo, ui));
    }
}
