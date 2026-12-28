use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri_app_lib::platform_paths::AppPaths;

/// Bounds matching `src/features/editor/recovery.ts`.
pub const MAX_EDITOR_RECOVERY_DRAFTS: usize = 8;
pub const MAX_EDITOR_RECOVERY_SINGLE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_EDITOR_RECOVERY_TOTAL_BYTES: usize = 6 * 1024 * 1024;

/// Hard non-evicting capacity matching `src/features/quickNotes/recoveryJournal.ts`.
pub const MAX_QUICK_NOTE_RECOVERY_ENTRIES: usize = 32;

/// Default sidebar width matching `src/stores/ui.ts`.
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 280.0;
pub const MIN_SIDEBAR_WIDTH: f32 = 180.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 480.0;

/// Cached startup theme snapshot persisted synchronously to prevent theme flash on launch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupThemeSnapshot {
    pub theme: Option<String>,
    pub background: Option<String>,
    pub surface: Option<String>,
    pub text: Option<String>,
    pub secondary_text: Option<String>,
    pub accent: Option<String>,
    pub font_scale: Option<f32>,
    pub note_layout: Option<String>,
    pub note_width: Option<f32>,
    pub tab_width: Option<f32>,
}

/// Persisted logical window coordinates for the Quick Notes companion window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowPosition {
    pub x: f64,
    pub y: f64,
}

/// Persistent UI preferences replacing legacy WebView `localStorage` scalar keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PersistedUiState {
    pub last_active_collection_id: Option<String>,
    pub last_selected_entry_id: Option<String>,
    pub sidebar_width: f32,
    pub note_directories: HashMap<String, String>,
    pub quick_notes_always_on_top: bool,
    pub quick_notes_position: Option<WindowPosition>,
}

impl Default for PersistedUiState {
    fn default() -> Self {
        Self {
            last_active_collection_id: None,
            last_selected_entry_id: None,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            note_directories: HashMap::new(),
            quick_notes_always_on_top: false,
            quick_notes_position: None,
        }
    }
}

/// Editor recovery draft record persisted under `ui-state/recovery/editor-drafts.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorRecoveryDraft {
    pub id: String,
    pub collection_id: String,
    pub entry_id: String,
    pub path: String,
    pub base_version_token: String,
    pub content: String,
    pub revision: u64,
    pub session_id: String,
    pub updated_at: i64,
}

/// Quick Notes recovery draft record persisted as individual files under
/// `ui-state/recovery/quick-notes/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteRecoveryDraft {
    pub version: u32,
    pub note_id: String,
    pub base_revision: u64,
    pub operation_id: String,
    pub pending_write_id: Option<String>,
    pub title: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickNoteJournalEntry {
    pub key: String,
    pub draft: QuickNoteRecoveryDraft,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuickNoteJournalRead {
    pub entries: Vec<QuickNoteJournalEntry>,
    pub errors: Vec<String>,
}

/// Atomic file-backed persistence for all former WebView `localStorage` keys.
#[derive(Debug, Clone)]
pub struct UiStateStore {
    base_dir: PathBuf,
}

impl UiStateStore {
    pub fn from_app_paths(paths: &AppPaths) -> Self {
        Self::new(paths.ui_state_dir())
    }

    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    fn ui_state_path(&self) -> PathBuf {
        self.base_dir.join("ui-state.json")
    }

    fn startup_theme_path(&self) -> PathBuf {
        self.base_dir.join("startup-theme.json")
    }

    fn editor_recovery_path(&self) -> PathBuf {
        self.base_dir.join("recovery").join("editor-drafts.json")
    }

    fn quick_notes_recovery_dir(&self) -> PathBuf {
        self.base_dir.join("recovery").join("quick-notes")
    }

    /// Load general UI preferences; returns defaults if missing or unreadable.
    pub fn load_ui_state(&self) -> PersistedUiState {
        let Ok(bytes) = fs::read(self.ui_state_path()) else {
            return PersistedUiState::default();
        };
        let mut parsed: PersistedUiState = serde_json::from_slice(&bytes).unwrap_or_default();
        parsed.sidebar_width = parsed
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        parsed
    }

    /// Atomically persist general UI preferences.
    pub fn save_ui_state(&self, state: &PersistedUiState) -> Result<(), String> {
        let mut normalized = state.clone();
        normalized.sidebar_width = normalized
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        let data = serde_json::to_vec_pretty(&normalized)
            .map_err(|error| format!("Failed to serialize UI state: {error}"))?;
        atomic_write_bytes(&self.ui_state_path(), &data)
    }

    /// Synchronously read the startup theme snapshot before first window paint.
    pub fn load_startup_theme(&self) -> Option<StartupThemeSnapshot> {
        let bytes = fs::read(self.startup_theme_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Atomically persist the startup theme snapshot.
    pub fn save_startup_theme(&self, snapshot: &StartupThemeSnapshot) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(snapshot)
            .map_err(|error| format!("Failed to serialize startup theme snapshot: {error}"))?;
        atomic_write_bytes(&self.startup_theme_path(), &data)
    }

    /// List persisted editor recovery drafts sorted newest first.
    pub fn list_editor_recovery_drafts(&self) -> Vec<EditorRecoveryDraft> {
        let Ok(bytes) = fs::read(self.editor_recovery_path()) else {
            return Vec::new();
        };
        let Ok(mut drafts) = serde_json::from_slice::<Vec<EditorRecoveryDraft>>(&bytes) else {
            return Vec::new();
        };
        drafts.retain(|draft| draft.content.len() <= MAX_EDITOR_RECOVERY_SINGLE_BYTES);
        drafts.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        drafts
    }

    /// Upsert an editor recovery draft respecting the 8-draft / 2 MiB / 6 MiB bounds.
    pub fn upsert_editor_recovery_draft(&self, draft: EditorRecoveryDraft) -> Result<(), String> {
        if draft.content.len() > MAX_EDITOR_RECOVERY_SINGLE_BYTES {
            return Ok(());
        }
        let mut drafts = self.list_editor_recovery_drafts();
        drafts.retain(|existing| existing.id != draft.id);
        drafts.push(draft);
        self.write_bounded_editor_drafts(drafts)
    }

    /// Remove an editor recovery draft by its composite ID.
    pub fn remove_editor_recovery_draft(&self, id: &str) -> Result<(), String> {
        let mut drafts = self.list_editor_recovery_drafts();
        let before = drafts.len();
        drafts.retain(|draft| draft.id != id);
        if drafts.len() != before {
            self.write_bounded_editor_drafts(drafts)?;
        }
        Ok(())
    }

    /// Clear editor recovery drafts matching `(path, session_id)` up to `max_revision`.
    pub fn clear_editor_recovery_draft(
        &self,
        path: &str,
        session_id: &str,
        max_revision: u64,
    ) -> Result<(), String> {
        let normalized = path.to_lowercase();
        let mut drafts = self.list_editor_recovery_drafts();
        let before = drafts.len();
        drafts.retain(|draft| {
            !(draft.path.to_lowercase() == normalized
                && draft.session_id == session_id
                && draft.revision <= max_revision)
        });
        if drafts.len() != before {
            self.write_bounded_editor_drafts(drafts)?;
        }
        Ok(())
    }

    fn write_bounded_editor_drafts(
        &self,
        mut drafts: Vec<EditorRecoveryDraft>,
    ) -> Result<(), String> {
        drafts.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        let mut total_bytes = 0usize;
        let mut bounded = Vec::new();
        for draft in drafts {
            let bytes = draft.content.len();
            if bytes > MAX_EDITOR_RECOVERY_SINGLE_BYTES
                || total_bytes + bytes > MAX_EDITOR_RECOVERY_TOTAL_BYTES
            {
                continue;
            }
            total_bytes += bytes;
            bounded.push(draft);
            if bounded.len() >= MAX_EDITOR_RECOVERY_DRAFTS {
                break;
            }
        }
        let data = serde_json::to_vec_pretty(&bounded)
            .map_err(|error| format!("Failed to serialize recovery drafts: {error}"))?;
        atomic_write_bytes(&self.editor_recovery_path(), &data)
    }

    /// Generate a new unique key for a Quick Notes recovery journal entry.
    pub fn new_quick_note_journal_key() -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn quick_note_entry_path(&self, key: &str) -> Result<PathBuf, String> {
        if key.is_empty()
            || key.contains('/')
            || key.contains('\\')
            || key.contains("..")
            || key.contains('\0')
        {
            return Err("Invalid Quick Notes recovery journal key".into());
        }
        Ok(self.quick_notes_recovery_dir().join(format!("{key}.json")))
    }

    /// Write a Quick Notes recovery journal entry without ever evicting existing entries.
    pub fn write_quick_note_recovery(
        &self,
        key: &str,
        draft: &QuickNoteRecoveryDraft,
    ) -> Result<(), String> {
        let path = self.quick_note_entry_path(key)?;
        if !path.exists() {
            let count = self.count_quick_note_recovery_files()?;
            if count >= MAX_QUICK_NOTE_RECOVERY_ENTRIES {
                return Err(
                    "Recovery journal is full. Save or review existing drafts first.".into(),
                );
            }
        }
        let data = serde_json::to_vec_pretty(draft)
            .map_err(|error| format!("Failed to serialize Quick Notes recovery draft: {error}"))?;
        atomic_write_bytes(&path, &data)
    }

    /// Remove a Quick Notes recovery journal entry by key.
    pub fn remove_quick_note_recovery(&self, key: &str) -> Result<(), String> {
        let path = self.quick_note_entry_path(key)?;
        if path.exists() {
            fs::remove_file(&path).map_err(|error| {
                format!("Failed to remove Quick Notes recovery entry '{key}': {error}")
            })?;
        }
        Ok(())
    }

    /// Remove all valid Quick Notes recovery entries belonging to `note_id`.
    pub fn remove_quick_note_recoveries_for_note(&self, note_id: &str) -> Result<(), String> {
        for entry in self.read_quick_note_recoveries().entries {
            if entry.draft.note_id == note_id {
                self.remove_quick_note_recovery(&entry.key)?;
            }
        }
        Ok(())
    }

    /// Read all Quick Notes recovery entries; preserves corrupt files and reports them in `errors`.
    pub fn read_quick_note_recoveries(&self) -> QuickNoteJournalRead {
        let dir = self.quick_notes_recovery_dir();
        let Ok(read_dir) = fs::read_dir(&dir) else {
            return QuickNoteJournalRead::default();
        };
        let mut out = QuickNoteJournalRead::default();
        for item in read_dir.flatten() {
            let path = item.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let key = stem.to_string();
            match fs::read(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    serde_json::from_slice::<QuickNoteRecoveryDraft>(&bytes)
                        .map_err(|error| error.to_string())
                }) {
                Ok(draft) if valid_quick_note_draft(&draft) => {
                    out.entries.push(QuickNoteJournalEntry { key, draft });
                }
                Ok(_) => out
                    .errors
                    .push(format!("{key}: Invalid Quick Notes recovery record")),
                Err(cause) => out.errors.push(format!("{key}: {cause}")),
            }
        }
        out.entries.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }

    fn count_quick_note_recovery_files(&self) -> Result<usize, String> {
        let dir = self.quick_notes_recovery_dir();
        if !dir.exists() {
            return Ok(0);
        }
        let entries = fs::read_dir(&dir)
            .map_err(|error| format!("Failed to read Quick Notes recovery directory: {error}"))?;
        let mut count = 0usize;
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|ext| ext.to_str()) == Some("json") {
                count += 1;
            }
        }
        Ok(count)
    }
}

fn valid_quick_note_draft(draft: &QuickNoteRecoveryDraft) -> bool {
    draft.version == 1
        && !draft.note_id.is_empty()
        && draft.base_revision > 0
        && !draft.operation_id.is_empty()
}

/// Atomic temp-file write + `sync_all` + rename, avoiding partial writes on Windows & Linux.
fn atomic_write_bytes(target: &Path, data: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("Failed to create directory {}: {error}", parent.display()))?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("state.json");
    let temp_path = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));

    let result: Result<(), String> = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|error| format!("Failed to create temp state file: {error}"))?;
        file.write_all(data)
            .map_err(|error| format!("Failed to write temp state file: {error}"))?;
        file.sync_all()
            .map_err(|error| format!("Failed to flush temp state file: {error}"))?;
        drop(file);
        fs::rename(&temp_path, target).map_err(|error| {
            format!("Failed to commit state file {}: {error}", target.display())
        })?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

/// Native OS file and folder dialog wrappers powered by `rfd` (Win32 IFileDialog / Linux Portal/GTK).
pub struct NativeDialogs;

impl NativeDialogs {
    fn common_text_extensions() -> &'static [&'static str] {
        tauri_app_lib::file_capabilities_generated::FILE_PICKER_EXTENSIONS
    }

    pub fn pick_files(title: &str) -> Option<Vec<PathBuf>> {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("All files", &["*"])
            .add_filter("Common text & media files", Self::common_text_extensions())
            .add_filter(
                "Media files",
                tauri_app_lib::file_capabilities_generated::MEDIA_EXTENSIONS,
            )
            .pick_files()
    }

    pub fn pick_directory(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }

    pub fn pick_zip_file(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("ZIP Archives", &["zip"])
            .pick_file()
    }

    pub fn save_zip_dialog(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .set_file_name("collection.zip")
            .add_filter("ZIP Archives", &["zip"])
            .save_file()
    }

    pub fn pick_theme_file(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Theme Files", &["json"])
            .pick_file()
    }

    pub fn save_theme_dialog(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .set_file_name("theme.json")
            .add_filter("Theme Files", &["json"])
            .save_file()
    }

    pub fn save_document_dialog(title: &str, default_file_name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(default_file_name)
            .add_filter("All files", &["*"])
            .add_filter("Common text files", Self::common_text_extensions())
            .save_file()
    }

    pub fn pick_font_file(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Font Files", &["ttf", "otf", "woff", "woff2"])
            .pick_file()
    }
}

/// Open an external URL or local path using the OS default handler (Windows & Linux).
pub fn open_external(target: &str) -> Result<(), String> {
    open::that_detached(target).map_err(|error| format!("Failed to open '{target}': {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_state_store_roundtrips_and_clamps_sidebar_width() {
        let temp = tempfile::tempdir().unwrap();
        let store = UiStateStore::from_app_paths(&AppPaths::from_root(temp.path()));

        let initial = store.load_ui_state();
        assert_eq!(initial.sidebar_width, DEFAULT_SIDEBAR_WIDTH);
        assert!(initial.last_active_collection_id.is_none());

        let mut next = initial;
        next.last_active_collection_id = Some("col-1".into());
        next.last_selected_entry_id = Some("entry-1".into());
        next.sidebar_width = 999.0;
        next.quick_notes_always_on_top = true;
        next.quick_notes_position = Some(WindowPosition { x: 120.5, y: 80.0 });
        next.note_directories
            .insert("col-1".into(), "/notes/work".into());
        store.save_ui_state(&next).unwrap();

        let reloaded = store.load_ui_state();
        assert_eq!(reloaded.last_active_collection_id.as_deref(), Some("col-1"));
        assert_eq!(reloaded.last_selected_entry_id.as_deref(), Some("entry-1"));
        assert_eq!(reloaded.sidebar_width, MAX_SIDEBAR_WIDTH);
        assert!(reloaded.quick_notes_always_on_top);
        assert_eq!(
            reloaded.quick_notes_position,
            Some(WindowPosition { x: 120.5, y: 80.0 })
        );
        assert_eq!(
            reloaded.note_directories.get("col-1").map(String::as_str),
            Some("/notes/work")
        );

        // No stray temporary files should remain after atomic rename.
        let has_tmp = fs::read_dir(store.base_dir())
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!has_tmp);
    }

    #[test]
    fn startup_theme_snapshot_roundtrips() {
        let temp = tempfile::tempdir().unwrap();
        let store = UiStateStore::from_app_paths(&AppPaths::from_root(temp.path()));
        assert!(store.load_startup_theme().is_none());

        let snapshot = StartupThemeSnapshot {
            theme: Some("dark".into()),
            accent: Some("#d57852".into()),
            font_scale: Some(1.1),
            note_width: Some(800.0),
            tab_width: Some(180.0),
            ..Default::default()
        };
        store.save_startup_theme(&snapshot).unwrap();
        assert_eq!(store.load_startup_theme(), Some(snapshot));
    }

    #[test]
    fn editor_recovery_drafts_respect_bounds_and_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let store = UiStateStore::from_app_paths(&AppPaths::from_root(temp.path()));

        for idx in 0..10 {
            store
                .upsert_editor_recovery_draft(EditorRecoveryDraft {
                    id: format!("draft-{idx}"),
                    collection_id: "col-1".into(),
                    entry_id: format!("entry-{idx}"),
                    path: format!("/notes/note-{idx}.md"),
                    base_version_token: "tok".into(),
                    content: format!("content {idx}"),
                    revision: 1,
                    session_id: "sess-1".into(),
                    updated_at: idx as i64,
                })
                .unwrap();
        }
        let drafts = store.list_editor_recovery_drafts();
        assert_eq!(drafts.len(), MAX_EDITOR_RECOVERY_DRAFTS);
        assert_eq!(drafts[0].id, "draft-9");

        store
            .clear_editor_recovery_draft("/notes/note-9.md", "sess-1", 1)
            .unwrap();
        let after = store.list_editor_recovery_drafts();
        assert_eq!(after.len(), MAX_EDITOR_RECOVERY_DRAFTS - 1);
        assert!(after.iter().all(|d| d.id != "draft-9"));
    }

    #[test]
    fn quick_notes_recovery_enforces_non_evicting_32_entry_cap_and_preserves_corrupt_files() {
        let temp = tempfile::tempdir().unwrap();
        let store = UiStateStore::from_app_paths(&AppPaths::from_root(temp.path()));

        for idx in 0..MAX_QUICK_NOTE_RECOVERY_ENTRIES {
            let key = format!("key-{idx:02}");
            store
                .write_quick_note_recovery(
                    &key,
                    &QuickNoteRecoveryDraft {
                        version: 1,
                        note_id: format!("note-{idx}"),
                        base_revision: 1,
                        operation_id: format!("op-{idx}"),
                        pending_write_id: None,
                        title: Some(format!("Title {idx}")),
                        content: "draft body".into(),
                    },
                )
                .unwrap();
        }

        // 33rd distinct entry must fail without evicting existing drafts.
        let overflow = store.write_quick_note_recovery(
            "key-overflow",
            &QuickNoteRecoveryDraft {
                version: 1,
                note_id: "note-overflow".into(),
                base_revision: 1,
                operation_id: "op-overflow".into(),
                pending_write_id: None,
                title: None,
                content: "cannot evict".into(),
            },
        );
        assert!(overflow.is_err());

        // Corrupt file is reported in errors and not silently deleted.
        let corrupt_path = store.quick_notes_recovery_dir().join("key-00.json");
        fs::write(&corrupt_path, b"corrupt bytes").unwrap();
        let read = store.read_quick_note_recoveries();
        assert_eq!(read.entries.len(), MAX_QUICK_NOTE_RECOVERY_ENTRIES - 1);
        assert_eq!(read.errors.len(), 1);
        assert_eq!(fs::read(&corrupt_path).unwrap(), b"corrupt bytes");
    }
}
