use crate::platform::{
    EditorRecoveryDraft, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH, PersistedUiState,
    StartupThemeSnapshot,
};
use crate::state::BackendRuntime;
use crate::state::collections::{
    CollectionsState, FolderRefIntent, find_entry_by_id, find_entry_id_by_path,
};
use crate::state::document_session::{
    DocumentSession, FilesystemChangeAction, normalize_path_key, paths_equal,
};
use crate::state::file_cache::CollectionFileCache;
use crate::state::navigation::{
    HistoryDirection, NavigationItem, NavigationState, tab_label_for_path,
};
use crate::state::quick_notes::QuickNotesWorkspace;
use crate::types::{
    DocumentFileKind, ModalKind, NoticeBanner, NoticeSeverity, StartupProgress, StartupStage,
    TabItem,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri_app_lib::application::domain::{Entry, Settings};
use tauri_app_lib::application::services;
use tauri_app_lib::event_sink::{BackendEvent, FsEntryChangeKind};

/// Hard progressive startup ceiling matching `STARTUP_MAX_DELAY_MS` in `startupScheduler.ts`.
pub const STARTUP_MAX_DELAY_MS: u64 = 1000;
pub const WAVE1_DELAY_MS: u64 = 16;
pub const WAVE2_DELAY_MS: u64 = 70;
pub const WAVE3_DELAY_MS: u64 = 150;

const SETTINGS_RECOVERY_PREFIXES: &[&str] = &[
    "settings_read_error:",
    "settings_invalid_file:",
    "settings_future_version:",
    "settings_storage_unavailable:",
];

/// Returns true when a settings load error requires user confirmation before overwriting settings.
pub fn is_settings_recovery_error(message: &str) -> bool {
    SETTINGS_RECOVERY_PREFIXES
        .iter()
        .any(|prefix| message.starts_with(prefix))
}

/// Extract a lightweight startup theme snapshot from full `Settings` to avoid theme flash on launch.
pub fn startup_theme_snapshot_from_settings(settings: &Settings) -> StartupThemeSnapshot {
    let active_custom = settings.active_theme_id.as_deref().and_then(|active_id| {
        settings
            .custom_themes
            .as_ref()?
            .iter()
            .find(|theme| theme.id == active_id)
    });

    if let Some(custom) = active_custom {
        return StartupThemeSnapshot {
            theme: Some(custom.palette.mode.clone()),
            background: custom.palette.interface.background.clone(),
            surface: custom.palette.interface.surface.clone(),
            text: custom.palette.interface.text.clone(),
            secondary_text: custom.palette.interface.secondary_text.clone(),
            accent: if custom.palette.accent.is_empty() {
                settings.color_accent.clone()
            } else {
                Some(custom.palette.accent.clone())
            },
            font_scale: Some(settings.font_scale),
            note_layout: settings.note_layout.clone(),
            note_width: settings.note_width,
            tab_width: settings.tab_width,
        };
    }

    let iface = settings.theme_colors.as_ref();
    StartupThemeSnapshot {
        theme: Some(settings.theme.clone()),
        background: iface.and_then(|c| c.background.clone()),
        surface: iface.and_then(|c| c.surface.clone()),
        text: iface.and_then(|c| c.text.clone()),
        secondary_text: iface.and_then(|c| c.secondary_text.clone()),
        accent: settings.color_accent.clone(),
        font_scale: Some(settings.font_scale),
        note_layout: settings.note_layout.clone(),
        note_width: settings.note_width,
        tab_width: settings.tab_width,
    }
}

#[derive(Debug, Default)]
struct LeaseRegistryInner {
    next_id: u64,
    active: HashMap<u64, String>,
}

/// Tracks active critical operations (`archive`, `settings`, `templates`, `save`) to block
/// premature window close until in-flight mutations settle (ported from `operationLease.ts`).
#[derive(Debug, Clone, Default)]
pub struct OperationLeaseRegistry {
    state: Arc<(Mutex<LeaseRegistryInner>, Condvar)>,
}

impl OperationLeaseRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn acquire(&self, label: impl Into<String>) -> OperationLease {
        let label = label.into();
        let (lock, _) = &*self.state;
        let id = {
            let mut inner = lock.lock().expect("OperationLeaseRegistry mutex poisoned");
            inner.next_id = inner.next_id.saturating_add(1);
            let id = inner.next_id;
            inner.active.insert(id, label);
            id
        };
        OperationLease {
            id,
            registry: self.state.clone(),
            released: false,
        }
    }

    pub fn active_count(&self) -> usize {
        let (lock, _) = &*self.state;
        lock.lock()
            .map(|inner| inner.active.len())
            .unwrap_or_default()
    }

    pub fn has_active_leases(&self) -> bool {
        self.active_count() > 0
    }

    pub fn active_labels(&self) -> Vec<String> {
        let (lock, _) = &*self.state;
        let Ok(inner) = lock.lock() else {
            return Vec::new();
        };
        let mut labels: Vec<String> = inner.active.values().cloned().collect();
        labels.sort();
        labels
    }

    /// Block up to `timeout` waiting for all active leases to release. Returns `true` when drained.
    pub fn wait_for_drain(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.state;
        let deadline = Instant::now() + timeout;
        let mut inner = lock.lock().expect("OperationLeaseRegistry mutex poisoned");
        while !inner.active.is_empty() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            if remaining.is_zero() {
                return false;
            }
            let (guard, result) = cvar
                .wait_timeout(inner, remaining)
                .expect("OperationLeaseRegistry condvar wait poisoned");
            inner = guard;
            if result.timed_out() && !inner.active.is_empty() {
                return false;
            }
        }
        true
    }
}

/// RAII operation lease handle; automatically releases on drop.
#[derive(Debug)]
pub struct OperationLease {
    id: u64,
    registry: Arc<(Mutex<LeaseRegistryInner>, Condvar)>,
    released: bool,
}

impl OperationLease {
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        let (lock, cvar) = &*self.registry;
        if let Ok(mut inner) = lock.lock() {
            inner.active.remove(&self.id);
            if inner.active.is_empty() {
                cvar.notify_all();
            }
        }
    }
}

impl Drop for OperationLease {
    fn drop(&mut self) {
        self.release_inner();
    }
}

/// Post-shell progressive hydration waves scheduled inside the `<1000ms` startup budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StartupWave {
    /// Wave 1 (`16ms`): attach `ChannelEventSink` receiver & resolve custom fonts directory.
    Wave1EventsAndFonts,
    /// Wave 2 (`70ms`): initialize `FileIdentityCache` and install `WatchManager` specs.
    Wave2WatchAndIdentity,
    /// Wave 3 (`150ms`): validate collection entries for broken/moved files & load recovery drafts.
    Wave3ValidationAndRecovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledWave {
    pub wave: StartupWave,
    pub delay: Duration,
}

/// Manages the `<1000ms` progressive startup budget and wave schedule (ported from `startupScheduler.ts`).
#[derive(Debug, Clone)]
pub struct StartupScheduler {
    started_at: Instant,
    max_delay: Duration,
    pub progress: StartupProgress,
    scheduled_waves: Vec<ScheduledWave>,
    completed_waves: HashSet<StartupWave>,
    finished: bool,
}

impl Default for StartupScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupScheduler {
    pub fn new() -> Self {
        Self::with_budget(Duration::from_millis(STARTUP_MAX_DELAY_MS))
    }

    pub fn with_budget(max_delay: Duration) -> Self {
        Self {
            started_at: Instant::now(),
            max_delay,
            progress: StartupProgress {
                stage: StartupStage::Booting,
                label: "Starting Collectives...".into(),
                progress: 10,
                blocking_shell: true,
            },
            scheduled_waves: Vec::new(),
            completed_waves: HashSet::new(),
            finished: false,
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.elapsed().as_millis() as u64
    }

    pub fn remaining_budget(&self) -> Duration {
        self.max_delay.saturating_sub(self.elapsed())
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn set_stage(
        &mut self,
        stage: StartupStage,
        label: impl Into<String>,
        progress: u8,
        blocking_shell: bool,
    ) {
        if self.finished {
            return;
        }
        self.progress = StartupProgress {
            stage,
            label: label.into(),
            progress: progress.min(100),
            blocking_shell,
        };
    }

    /// Release the shell for immediate interactive paint while background waves hydrate.
    pub fn release_shell(&mut self, label: impl Into<String>) {
        if self.finished {
            return;
        }
        self.progress = StartupProgress {
            stage: StartupStage::Hydrating,
            label: label.into(),
            progress: 85,
            blocking_shell: false,
        };
    }

    /// Schedule a background wave clamped strictly inside the remaining `<1000ms` startup budget.
    pub fn schedule_wave(&mut self, wave: StartupWave, requested_delay_ms: u64) -> Duration {
        if self.completed_waves.contains(&wave) {
            return Duration::ZERO;
        }
        let clamped = Duration::from_millis(requested_delay_ms).min(self.remaining_budget());
        if let Some(existing) = self.scheduled_waves.iter_mut().find(|w| w.wave == wave) {
            existing.delay = clamped;
        } else {
            self.scheduled_waves.push(ScheduledWave {
                wave,
                delay: clamped,
            });
        }
        clamped
    }

    pub fn pending_waves(&self) -> Vec<ScheduledWave> {
        self.scheduled_waves
            .iter()
            .copied()
            .filter(|entry| !self.completed_waves.contains(&entry.wave))
            .collect()
    }

    pub fn complete_wave(&mut self, wave: StartupWave) {
        self.completed_waves.insert(wave);
        let completed_count = self.completed_waves.len();
        if completed_count >= 3 {
            self.finish();
        } else if !self.finished {
            self.progress.progress = (85 + completed_count as u8 * 5).min(99);
            self.progress.blocking_shell = false;
        }
    }

    /// Enforce the hard 1000ms startup watchdog; forces `StartupProgress::ready()` if expired.
    pub fn check_deadline(&mut self) -> bool {
        if !self.finished && self.elapsed() >= self.max_delay {
            self.finish();
            return true;
        }
        false
    }

    pub fn finish(&mut self) {
        self.finished = true;
        self.progress = StartupProgress::ready();
    }
}

/// Result of the main-window safe-close barrier (`try_prepare_close`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClosePreparationOutcome {
    ReadyToClose,
    BlockedByLeases(Vec<String>),
    BlockedBySaveError(String),
    BlockedByQuickNotes(String),
}

/// Central GPUI state coordinator uniting backend runtime, UI preferences, collections,
/// active document session, navigation/tabs, Quick Notes companion workspace, operation leases,
/// progressive startup scheduler, and live backend event routing.
pub struct AppStore {
    pub runtime: BackendRuntime,
    pub settings: Settings,
    pub settings_load_issue: Option<String>,
    pub cached_startup_theme: Option<StartupThemeSnapshot>,
    pub custom_fonts_dir: Option<String>,

    pub collections: CollectionsState,
    pub document: DocumentSession,
    pub file_cache: CollectionFileCache,
    pub navigation: NavigationState,
    pub quick_notes: QuickNotesWorkspace,

    pub leases: OperationLeaseRegistry,
    pub startup: StartupScheduler,

    pub active_modal: ModalKind,
    pub notice: Option<NoticeBanner>,

    pub expanded_nodes: HashMap<String, bool>,
    pub selected_entry_id: Option<String>,
    pub is_sidebar_open: bool,
    pub sidebar_width: f32,
    pub sidebar_pinned: bool,
    pub is_reference_panel_open: bool,
    pub pending_recovery_drafts: Vec<EditorRecoveryDraft>,

    persisted_ui: PersistedUiState,
    event_receiver: Option<Receiver<BackendEvent>>,
}

impl AppStore {
    /// Construct a new `AppStore`, reading cached startup theme & UI preferences synchronously.
    pub fn new(runtime: BackendRuntime) -> Self {
        let cached_startup_theme = runtime.ui_state_store.load_startup_theme();
        let persisted_ui = runtime.ui_state_store.load_ui_state();
        let sidebar_width = persisted_ui
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);

        Self {
            runtime,
            settings: Settings::default(),
            settings_load_issue: None,
            cached_startup_theme,
            custom_fonts_dir: None,
            collections: CollectionsState::new(),
            document: DocumentSession::new(),
            file_cache: CollectionFileCache::new(),
            navigation: NavigationState::new(),
            quick_notes: QuickNotesWorkspace::new(),
            leases: OperationLeaseRegistry::new(),
            startup: StartupScheduler::new(),
            active_modal: ModalKind::None,
            notice: None,
            expanded_nodes: HashMap::new(),
            selected_entry_id: None,
            is_sidebar_open: true,
            sidebar_width,
            sidebar_pinned: true,
            is_reference_panel_open: false,
            pending_recovery_drafts: Vec::new(),
            persisted_ui,
            event_receiver: None,
        }
    }

    pub fn persisted_ui(&self) -> &PersistedUiState {
        &self.persisted_ui
    }

    fn save_persisted_ui(&self) {
        let _ = self
            .runtime
            .ui_state_store
            .save_ui_state(&self.persisted_ui);
    }

    pub fn set_persisted_selected_entry(&mut self, entry_id: Option<String>) {
        self.selected_entry_id = entry_id.clone();
        self.persisted_ui.last_selected_entry_id = entry_id;
        self.save_persisted_ui();
    }

    pub fn set_notice(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        severity: NoticeSeverity,
    ) {
        self.notice = Some(NoticeBanner {
            title: title.into(),
            message: message.into(),
            severity,
        });
    }

    pub fn clear_notice(&mut self) {
        self.notice = None;
    }

    pub fn set_modal(&mut self, modal: ModalKind) {
        self.active_modal = modal;
    }

    pub fn close_modal(&mut self) {
        self.active_modal = ModalKind::None;
    }

    /// Phase 0 + Critical Path: load settings (with recovery check), collections, last active
    /// collection (with deferred watch/validation), restore last selected note in a single read,
    /// release the shell for first paint, and schedule Waves 1–3 within the `<1000ms` budget.
    pub fn run_startup_critical_path(&mut self) -> Result<(), String> {
        self.startup.set_stage(
            StartupStage::LoadingWorkspace,
            "Loading workspace...",
            25,
            true,
        );

        match services::load_settings_checked(&self.runtime.services) {
            Ok(loaded) => {
                self.settings = loaded;
                self.settings_load_issue = None;
                let snapshot = startup_theme_snapshot_from_settings(&self.settings);
                let _ = self.runtime.ui_state_store.save_startup_theme(&snapshot);
                self.cached_startup_theme = Some(snapshot);
            }
            Err(error) => {
                self.settings = Settings::default();
                if is_settings_recovery_error(&error) {
                    self.settings_load_issue = Some(error.clone());
                    self.active_modal = ModalKind::SettingsRecovery;
                    self.set_notice("Settings need recovery", error, NoticeSeverity::Warning);
                } else {
                    self.set_notice("Failed to load settings", error, NoticeSeverity::Warning);
                }
            }
        }

        if let Err(error) = self.collections.load_collections(&self.runtime.services) {
            self.set_notice(
                "Could not load collections",
                error.clone(),
                NoticeSeverity::Error,
            );
            self.release_shell_and_schedule_waves();
            return Err(error);
        }

        let saved_collection_id = self.persisted_ui.last_active_collection_id.clone();
        let saved_entry_id = self.persisted_ui.last_selected_entry_id.clone();

        let matched_saved_collection = saved_collection_id
            .as_deref()
            .filter(|id| self.collections.get_collection(id).is_some())
            .map(str::to_string);
        let restored_saved = matched_saved_collection.is_some();
        let target_collection_id = matched_saved_collection
            .or_else(|| pick_fallback_collection_id(&self.collections.collections));

        if let Some(collection_id) = target_collection_id {
            match self.collections.open_collection(
                &self.runtime.services,
                &self.runtime.watch_state,
                &self.runtime.identity_cache,
                &self.runtime.ui_state_store,
                &collection_id,
                &self.expanded_nodes,
                true,
            ) {
                Ok(_) => {
                    self.persisted_ui.last_active_collection_id = Some(collection_id.clone());
                    if !restored_saved {
                        self.persisted_ui.last_selected_entry_id = None;
                    }
                    self.document
                        .set_recovery_collection_id(Some(&collection_id));

                    if restored_saved && let Some(entry_id) = saved_entry_id {
                        self.startup.set_stage(
                            StartupStage::OpeningNote,
                            "Opening last note...",
                            65,
                            true,
                        );
                        self.restore_last_selected_entry(&collection_id, &entry_id);
                    }
                    self.start_active_collection_preload();
                }
                Err(error) => {
                    self.set_notice(
                        "Could not open collection",
                        error.clone(),
                        NoticeSeverity::Error,
                    );
                    self.release_shell_and_schedule_waves();
                    return Err(error);
                }
            }
        }

        self.release_shell_and_schedule_waves();
        Ok(())
    }

    fn release_shell_and_schedule_waves(&mut self) {
        self.startup.release_shell("Hydrating workspace...");
        self.startup
            .schedule_wave(StartupWave::Wave1EventsAndFonts, WAVE1_DELAY_MS);
        self.startup
            .schedule_wave(StartupWave::Wave2WatchAndIdentity, WAVE2_DELAY_MS);
        self.startup
            .schedule_wave(StartupWave::Wave3ValidationAndRecovery, WAVE3_DELAY_MS);
    }

    fn restore_last_selected_entry(&mut self, collection_id: &str, entry_id: &str) {
        let Some(collection) = self.collections.get_collection(collection_id).cloned() else {
            return;
        };

        // Case 1: Entry exists directly in manifest (File / Group / FolderRef).
        if let Some(entry) = find_entry_by_id(&collection.entries, entry_id) {
            if let Some(ancestors) = find_ancestor_group_ids(&collection.entries, entry_id) {
                for group_id in ancestors {
                    self.expanded_nodes.insert(group_id, true);
                }
            }
            if matches!(entry, Entry::File { .. }) {
                let _ = self.select_entry(Some(entry_id.to_string()));
            }
            return;
        }

        // Case 2: Entry ID is a FolderRef child file path — expand ancestor groups + FolderRef.
        if let Some((folder_ref_id, folder_ref_path)) =
            find_containing_folder_ref(&collection.entries, entry_id)
        {
            if let Some(ancestors) = find_ancestor_group_ids(&collection.entries, &folder_ref_id) {
                for group_id in ancestors {
                    self.expanded_nodes.insert(group_id, true);
                }
            }
            self.expanded_nodes.insert(folder_ref_id, true);
            let _ = self
                .collections
                .load_folder_ref_children(&self.runtime.services, &folder_ref_path);
            let _ = self.select_entry(Some(entry_id.to_string()));
        }
    }

    /// Execute one background startup hydration wave.
    pub fn run_startup_wave(&mut self, wave: StartupWave) {
        match wave {
            StartupWave::Wave1EventsAndFonts => {
                if self.event_receiver.is_none() {
                    self.event_receiver = Some(self.runtime.event_sink.subscribe());
                }
                let has_custom_fonts = self
                    .settings
                    .custom_fonts
                    .as_ref()
                    .is_some_and(|fonts| !fonts.is_empty());
                if has_custom_fonts && let Ok(dir) = services::get_fonts_dir(&self.runtime.services)
                {
                    self.custom_fonts_dir = Some(dir);
                }
            }
            StartupWave::Wave2WatchAndIdentity => {
                if self.collections.active_collection_id.is_some() {
                    let _ = self.collections.hydrate_active_collection_watch(
                        &self.runtime.services,
                        &self.runtime.watch_state,
                        &self.runtime.identity_cache,
                        &self.expanded_nodes,
                    );
                }
            }
            StartupWave::Wave3ValidationAndRecovery => {
                if let Some(active_id) = self.collections.active_collection_id.clone() {
                    let _ = self.collections.validate_collection_entries(
                        &self.runtime.services,
                        &self.runtime.identity_cache,
                        &active_id,
                    );
                }
                self.refresh_recovery_drafts();
            }
        }
        self.startup.complete_wave(wave);
    }

    /// Execute all pending startup waves synchronously (useful for headless GPUI startup or tests).
    pub fn run_all_startup_waves(&mut self) {
        let pending = self.startup.pending_waves();
        for item in pending {
            self.run_startup_wave(item.wave);
        }
        self.startup.finish();
    }

    pub fn refresh_recovery_drafts(&mut self) {
        self.pending_recovery_drafts = DocumentSession::list_pending_recovery_drafts(
            &self.runtime.services,
            &self.runtime.ui_state_store,
        );
    }

    /// Attach event receiver immediately if Wave 1 hasn't run yet.
    pub fn ensure_event_subscription(&mut self) {
        if self.event_receiver.is_none() {
            self.event_receiver = Some(self.runtime.event_sink.subscribe());
        }
    }

    /// Drain all queued `BackendEvent` messages from `ChannelEventSink` and route them to state.
    pub fn poll_backend_events(&mut self) -> usize {
        let mut events = Vec::new();
        if let Some(ref rx) = self.event_receiver {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        let count = events.len();
        for event in events {
            self.handle_backend_event(event);
        }
        count
    }

    fn handle_backend_event(&mut self, event: BackendEvent) {
        match event {
            BackendEvent::CollectionMetadataChangedV2(delta) => {
                let outcome = self.collections.handle_collection_delta_v2(
                    &self.runtime.services,
                    &self.runtime.watch_state,
                    &delta,
                    &self.expanded_nodes,
                );
                if !outcome.continuity_deltas.is_empty() {
                    let selected = self.selected_entry_id.clone();
                    let _ = self.document.apply_metadata_continuity(
                        &self.runtime.services,
                        &self.runtime.ui_state_store,
                        selected.as_deref(),
                        &outcome.continuity_deltas,
                    );
                    self.navigation.invalidate_link_cache();
                }
            }
            BackendEvent::WatchChangesV2(batch) => {
                // Wake retryable FolderRef reads if a matching child changed.
                let active_id = self.collections.active_collection_id.clone();
                if active_id.as_deref() == Some(batch.collection_id.as_str())
                    && let Some(active) = self.collections.active_collection().cloned()
                {
                    for (folder_ref_id, folder_ref_root) in collect_folder_refs(&active.entries) {
                        if let Some(intent) = self
                            .collections
                            .folder_ref_readiness
                            .matching_retryable_intent(&batch, &folder_ref_root, &folder_ref_id)
                        {
                            let _ = self.select_entry(Some(intent.child_path));
                            break;
                        }
                    }
                }

                let outcome = self.collections.handle_filesystem_changes_v2(
                    &self.runtime.services,
                    &self.runtime.watch_state,
                    &batch,
                    &self.expanded_nodes,
                );
                if outcome.invalidate_link_cache {
                    self.navigation.invalidate_link_cache();
                }
                if !outcome.continuity_deltas.is_empty() {
                    let selected = self.selected_entry_id.clone();
                    let _ = self.document.apply_metadata_continuity(
                        &self.runtime.services,
                        &self.runtime.ui_state_store,
                        selected.as_deref(),
                        &outcome.continuity_deltas,
                    );
                }
                for (changed_path, modified) in outcome.changed_paths {
                    self.file_cache.invalidate_path(&changed_path);
                    if modified {
                        self.handle_open_file_external_change(&changed_path);
                    }
                }
                for change in &batch.changes {
                    self.file_cache.invalidate_path(&change.path);
                    if let Some(ref child) = change.changed_file_path {
                        self.file_cache.invalidate_path(child);
                    }
                }
                // Reload any expanded FolderRef directories affected by this batch.
                let affected_folders: Vec<String> = self
                    .collections
                    .folder_ref_children
                    .keys()
                    .cloned()
                    .collect();
                for change in &batch.changes {
                    let changed_norm = normalize_path_key(
                        change.changed_file_path.as_deref().unwrap_or(&change.path),
                    );
                    for folder_norm in &affected_folders {
                        if (changed_norm == *folder_norm
                            || changed_norm.starts_with(&format!("{folder_norm}/")))
                            && let Some(orig) = self.resolve_folder_ref_original_path(folder_norm)
                        {
                            let _ = self
                                .collections
                                .load_folder_ref_children(&self.runtime.services, &orig);
                        }
                    }
                }
            }
            BackendEvent::FsEntryChanged(kind) => match kind {
                FsEntryChangeKind::Modified { path, .. } => {
                    self.file_cache.invalidate_path(&path);
                    self.navigation.invalidate_link_cache();
                    self.handle_open_file_external_change(&path);
                }
                FsEntryChangeKind::Deleted { entry_id, path } => {
                    self.file_cache.invalidate_path(&path);
                    self.navigation.invalidate_link_cache();
                    self.collections.handle_entry_deleted(&entry_id, &path);
                }
                FsEntryChangeKind::Renamed {
                    entry_id,
                    old_path,
                    new_path,
                } => {
                    self.file_cache.rename_path(&old_path, &new_path);
                    self.navigation.invalidate_link_cache();
                    if let Some(active_id) = self.collections.active_collection_id.clone() {
                        self.navigation
                            .tabs
                            .update_tab_path(&active_id, &old_path, &new_path);
                        let _ = self.collections.relink_entry(
                            &self.runtime.services,
                            &self.runtime.watch_state,
                            &self.runtime.identity_cache,
                            &entry_id,
                            &new_path,
                            &self.expanded_nodes,
                        );
                    }
                }
                FsEntryChangeKind::FolderChanged { path, .. } => {
                    self.navigation.invalidate_link_cache();
                    let _ = self
                        .collections
                        .load_folder_ref_children(&self.runtime.services, &path);
                }
            },
            BackendEvent::WatchRescanNeeded { collection_id, .. } => {
                self.navigation.invalidate_link_cache();
                if let Ok(deltas) = self.collections.reconcile_collection_snapshot(
                    &self.runtime.services,
                    &self.runtime.watch_state,
                    &collection_id,
                    &self.expanded_nodes,
                ) {
                    let selected = self.selected_entry_id.clone();
                    let _ = self.document.apply_metadata_continuity(
                        &self.runtime.services,
                        &self.runtime.ui_state_store,
                        selected.as_deref(),
                        &deltas,
                    );
                }
            }
            BackendEvent::CollectionChanged { .. } => {
                self.navigation.invalidate_link_cache();
                let _ = self.collections.load_collections(&self.runtime.services);
            }
            BackendEvent::SettingsChanged(updated) => {
                self.settings = *updated;
                let snapshot = startup_theme_snapshot_from_settings(&self.settings);
                let _ = self.runtime.ui_state_store.save_startup_theme(&snapshot);
                self.cached_startup_theme = Some(snapshot);
            }
        }
    }

    fn resolve_folder_ref_original_path(&self, normalized_key: &str) -> Option<String> {
        let active = self.collections.active_collection()?;
        collect_folder_refs(&active.entries)
            .into_iter()
            .find(|(_, path)| normalize_path_key(path) == normalized_key)
            .map(|(_, path)| path)
    }

    fn handle_open_file_external_change(&mut self, changed_path: &str) {
        let action = self
            .document
            .handle_filesystem_change(&self.runtime.services, changed_path);
        if action == FilesystemChangeAction::ReloadClean {
            let _ = self
                .document
                .reload_and_discard(&self.runtime.services, &self.runtime.ui_state_store);
            self.sync_file_cache_after_active_save();
            self.refresh_active_reference_panels();
        }
    }

    /// Start (or incrementally refresh) multi-threaded background file preloading for the active collection.
    pub fn start_active_collection_preload(&mut self) {
        let Some(active) = self.collections.active_collection().cloned() else {
            self.file_cache.release_collection();
            return;
        };
        let mut priority_paths = Vec::new();
        if let Some(open_path) = self.document.open_file_path.clone() {
            priority_paths.push(open_path);
        }
        for tab in self.navigation.tabs.get_tabs(Some(&active.id)) {
            if !priority_paths
                .iter()
                .any(|p| paths_equal(Some(p.as_str()), Some(&tab.path)))
            {
                priority_paths.push(tab.path.clone());
            }
        }
        self.file_cache.start_collection_preload(
            &active,
            self.runtime.services.clone(),
            &priority_paths,
        );
    }

    /// Drain completed background preload results and evict closed-tab files older than 60s.
    /// Returns `true` if cache or preload progress changed.
    pub fn poll_file_cache(&mut self, now: Instant) -> bool {
        let preload_changed = self.file_cache.poll_preload(now);
        let active_col_id = self.collections.active_collection_id.clone();
        let open_file_path = self.document.open_file_path.clone();
        let tabs = &self.navigation.tabs;
        let evicted = self.file_cache.evict_expired_closed_tabs(now, |path| {
            paths_equal(open_file_path.as_deref(), Some(path))
                || tabs.has_path(active_col_id.as_deref(), Some(path))
        });
        preload_changed || evicted > 0
    }

    /// Sync the in-memory file cache after saving or reloading the active document.
    pub fn sync_file_cache_after_active_save(&mut self) {
        let Some(path) = self.document.open_file_path.clone() else {
            return;
        };
        let now = Instant::now();
        if self.file_cache.is_cached(&path) {
            self.file_cache.update_after_save(
                &path,
                &self.document.open_file_content,
                &self.document.version_token,
                self.document.file_kind,
                now,
            );
        } else if let Some(col_id) = self.collections.active_collection_id.clone() {
            let snapshot = tauri_app_lib::application::domain::FileSnapshot {
                content: self.document.open_file_content.clone(),
                version_token: self.document.version_token.clone(),
                file_kind: self.document.file_kind.map(|k| match k {
                    DocumentFileKind::Markdown => "markdown".into(),
                    DocumentFileKind::TextSource => "text-source".into(),
                    DocumentFileKind::Image => "image".into(),
                    DocumentFileKind::Audio => "audio".into(),
                    DocumentFileKind::Video => "video".into(),
                    DocumentFileKind::Pdf => "pdf".into(),
                }),
                had_utf8_bom: None,
                line_ending: None,
                byte_size: Some(self.document.open_file_content.len() as u64),
            };
            self.file_cache
                .insert_foreground_loaded(&col_id, &path, None, snapshot, now);
        }
    }

    fn flush_active_document_and_sync_cache(&mut self) -> bool {
        if !self.document.is_dirty || self.document.is_read_only {
            return true;
        }
        let ok = self
            .document
            .flush_pending_save(&self.runtime.services, &self.runtime.ui_state_store);
        if ok {
            self.sync_file_cache_after_active_save();
        }
        ok
    }

    /// Close the currently active collection after enforcing the save barrier and immediately
    /// release all cached file contents and background preload workers.
    pub fn close_collection(&mut self) -> Result<bool, String> {
        if self.collections.active_collection_id.is_none() {
            self.file_cache.release_collection();
            return Ok(true);
        }
        if !self.flush_active_document_and_sync_cache() {
            return Ok(false);
        }
        if !self
            .document
            .close_file(&self.runtime.services, &self.runtime.ui_state_store, false)
        {
            return Ok(false);
        }

        self.file_cache.release_collection();
        self.collections.active_collection_id = None;
        self.expanded_nodes.clear();
        self.selected_entry_id = None;
        self.is_reference_panel_open = false;
        self.navigation.clear_reference_panels();
        self.navigation.invalidate_link_cache();
        self.document.set_recovery_collection_id(None);

        self.persisted_ui.last_active_collection_id = None;
        self.persisted_ui.last_selected_entry_id = None;
        self.save_persisted_ui();
        Ok(true)
    }

    /// Switch active collection after enforcing the dirty-document save barrier.
    /// Immediately cancels and releases the previous collection's cached file contents.
    pub fn open_collection(&mut self, collection_id: &str) -> Result<bool, String> {
        if self.collections.active_collection_id.as_deref() == Some(collection_id) {
            return Ok(true);
        }
        if !self.flush_active_document_and_sync_cache() {
            return Ok(false);
        }
        if !self
            .document
            .close_file(&self.runtime.services, &self.runtime.ui_state_store, false)
        {
            return Ok(false);
        }

        // Immediately release cached files and cancel workers for the previous collection.
        self.file_cache.release_collection();
        self.expanded_nodes.clear();
        self.selected_entry_id = None;
        self.is_reference_panel_open = false;
        self.navigation.clear_reference_panels();
        self.navigation.invalidate_link_cache();

        self.collections.open_collection(
            &self.runtime.services,
            &self.runtime.watch_state,
            &self.runtime.identity_cache,
            &self.runtime.ui_state_store,
            collection_id,
            &self.expanded_nodes,
            false,
        )?;
        self.document
            .set_recovery_collection_id(Some(collection_id));

        self.persisted_ui.last_active_collection_id = Some(collection_id.to_string());
        self.persisted_ui.last_selected_entry_id = None;
        self.save_persisted_ui();
        self.start_active_collection_preload();
        Ok(true)
    }

    /// Serialized entry selection workflow (ported from `NavigationWorkflow.ts`):
    /// guards fast clicks via `selectionTransition`, flushes dirty drafts, opens manifest files
    /// or FolderRef child files, manages tabs & history, and refreshes Outline + Backlinks.
    pub fn select_entry(&mut self, entry_id: Option<String>) -> Result<bool, String> {
        let transition_token = self.navigation.begin_selection_transition();
        let Some(active_collection) = self.collections.active_collection().cloned() else {
            return Ok(false);
        };
        let collection_id = active_collection.id.clone();

        let Some(target_id) = entry_id else {
            if !self.document.close_file(
                &self.runtime.services,
                &self.runtime.ui_state_store,
                false,
            ) {
                return Ok(false);
            }
            if !self
                .navigation
                .is_selection_transition_current(transition_token)
            {
                return Ok(false);
            }
            self.selected_entry_id = None;
            self.navigation.clear_reference_panels();
            self.persisted_ui.last_selected_entry_id = None;
            self.save_persisted_ui();
            return Ok(true);
        };

        // Check manifest entry first.
        if let Some(entry) = find_entry_by_id(&active_collection.entries, &target_id) {
            match entry {
                Entry::File { id, path } => {
                    if self.selected_entry_id.as_deref() == Some(id.as_str())
                        && paths_equal(self.document.open_file_path.as_deref(), Some(path))
                    {
                        self.file_cache.mark_opened(path, Instant::now());
                        return Ok(true);
                    }
                    if !self.flush_active_document_and_sync_cache() {
                        return Ok(false);
                    }
                    let now = Instant::now();
                    let opened = if let Some(cached) = self.file_cache.get_and_touch(path, now) {
                        self.document.open_file_from_snapshot(
                            &self.runtime.services,
                            &self.runtime.ui_state_store,
                            path,
                            Some(id.clone()),
                            cached,
                            false,
                        )?
                    } else if let Some(snapshot) = self.document.open_file_returning_snapshot(
                        &self.runtime.services,
                        &self.runtime.ui_state_store,
                        path,
                        Some(id.clone()),
                        false,
                    )? {
                        self.file_cache.insert_foreground_loaded(
                            &collection_id,
                            path,
                            None,
                            snapshot,
                            now,
                        );
                        true
                    } else {
                        false
                    };
                    if !opened
                        || !self
                            .navigation
                            .is_selection_transition_current(transition_token)
                    {
                        return Ok(false);
                    }
                    self.selected_entry_id = Some(id.clone());
                    self.navigation.tabs.ensure_tab(&collection_id, id, path);
                    self.navigation.record_navigation(NavigationItem {
                        collection_id: collection_id.clone(),
                        entry_id: id.clone(),
                        path: path.clone(),
                        display_name: tab_label_for_path(path),
                        entry_type: "file".into(),
                    });
                    self.persisted_ui.last_selected_entry_id = Some(id.clone());
                    self.save_persisted_ui();
                    self.refresh_active_reference_panels();
                    return Ok(true);
                }
                Entry::Group { id, .. } | Entry::FolderRef { id, .. } => {
                    self.selected_entry_id = Some(id.clone());
                    return Ok(true);
                }
            }
        }

        // Otherwise treat `target_id` as a FolderRef child file path.
        if let Some((folder_ref_id, folder_ref_root)) =
            find_containing_folder_ref(&active_collection.entries, &target_id)
        {
            if !self.flush_active_document_and_sync_cache() {
                return Ok(false);
            }
            let now = Instant::now();
            let expected_generation = self.document.begin_folder_ref_snapshot();
            let snapshot = if let Some(cached) = self.file_cache.get_and_touch(&target_id, now) {
                cached
            } else {
                let cursor = self.collections.get_folder_ref_watch_cursor(&collection_id);
                let intent = FolderRefIntent {
                    collection_id: collection_id.clone(),
                    folder_ref_entry_id: folder_ref_id,
                    root_path: folder_ref_root.clone(),
                    child_path: target_id.clone(),
                    stream_id: cursor
                        .as_ref()
                        .map(|c| c.stream_id.clone())
                        .unwrap_or_default(),
                    subscription_epoch: cursor
                        .as_ref()
                        .map(|c| c.subscription_epoch.clone())
                        .unwrap_or_default(),
                    generation: expected_generation,
                };
                self.collections
                    .folder_ref_readiness
                    .begin_intent(intent.clone());
                let loaded = self
                    .collections
                    .folder_ref_readiness
                    .resolve_intent_blocking(&self.runtime.services, &intent)
                    .map_err(|error| error.to_string())?;
                self.file_cache.insert_foreground_loaded(
                    &collection_id,
                    &target_id,
                    Some(folder_ref_root),
                    loaded.clone(),
                    now,
                );
                loaded
            };
            if !self
                .navigation
                .is_selection_transition_current(transition_token)
            {
                return Ok(false);
            }
            let committed = self.document.commit_folder_ref_snapshot(
                &target_id,
                Some(target_id.clone()),
                snapshot,
                expected_generation,
                false,
            );
            if !committed {
                return Ok(false);
            }
            self.selected_entry_id = Some(target_id.clone());
            self.navigation
                .tabs
                .ensure_tab(&collection_id, &target_id, &target_id);
            self.navigation.record_navigation(NavigationItem {
                collection_id: collection_id.clone(),
                entry_id: target_id.clone(),
                path: target_id.clone(),
                display_name: tab_label_for_path(&target_id),
                entry_type: "folder-ref-file".into(),
            });
            self.persisted_ui.last_selected_entry_id = Some(target_id);
            self.save_persisted_ui();
            self.refresh_active_reference_panels();
            return Ok(true);
        }

        // Fallback: check if `target_id` matches a manifest file's path directly.
        if let Some(found_id) = find_entry_id_by_path(&active_collection.entries, &target_id) {
            return self.select_entry(Some(found_id));
        }

        Ok(false)
    }

    /// Open a tab by selecting its entry or FolderRef child path.
    pub fn open_tab(&mut self, tab: &TabItem) -> Result<bool, String> {
        self.select_entry(Some(tab.entry_id.clone()))
    }

    /// Close a specific tab; if it is active, enforces save barrier and activates right-then-left neighbor.
    /// Marks the closed file in `file_cache` so its memory is freed after 60s if not reopened.
    pub fn close_tab(&mut self, path: &str) -> Result<bool, String> {
        let Some(collection_id) = self.collections.active_collection_id.clone() else {
            return Ok(false);
        };
        let is_active = paths_equal(self.document.open_file_path.as_deref(), Some(path));
        if !is_active {
            self.navigation.tabs.remove_tab(&collection_id, path);
            self.file_cache.mark_tab_closed(path, Instant::now());
            return Ok(true);
        }

        let next_tab = self
            .navigation
            .tabs
            .get_next_tab_after_close(&collection_id, path);
        if !self.flush_active_document_and_sync_cache() {
            return Ok(false);
        }
        if !self
            .document
            .close_file(&self.runtime.services, &self.runtime.ui_state_store, false)
        {
            return Ok(false);
        }
        self.navigation.tabs.remove_tab(&collection_id, path);
        self.file_cache.mark_tab_closed(path, Instant::now());

        if let Some(next) = next_tab {
            self.select_entry(Some(next.entry_id))
        } else {
            self.selected_entry_id = None;
            self.navigation.clear_reference_panels();
            self.persisted_ui.last_selected_entry_id = None;
            self.save_persisted_ui();
            Ok(true)
        }
    }

    /// Close the currently active tab (`Ctrl+W`).
    pub fn close_active_tab(&mut self) -> Result<bool, String> {
        let Some(active_path) = self.document.open_file_path.clone() else {
            return Ok(false);
        };
        self.close_tab(&active_path)
    }

    /// Two-phase back/forward history navigation (cancels cursor advance if dirty switch is blocked).
    pub fn navigate_history(&mut self, direction: HistoryDirection) -> Result<bool, String> {
        let Some(collection_id) = self.collections.active_collection_id.clone() else {
            return Ok(false);
        };
        let Some(target) = self
            .navigation
            .peek_history_target(&collection_id, direction)
        else {
            return Ok(false);
        };
        match self.select_entry(Some(target.entry_id)) {
            Ok(true) => Ok(true),
            Ok(false) => {
                self.navigation.cancel_history_navigation(&collection_id);
                Ok(false)
            }
            Err(error) => {
                self.navigation.cancel_history_navigation(&collection_id);
                Err(error)
            }
        }
    }

    /// Refresh Outline headings and Backlinks for the currently open Markdown document.
    pub fn refresh_active_reference_panels(&mut self) {
        if self.document.file_kind == Some(DocumentFileKind::Markdown) {
            self.navigation
                .refresh_outline(&self.document.current_content);
            if let (Some(collection), Some(path)) = (
                self.collections.active_collection().cloned(),
                self.document.open_file_path.clone(),
            ) {
                self.navigation
                    .refresh_backlinks(&self.runtime.services, &collection, &path);
            }
        } else {
            self.navigation.clear_reference_panels();
        }
    }

    /// Persist settings through `AppServices`, honoring recovery confirmation when settings failed to load.
    pub fn save_settings(
        &mut self,
        next: Settings,
        recovery_confirmed: bool,
    ) -> Result<Option<String>, String> {
        let _lease = self.leases.acquire("settings");
        if self.settings_load_issue.is_some() && !recovery_confirmed {
            return Err("Settings recovery confirmation is required before saving.".into());
        }
        let backup = if self.settings_load_issue.is_some() {
            services::recover_settings(&self.runtime.services, next.clone())?
        } else {
            services::save_settings(&self.runtime.services, next.clone())?;
            None
        };
        self.settings = next;
        self.settings_load_issue = None;
        let snapshot = startup_theme_snapshot_from_settings(&self.settings);
        let _ = self.runtime.ui_state_store.save_startup_theme(&snapshot);
        self.cached_startup_theme = Some(snapshot);
        Ok(backup)
    }

    pub fn set_sidebar_width(&mut self, width: f32) {
        let clamped = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        self.sidebar_width = clamped;
        self.persisted_ui.sidebar_width = clamped;
        self.save_persisted_ui();
    }

    pub fn toggle_sidebar(&mut self) {
        self.is_sidebar_open = !self.is_sidebar_open;
    }

    pub fn toggle_sidebar_pinned(&mut self) {
        self.sidebar_pinned = !self.sidebar_pinned;
        if self.sidebar_pinned {
            self.is_sidebar_open = true;
        }
    }

    pub fn toggle_reference_panel(&mut self) {
        self.is_reference_panel_open = !self.is_reference_panel_open;
        if self.is_reference_panel_open {
            self.refresh_active_reference_panels();
        }
    }

    pub fn toggle_expand(&mut self, node_id: &str) -> bool {
        let next = !self.expanded_nodes.get(node_id).copied().unwrap_or(false);
        self.set_expanded(node_id, next);
        next
    }

    pub fn set_expanded(&mut self, node_id: &str, expanded: bool) {
        self.expanded_nodes.insert(node_id.to_string(), expanded);
        if let Some(active) = self.collections.active_collection().cloned()
            && let Some(Entry::FolderRef { path, .. }) = find_entry_by_id(&active.entries, node_id)
        {
            if expanded {
                let _ = self
                    .collections
                    .load_folder_ref_children(&self.runtime.services, path);
            }
            let _ = self.collections.watch_active_collection(
                &self.runtime.services,
                &self.runtime.watch_state,
                &self.expanded_nodes,
            );
        }
    }

    /// Main-window safe-close coordinator:
    /// 1. Waits up to `lease_timeout` for active operation leases to drain.
    /// 2. Flushes any dirty document edits via `DocumentSession::close_file(..., false)`.
    /// 3. Flushes Quick Notes if open via `QuickNotesWorkspace::close`.
    /// 4. Persists UI state before signaling `ReadyToClose`.
    pub fn try_prepare_close(&mut self, lease_timeout: Duration) -> ClosePreparationOutcome {
        if !self.leases.wait_for_drain(lease_timeout) {
            return ClosePreparationOutcome::BlockedByLeases(self.leases.active_labels());
        }

        if self.document.is_dirty
            && !self.document.is_read_only
            && !self
                .document
                .flush_pending_save(&self.runtime.services, &self.runtime.ui_state_store)
        {
            let message = self
                .document
                .error
                .clone()
                .unwrap_or_else(|| "Unsaved document changes could not be saved".into());
            return ClosePreparationOutcome::BlockedBySaveError(message);
        }

        if self.quick_notes.is_open
            && !self.quick_notes.close(
                &self.runtime.services.quick_notes,
                &self.runtime.ui_state_store,
            )
        {
            let message = self
                .quick_notes
                .error
                .clone()
                .unwrap_or_else(|| "Quick Notes has unsaved drafts that need attention".into());
            return ClosePreparationOutcome::BlockedByQuickNotes(message);
        }

        self.file_cache.release_collection();
        self.save_persisted_ui();
        ClosePreparationOutcome::ReadyToClose
    }
}

fn pick_fallback_collection_id(
    collections: &[tauri_app_lib::application::domain::Collection],
) -> Option<String> {
    collections
        .iter()
        .max_by(|a, b| {
            (!a.entries.is_empty())
                .cmp(&!b.entries.is_empty())
                .then_with(|| a.updated_at.cmp(&b.updated_at))
                .then_with(|| b.id.cmp(&a.id))
        })
        .map(|c| c.id.clone())
}

fn find_ancestor_group_ids(entries: &[Entry], target_id: &str) -> Option<Vec<String>> {
    for entry in entries {
        match entry {
            Entry::File { id, .. } | Entry::FolderRef { id, .. } if id == target_id => {
                return Some(Vec::new());
            }
            Entry::Group { id, children, .. } => {
                if id == target_id {
                    return Some(Vec::new());
                }
                if let Some(mut nested) = find_ancestor_group_ids(children, target_id) {
                    nested.insert(0, id.clone());
                    return Some(nested);
                }
            }
            _ => {}
        }
    }
    None
}

fn collect_folder_refs(entries: &[Entry]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    fn visit(entries: &[Entry], out: &mut Vec<(String, String)>) {
        for entry in entries {
            match entry {
                Entry::FolderRef { id, path } => out.push((id.clone(), path.clone())),
                Entry::Group { children, .. } => visit(children, out),
                Entry::File { .. } => {}
            }
        }
    }
    visit(entries, &mut out);
    out
}

fn find_containing_folder_ref(entries: &[Entry], child_path: &str) -> Option<(String, String)> {
    let child_norm = normalize_path_key(child_path);
    let mut best: Option<(String, String, usize)> = None;
    for (id, root_path) in collect_folder_refs(entries) {
        let root_norm = normalize_path_key(&root_path);
        let prefix = format!("{root_norm}/");
        if child_norm.starts_with(&prefix) {
            let root_len = root_norm.len();
            if best
                .as_ref()
                .is_none_or(|(_, _, existing_len)| root_len > *existing_len)
            {
                best = Some((id, root_path, root_len));
            }
        }
    }
    best.map(|(id, root, _)| (id, root))
}

/// Convenience helper for converting a filesystem path to UTF-8 string across Windows & Linux.
pub fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tauri_app_lib::event_sink::EventSink;
    use tauri_app_lib::ipc::dto::{FilesystemChangeV2, FilesystemChangesV2};
    use tauri_app_lib::platform_paths::AppPaths;

    #[test]
    fn operation_lease_registry_blocks_drain_until_released() {
        let registry = OperationLeaseRegistry::new();
        assert!(!registry.has_active_leases());

        let lease_a = registry.acquire("archive");
        let lease_b = registry.acquire("settings");
        assert_eq!(registry.active_count(), 2);
        assert_eq!(registry.active_labels(), vec!["archive", "settings"]);
        assert!(!registry.wait_for_drain(Duration::from_millis(15)));

        lease_a.release();
        assert_eq!(registry.active_count(), 1);
        drop(lease_b);
        assert!(!registry.has_active_leases());
        assert!(registry.wait_for_drain(Duration::from_millis(50)));
    }

    #[test]
    fn startup_scheduler_clamps_waves_and_enforces_deadline() {
        let mut scheduler = StartupScheduler::with_budget(Duration::from_millis(200));
        scheduler.release_shell("Hydrating...");
        assert!(!scheduler.progress.blocking_shell);
        assert_eq!(scheduler.progress.stage, StartupStage::Hydrating);

        let d1 = scheduler.schedule_wave(StartupWave::Wave1EventsAndFonts, 16);
        let d2 = scheduler.schedule_wave(StartupWave::Wave2WatchAndIdentity, 5000);
        assert!(d1 <= Duration::from_millis(16));
        assert!(d2 <= Duration::from_millis(200));
        assert_eq!(scheduler.pending_waves().len(), 2);

        scheduler.complete_wave(StartupWave::Wave1EventsAndFonts);
        scheduler.complete_wave(StartupWave::Wave2WatchAndIdentity);
        scheduler.complete_wave(StartupWave::Wave3ValidationAndRecovery);
        assert!(scheduler.is_finished());
        assert_eq!(scheduler.progress.stage, StartupStage::Ready);
        assert_eq!(scheduler.progress.progress, 100);

        // Hard deadline watchdog test with 0ms budget.
        let mut expired = StartupScheduler::with_budget(Duration::ZERO);
        assert!(expired.check_deadline());
        assert!(expired.is_finished());
        assert!(!expired.progress.blocking_shell);
    }

    #[test]
    fn app_store_startup_restores_last_collection_and_note_and_runs_waves() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_root(temp.path());
        let notes_dir = temp.path().join("notes");
        fs::create_dir_all(&notes_dir).unwrap();
        let note_path = notes_dir.join("Welcome.md");
        fs::write(&note_path, "# Welcome\n\nHello Collectives!").unwrap();

        // Seed collection + persisted UI state in first session.
        let (col_id, entry_id) = {
            let runtime = BackendRuntime::initialize(paths.clone()).unwrap();
            let mut store = AppStore::new(runtime);
            let col = store
                .collections
                .create_collection(&store.runtime.services, "Knowledge")
                .unwrap();
            store.open_collection(&col.id).unwrap();
            let deltas = store
                .collections
                .add_files(
                    &store.runtime.services,
                    &store.runtime.watch_state,
                    &store.runtime.identity_cache,
                    &[path_to_string(&note_path)],
                    None,
                    &store.expanded_nodes,
                )
                .unwrap();
            let entry_id = deltas[0].entry_id.clone();
            assert!(store.select_entry(Some(entry_id.clone())).unwrap());
            assert_eq!(store.navigation.active_outline.len(), 1);
            assert_eq!(store.navigation.active_outline[0].text, "Welcome");
            (col.id, entry_id)
        };

        // Restart AppStore and run progressive startup critical path + Waves 1-3.
        let runtime2 = BackendRuntime::initialize(paths).unwrap();
        let mut store2 = AppStore::new(runtime2);
        store2.run_startup_critical_path().unwrap();
        assert!(!store2.startup.progress.blocking_shell);
        assert_eq!(
            store2.collections.active_collection_id.as_deref(),
            Some(col_id.as_str())
        );
        assert_eq!(store2.selected_entry_id.as_deref(), Some(entry_id.as_str()));
        assert_eq!(
            store2.document.current_content,
            "# Welcome\n\nHello Collectives!"
        );
        assert_eq!(store2.navigation.tabs.get_tabs(Some(&col_id)).len(), 1);

        store2.run_all_startup_waves();
        assert!(store2.startup.is_finished());
        assert_eq!(store2.startup.progress.stage, StartupStage::Ready);
        assert!(store2.cached_startup_theme.is_some());
    }

    #[test]
    fn app_store_tabs_history_event_polling_and_safe_close_barriers() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let mut store = AppStore::new(runtime);
        store.run_startup_critical_path().unwrap();
        store.run_all_startup_waves();

        let notes_dir = temp.path().join("workspace");
        fs::create_dir_all(&notes_dir).unwrap();
        let alpha = notes_dir.join("Alpha.md");
        let beta = notes_dir.join("Beta.md");
        fs::write(&alpha, "# Alpha\nSee [[Beta]]").unwrap();
        fs::write(&beta, "# Beta\nBody").unwrap();

        let col = store
            .collections
            .create_collection(&store.runtime.services, "Work")
            .unwrap();
        store.open_collection(&col.id).unwrap();
        let deltas = store
            .collections
            .add_files(
                &store.runtime.services,
                &store.runtime.watch_state,
                &store.runtime.identity_cache,
                &[path_to_string(&alpha), path_to_string(&beta)],
                None,
                &store.expanded_nodes,
            )
            .unwrap();
        let alpha_id = deltas
            .iter()
            .find(|d| paths_equal(d.path.as_deref(), Some(&path_to_string(&alpha))))
            .unwrap()
            .entry_id
            .clone();
        let beta_id = deltas
            .iter()
            .find(|d| paths_equal(d.path.as_deref(), Some(&path_to_string(&beta))))
            .unwrap()
            .entry_id
            .clone();

        assert!(store.select_entry(Some(alpha_id.clone())).unwrap());
        assert!(store.select_entry(Some(beta_id.clone())).unwrap());
        assert_eq!(store.navigation.tabs.get_tabs(Some(&col.id)).len(), 2);
        assert_eq!(store.navigation.active_backlinks.len(), 1);
        assert_eq!(store.navigation.active_backlinks[0].entry_id, alpha_id);

        // History back -> Alpha, forward -> Beta.
        assert!(store.navigate_history(HistoryDirection::Back).unwrap());
        assert_eq!(store.selected_entry_id.as_deref(), Some(alpha_id.as_str()));
        assert!(store.navigate_history(HistoryDirection::Forward).unwrap());
        assert_eq!(store.selected_entry_id.as_deref(), Some(beta_id.as_str()));

        // External file modification routed through ChannelEventSink cleanly reloads clean buffer.
        fs::write(&beta, "# Beta\nExternally updated").unwrap();
        let cursor = store
            .collections
            .get_folder_ref_watch_cursor(&col.id)
            .unwrap();
        store
            .runtime
            .event_sink
            .emit(BackendEvent::WatchChangesV2(FilesystemChangesV2 {
                collection_id: col.id.clone(),
                stream_id: cursor.stream_id,
                subscription_epoch: cursor.subscription_epoch,
                sequence: cursor.sequence + 1,
                overflow: false,
                changes: vec![FilesystemChangeV2 {
                    kind: "modified".into(),
                    entry_id: Some(beta_id.clone()),
                    path: path_to_string(&beta),
                    old_path: None,
                    changed_file_path: None,
                }],
            }));
        assert!(store.poll_backend_events() >= 1);
        assert_eq!(store.document.current_content, "# Beta\nExternally updated");

        // Close active tab selects neighbor (Alpha).
        assert!(store.close_active_tab().unwrap());
        assert_eq!(store.selected_entry_id.as_deref(), Some(alpha_id.as_str()));
        assert_eq!(store.navigation.tabs.get_tabs(Some(&col.id)).len(), 1);

        // Safe-close barrier: active operation lease blocks close until released.
        let lease = store.leases.acquire("archive");
        assert_eq!(
            store.try_prepare_close(Duration::from_millis(15)),
            ClosePreparationOutcome::BlockedByLeases(vec!["archive".into()])
        );
        lease.release();

        // Dirty draft flushes cleanly on safe close.
        store.document.update_content(
            &store.runtime.ui_state_store,
            "# Alpha\nUpdated before close".into(),
        );
        assert_eq!(
            store.try_prepare_close(Duration::from_millis(50)),
            ClosePreparationOutcome::ReadyToClose
        );
        assert_eq!(
            fs::read_to_string(&alpha).unwrap(),
            "# Alpha\nUpdated before close"
        );
    }

    #[test]
    fn settings_recovery_error_detection_and_confirmation_gate() {
        assert!(is_settings_recovery_error(
            "settings_invalid_file: bad json"
        ));
        assert!(is_settings_recovery_error("settings_future_version: v99"));
        assert!(!is_settings_recovery_error("other error"));

        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let mut store = AppStore::new(runtime);
        store.settings_load_issue = Some("settings_invalid_file: corrupted".into());

        // Unconfirmed save is rejected while recovery issue is active.
        assert!(store.save_settings(Settings::default(), false).is_err());

        // Confirmed recovery succeeds and clears the issue.
        let recovered = Settings {
            theme: "light".into(),
            ..Default::default()
        };
        assert!(store.save_settings(recovered, true).is_ok());
        assert!(store.settings_load_issue.is_none());
        assert_eq!(
            store
                .cached_startup_theme
                .as_ref()
                .and_then(|s| s.theme.as_deref()),
            Some("light")
        );
    }

    #[test]
    fn app_store_startup_falls_back_to_existing_collection_when_last_active_missing_or_null() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_root(temp.path());
        let notes_dir = temp.path().join("notes");
        fs::create_dir_all(&notes_dir).unwrap();
        let note_path = notes_dir.join("Existing.md");
        fs::write(&note_path, "# Existing").unwrap();

        let populated_id = {
            let runtime = BackendRuntime::initialize(paths.clone()).unwrap();
            let mut store = AppStore::new(runtime);
            let empty_col = store
                .collections
                .create_collection(&store.runtime.services, "EmptyCol")
                .unwrap();
            let populated = store
                .collections
                .create_collection(&store.runtime.services, "PopulatedCol")
                .unwrap();
            store.open_collection(&populated.id).unwrap();
            store
                .collections
                .add_files(
                    &store.runtime.services,
                    &store.runtime.watch_state,
                    &store.runtime.identity_cache,
                    &[path_to_string(&note_path)],
                    None,
                    &store.expanded_nodes,
                )
                .unwrap();

            // Simulate upgrading from WebView where ui-state.json has lastActiveCollectionId: null
            // even though SQLite already contains collections.
            let mut ui = store.runtime.ui_state_store.load_ui_state();
            ui.last_active_collection_id = None;
            ui.last_selected_entry_id = Some("stale-entry".into());
            store.runtime.ui_state_store.save_ui_state(&ui).unwrap();
            let _ = empty_col;
            populated.id
        };

        // Case 1: lastActiveCollectionId == null -> falls back to non-empty existing collection.
        let runtime_null = BackendRuntime::initialize(paths.clone()).unwrap();
        let mut store_null = AppStore::new(runtime_null);
        store_null.run_startup_critical_path().unwrap();
        assert!(!store_null.startup.progress.blocking_shell);
        assert_eq!(
            store_null.collections.active_collection_id.as_deref(),
            Some(populated_id.as_str())
        );
        assert!(store_null.selected_entry_id.is_none());

        // Case 2: lastActiveCollectionId points to a deleted/missing collection -> falls back too.
        let mut ui = store_null.runtime.ui_state_store.load_ui_state();
        ui.last_active_collection_id = Some("deleted-collection-id".into());
        ui.last_selected_entry_id = Some("deleted-entry-id".into());
        store_null
            .runtime
            .ui_state_store
            .save_ui_state(&ui)
            .unwrap();

        let runtime_missing = BackendRuntime::initialize(paths).unwrap();
        let mut store_missing = AppStore::new(runtime_missing);
        store_missing.run_startup_critical_path().unwrap();
        assert!(!store_missing.startup.progress.blocking_shell);
        assert_eq!(
            store_missing.collections.active_collection_id.as_deref(),
            Some(populated_id.as_str())
        );
        assert!(store_missing.selected_entry_id.is_none());
    }

    #[test]
    fn app_store_preloads_collection_evicts_closed_tabs_after_60s_and_releases_on_switch_or_close()
    {
        use crate::state::file_cache::TAB_CLOSE_EVICTION_TTL;

        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let mut store = AppStore::new(runtime);
        store.run_startup_critical_path().unwrap();
        store.run_all_startup_waves();

        let dir_a = temp.path().join("col_a");
        let dir_b = temp.path().join("col_b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let a1 = dir_a.join("One.md");
        let a2 = dir_a.join("Two.md");
        let a3 = dir_a.join("Three.md");
        let b1 = dir_b.join("Other.md");
        fs::write(&a1, "# One\nFirst file").unwrap();
        fs::write(&a2, "# Two\nSecond file").unwrap();
        fs::write(&a3, "# Three\nThird file").unwrap();
        fs::write(&b1, "# Other\nCollection B").unwrap();

        let col_a = store
            .collections
            .create_collection(&store.runtime.services, "AlphaCol")
            .unwrap();
        let col_b = store
            .collections
            .create_collection(&store.runtime.services, "BetaCol")
            .unwrap();

        // Populate Collection A and Collection B.
        store.open_collection(&col_b.id).unwrap();
        store
            .collections
            .add_files(
                &store.runtime.services,
                &store.runtime.watch_state,
                &store.runtime.identity_cache,
                &[path_to_string(&b1)],
                None,
                &store.expanded_nodes,
            )
            .unwrap();

        store.open_collection(&col_a.id).unwrap();
        let deltas_a = store
            .collections
            .add_files(
                &store.runtime.services,
                &store.runtime.watch_state,
                &store.runtime.identity_cache,
                &[
                    path_to_string(&a1),
                    path_to_string(&a2),
                    path_to_string(&a3),
                ],
                None,
                &store.expanded_nodes,
            )
            .unwrap();
        let a1_id = deltas_a
            .iter()
            .find(|d| paths_equal(d.path.as_deref(), Some(&path_to_string(&a1))))
            .unwrap()
            .entry_id
            .clone();
        let a2_id = deltas_a
            .iter()
            .find(|d| paths_equal(d.path.as_deref(), Some(&path_to_string(&a2))))
            .unwrap()
            .entry_id
            .clone();

        // Re-open Collection A to exercise multi-threaded preload from scratch.
        store.open_collection(&col_b.id).unwrap();
        store.open_collection(&col_a.id).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while store.file_cache.is_preload_active() && Instant::now() < deadline {
            store.poll_file_cache(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        store.poll_file_cache(Instant::now());

        assert_eq!(store.file_cache.status().percent(), 100);
        assert_eq!(store.file_cache.cached_count(), 3);
        assert!(store.file_cache.is_cached(&path_to_string(&a1)));
        assert!(store.file_cache.is_cached(&path_to_string(&a2)));
        assert!(store.file_cache.is_cached(&path_to_string(&a3)));

        // Open a1 & a2 from cache, edit a1, switch to a2 -> flush keeps a1 cache coherent!
        assert!(store.select_entry(Some(a1_id.clone())).unwrap());
        store.document.update_content(
            &store.runtime.ui_state_store,
            "# One\nUpdated via cache".into(),
        );
        assert!(store.select_entry(Some(a2_id)).unwrap());
        assert_eq!(
            store
                .file_cache
                .peek_snapshot(&path_to_string(&a1))
                .unwrap()
                .content,
            "# One\nUpdated via cache"
        );

        // Close tab a1 -> stays cached before 60s, evicted at 60s if not reopened.
        let closed_at = Instant::now();
        assert!(store.close_tab(&path_to_string(&a1)).unwrap());
        store.poll_file_cache(closed_at + Duration::from_secs(30));
        assert!(store.file_cache.is_cached(&path_to_string(&a1)));

        assert!(store.poll_file_cache(closed_at + TAB_CLOSE_EVICTION_TTL + Duration::from_secs(1)));
        assert!(!store.file_cache.is_cached(&path_to_string(&a1)));
        assert!(store.file_cache.is_cached(&path_to_string(&a2)));

        // Switching to Collection B immediately frees Collection A's cached files and preloads B.
        assert!(store.open_collection(&col_b.id).unwrap());
        assert!(!store.file_cache.is_cached(&path_to_string(&a2)));
        assert!(!store.file_cache.is_cached(&path_to_string(&a3)));

        let deadline_b = Instant::now() + Duration::from_secs(5);
        while store.file_cache.is_preload_active() && Instant::now() < deadline_b {
            store.poll_file_cache(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        store.poll_file_cache(Instant::now());
        assert!(store.file_cache.is_cached(&path_to_string(&b1)));

        // Closing the active collection immediately frees all cached files.
        assert!(store.close_collection().unwrap());
        assert!(store.collections.active_collection_id.is_none());
        assert_eq!(store.file_cache.cached_count(), 0);
        assert_eq!(store.file_cache.cached_bytes(), 0);
    }
}
