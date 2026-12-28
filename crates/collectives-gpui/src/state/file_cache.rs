use crate::state::document_session::normalize_path_key;
use crate::types::{CollectionPreloadStatus, DocumentFileKind};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_app_lib::application::domain::{Collection, Entry, FileSnapshot};
use tauri_app_lib::application::services::{self, AppServices};

/// Time a closed tab stays cached in RAM before automatic eviction (`60s`).
pub const TAB_CLOSE_EVICTION_TTL: Duration = Duration::from_secs(60);
/// Upper bound of files preloaded per collection (`DEC-005` 10k target).
pub const MAX_PRELOAD_FILES: usize = 10_000;
/// Maximum nested directory depth walked inside a `FolderRef`.
pub const MAX_PRELOAD_FOLDER_DEPTH: usize = 64;
/// Maximum individual file size considered for background preloading (`10 MiB`, matches `documents.rs`).
pub const MAX_PRELOAD_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum messages drained from background preload workers per 50ms UI tick.
pub const PRELOAD_DRAIN_BATCH: usize = 64;
/// Bounded worker thread range for multi-threaded progressive preloading.
pub const MIN_PRELOAD_WORKERS: usize = 2;
pub const MAX_PRELOAD_WORKERS: usize = 4;

#[derive(Debug, Clone)]
struct CachedFileEntry {
    path: String,
    snapshot: FileSnapshot,
    byte_size: u64,
    last_accessed_at: Instant,
    closed_at: Option<Instant>,
}

#[derive(Debug, Clone)]
struct PreloadTarget {
    path: String,
    folder_ref_root: Option<String>,
}

#[derive(Debug)]
enum PreloadMessage {
    Discovered {
        generation: u64,
        total: usize,
        already_cached: usize,
        worker_threads: usize,
    },
    FileResult {
        generation: u64,
        path: String,
        result: Result<FileSnapshot, String>,
    },
    SkippedAlreadyLoaded {
        generation: u64,
    },
    Finished {
        generation: u64,
    },
}

struct PreloadJobHandle {
    generation: u64,
    cancel: Arc<AtomicBool>,
    priority_loaded: Arc<Mutex<HashSet<String>>>,
    receiver: Receiver<PreloadMessage>,
}

impl PreloadJobHandle {
    fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn mark_foreground_loaded(&self, norm_key: String) {
        if let Ok(mut set) = self.priority_loaded.lock() {
            set.insert(norm_key);
        }
    }
}

impl Drop for PreloadJobHandle {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Active-collection in-memory full-content file cache with:
/// - Multi-threaded progressive background preloading (`2..=4` worker threads)
/// - Immediate priority for the active / clicked file (deduplicated against workers)
/// - Live preload progress metrics for the bottom status bar
/// - Automatic memory release 60s after a tab is closed without being reopened
/// - Immediate full cancellation & memory release when switching/closing/deleting a collection
pub struct CollectionFileCache {
    collection_id: Option<String>,
    generation: u64,
    eviction_ttl: Duration,
    entries: HashMap<String, CachedFileEntry>,
    active_job: Option<PreloadJobHandle>,
    status: CollectionPreloadStatus,
}

impl Default for CollectionFileCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CollectionFileCache {
    pub fn new() -> Self {
        Self::with_eviction_ttl(TAB_CLOSE_EVICTION_TTL)
    }

    pub fn with_eviction_ttl(eviction_ttl: Duration) -> Self {
        Self {
            collection_id: None,
            generation: 0,
            eviction_ttl,
            entries: HashMap::new(),
            active_job: None,
            status: CollectionPreloadStatus::default(),
        }
    }

    pub fn collection_id(&self) -> Option<&str> {
        self.collection_id.as_deref()
    }

    pub fn status(&self) -> &CollectionPreloadStatus {
        &self.status
    }

    pub fn is_cached(&self, path: &str) -> bool {
        self.entries.contains_key(&normalize_path_key(path))
    }

    pub fn cached_count(&self) -> usize {
        self.entries.len()
    }

    pub fn cached_bytes(&self) -> u64 {
        self.status.cached_bytes
    }

    pub fn has_pending_evictions(&self) -> bool {
        self.entries.values().any(|e| e.closed_at.is_some())
    }

    pub fn is_preload_active(&self) -> bool {
        self.active_job.is_some()
    }

    /// Retrieve a cached `FileSnapshot` and mark it as actively opened (cancelling any pending tab-close eviction).
    pub fn get_and_touch(&mut self, path: &str, now: Instant) -> Option<FileSnapshot> {
        let key = normalize_path_key(path);
        let entry = self.entries.get_mut(&key)?;
        entry.last_accessed_at = now;
        entry.closed_at = None;
        Some(entry.snapshot.clone())
    }

    /// Peek a cached `FileSnapshot` without modifying access timestamps.
    pub fn peek_snapshot(&self, path: &str) -> Option<&FileSnapshot> {
        self.entries
            .get(&normalize_path_key(path))
            .map(|e| &e.snapshot)
    }

    /// Store a snapshot read with foreground priority (active note on startup or user-clicked file).
    /// Also records it in any active preload job so worker threads skip reading it redundantly.
    pub fn insert_foreground_loaded(
        &mut self,
        collection_id: &str,
        path: &str,
        _folder_ref_root: Option<String>,
        snapshot: FileSnapshot,
        now: Instant,
    ) {
        if self.collection_id.as_deref() != Some(collection_id) {
            self.release_collection();
            self.collection_id = Some(collection_id.to_string());
            self.status.collection_id = Some(collection_id.to_string());
        }
        let key = normalize_path_key(path);
        let byte_size = snapshot_byte_size(&snapshot);
        self.entries.insert(
            key.clone(),
            CachedFileEntry {
                path: path.to_string(),
                snapshot,
                byte_size,
                last_accessed_at: now,
                closed_at: None,
            },
        );
        if let Some(job) = &self.active_job {
            job.mark_foreground_loaded(key);
        }
        self.recompute_cache_metrics();
    }

    /// Keep the in-memory cache coherent right after a successful document save.
    pub fn update_after_save(
        &mut self,
        path: &str,
        content: &str,
        version_token: &str,
        file_kind: Option<DocumentFileKind>,
        now: Instant,
    ) {
        let key = normalize_path_key(path);
        let byte_size = content.len() as u64;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.snapshot.content = content.to_string();
            entry.snapshot.version_token = version_token.to_string();
            entry.snapshot.byte_size = Some(byte_size);
            if let Some(kind) = file_kind {
                entry.snapshot.file_kind = Some(match kind {
                    DocumentFileKind::Markdown => "markdown".into(),
                    DocumentFileKind::TextSource => "text-source".into(),
                    DocumentFileKind::Image => "image".into(),
                    DocumentFileKind::Audio => "audio".into(),
                    DocumentFileKind::Video => "video".into(),
                    DocumentFileKind::Pdf => "pdf".into(),
                });
            }
            entry.byte_size = byte_size;
            entry.last_accessed_at = now;
            entry.closed_at = None;
            self.recompute_cache_metrics();
        }
    }

    /// Mark an already-cached file as actively open (cancelling any pending 60s closed-tab eviction).
    pub fn mark_opened(&mut self, path: &str, now: Instant) {
        let key = normalize_path_key(path);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_accessed_at = now;
            entry.closed_at = None;
        }
    }

    /// Mark a file whose tab was just closed so it is freed if not reopened within `eviction_ttl` (`60s`).
    pub fn mark_tab_closed(&mut self, path: &str, now: Instant) {
        let key = normalize_path_key(path);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.closed_at = Some(now);
        }
    }

    /// Invalidate a cached file (e.g., on external modification or deletion).
    pub fn invalidate_path(&mut self, path: &str) -> bool {
        let key = normalize_path_key(path);
        let removed = self.entries.remove(&key).is_some();
        if removed {
            self.recompute_cache_metrics();
        }
        removed
    }

    /// Update a cached file's key/path after a user or external rename.
    pub fn rename_path(&mut self, old_path: &str, new_path: &str) {
        let old_key = normalize_path_key(old_path);
        let new_key = normalize_path_key(new_path);
        if let Some(mut entry) = self.entries.remove(&old_key) {
            entry.path = new_path.to_string();
            self.entries.insert(new_key, entry);
            self.recompute_cache_metrics();
        }
    }

    /// Evict cached files whose tabs were closed at least `eviction_ttl` ago and are not open.
    pub fn evict_expired_closed_tabs<F>(&mut self, now: Instant, is_still_open: F) -> usize
    where
        F: Fn(&str) -> bool,
    {
        let ttl = self.eviction_ttl;
        let mut to_remove = Vec::new();
        for (key, entry) in &mut self.entries {
            if let Some(closed_at) = entry.closed_at {
                if is_still_open(&entry.path) {
                    entry.closed_at = None;
                } else if now.saturating_duration_since(closed_at) >= ttl {
                    to_remove.push(key.clone());
                }
            }
        }
        if to_remove.is_empty() {
            return 0;
        }
        let evicted = to_remove.len();
        for key in to_remove {
            self.entries.remove(&key);
        }
        if self.entries.capacity() > self.entries.len().saturating_mul(2).max(16) {
            self.entries.shrink_to_fit();
        }
        self.status.evicted_files = self.status.evicted_files.saturating_add(evicted);
        self.recompute_cache_metrics();
        evicted
    }

    /// Immediately cancel background preload workers and release all cached file contents.
    pub fn release_collection(&mut self) {
        if let Some(job) = self.active_job.take() {
            job.cancel();
        }
        self.generation = self.generation.saturating_add(1);
        self.collection_id = None;
        self.entries.clear();
        self.entries.shrink_to_fit();
        self.status = CollectionPreloadStatus::default();
    }

    /// Start multi-threaded progressive background preloading for `collection`.
    /// Any previously cached collection is released first; files already cached for this same
    /// collection (e.g. the prioritized active note loaded during startup) are preserved and skipped.
    pub fn start_collection_preload(
        &mut self,
        collection: &Collection,
        services: AppServices,
        priority_paths: &[String],
    ) {
        if let Some(job) = self.active_job.take() {
            job.cancel();
        }
        self.generation = self.generation.saturating_add(1);
        let generation = self.generation;

        if self.collection_id.as_deref() != Some(collection.id.as_str()) {
            self.entries.clear();
            self.entries.shrink_to_fit();
            self.collection_id = Some(collection.id.clone());
        }

        let mut manifest_files = Vec::new();
        let mut folder_refs = Vec::new();
        collect_collection_sources(&collection.entries, &mut manifest_files, &mut folder_refs);

        let already_loaded_keys: HashSet<String> = self.entries.keys().cloned().collect();
        let already_cached_manifest = manifest_files
            .iter()
            .filter(|p| already_loaded_keys.contains(&normalize_path_key(p)))
            .count();

        let worker_threads = default_worker_count();
        self.status = CollectionPreloadStatus {
            collection_id: Some(collection.id.clone()),
            active: true,
            discovering: !folder_refs.is_empty(),
            total_files: manifest_files.len(),
            completed_files: already_cached_manifest,
            loaded_files: already_cached_manifest,
            failed_files: 0,
            cached_files: self.entries.len(),
            cached_bytes: self.entries.values().map(|e| e.byte_size).sum(),
            evicted_files: 0,
            worker_threads,
        };

        let cancel = Arc::new(AtomicBool::new(false));
        let priority_loaded = Arc::new(Mutex::new(already_loaded_keys));
        let (tx, rx) = mpsc::channel();

        let priority_keys: Vec<String> = priority_paths
            .iter()
            .map(|p| normalize_path_key(p))
            .collect();

        let cancel_bg = cancel.clone();
        let priority_loaded_bg = priority_loaded.clone();

        let spawn_result = std::thread::Builder::new()
            .name(format!("collectives-preload-{generation}"))
            .spawn(move || {
                run_preload_coordinator(
                    generation,
                    services,
                    manifest_files,
                    folder_refs,
                    priority_keys,
                    worker_threads,
                    cancel_bg,
                    priority_loaded_bg,
                    tx,
                );
            });

        if spawn_result.is_ok() {
            self.active_job = Some(PreloadJobHandle {
                generation,
                cancel,
                priority_loaded,
                receiver: rx,
            });
        } else {
            self.status.active = false;
            self.status.discovering = false;
        }
    }

    /// Drain up to `PRELOAD_DRAIN_BATCH` completed preload results from worker threads.
    /// Returns `true` if status or cached entries changed (caller should refresh UI).
    pub fn poll_preload(&mut self, now: Instant) -> bool {
        let Some(job) = self.active_job.as_ref() else {
            return false;
        };
        let expected_gen = self.generation;
        if job.generation != expected_gen {
            self.active_job = None;
            return false;
        }

        let mut drained = Vec::new();
        let mut disconnected = false;
        for _ in 0..PRELOAD_DRAIN_BATCH {
            match job.receiver.try_recv() {
                Ok(msg) => drained.push(msg),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        let mut changed = false;
        let mut finished = disconnected;

        for msg in drained {
            match msg {
                PreloadMessage::Discovered {
                    generation,
                    total,
                    already_cached,
                    worker_threads,
                } if generation == expected_gen => {
                    self.status.discovering = false;
                    self.status.total_files = total;
                    self.status.completed_files = self.status.completed_files.max(already_cached);
                    self.status.loaded_files = self.status.loaded_files.max(already_cached);
                    self.status.worker_threads = worker_threads;
                    changed = true;
                }
                PreloadMessage::FileResult {
                    generation,
                    path,
                    result,
                } if generation == expected_gen => {
                    let key = normalize_path_key(&path);
                    match result {
                        Ok(snapshot) => {
                            // Never clobber an entry that was already loaded/saved on the foreground.
                            if let std::collections::hash_map::Entry::Vacant(slot) =
                                self.entries.entry(key)
                            {
                                let byte_size = snapshot_byte_size(&snapshot);
                                slot.insert(CachedFileEntry {
                                    path,
                                    snapshot,
                                    byte_size,
                                    last_accessed_at: now,
                                    closed_at: None,
                                });
                                self.status.loaded_files =
                                    self.status.loaded_files.saturating_add(1);
                            }
                        }
                        Err(_) => {
                            self.status.failed_files = self.status.failed_files.saturating_add(1);
                        }
                    }
                    self.status.completed_files = self.status.completed_files.saturating_add(1);
                    if self.status.total_files > 0
                        && self.status.completed_files > self.status.total_files
                    {
                        self.status.completed_files = self.status.total_files;
                    }
                    changed = true;
                }
                PreloadMessage::SkippedAlreadyLoaded { generation }
                    if generation == expected_gen =>
                {
                    if self.status.completed_files < self.status.total_files {
                        self.status.completed_files = self.status.completed_files.saturating_add(1);
                    }
                    changed = true;
                }
                PreloadMessage::Finished { generation } if generation == expected_gen => {
                    finished = true;
                    changed = true;
                }
                _ => {}
            }
        }

        if finished {
            self.active_job = None;
            self.status.active = false;
            self.status.discovering = false;
            if self.status.total_files > 0 {
                self.status.completed_files = self.status.total_files;
            }
            changed = true;
        }

        if changed {
            self.recompute_cache_metrics();
        }
        changed
    }

    fn recompute_cache_metrics(&mut self) {
        self.status.cached_files = self.entries.len();
        self.status.cached_bytes = self.entries.values().map(|e| e.byte_size).sum();
    }
}

impl Drop for CollectionFileCache {
    fn drop(&mut self) {
        if let Some(job) = self.active_job.take() {
            job.cancel();
        }
    }
}

fn default_worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(MIN_PRELOAD_WORKERS)
        .clamp(MIN_PRELOAD_WORKERS, MAX_PRELOAD_WORKERS)
}

fn snapshot_byte_size(snapshot: &FileSnapshot) -> u64 {
    if snapshot.file_kind.as_deref() == Some("pdf") {
        return snapshot.content.len() as u64;
    }
    snapshot
        .byte_size
        .unwrap_or(snapshot.content.len() as u64)
        .max(snapshot.content.len() as u64)
}

fn collect_collection_sources(
    entries: &[Entry],
    files: &mut Vec<String>,
    folder_refs: &mut Vec<String>,
) {
    for entry in entries {
        match entry {
            Entry::File { path, .. } => files.push(path.clone()),
            Entry::FolderRef { path, .. } => folder_refs.push(path.clone()),
            Entry::Group { children, .. } => {
                collect_collection_sources(children, files, folder_refs)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_preload_coordinator(
    generation: u64,
    services: AppServices,
    manifest_files: Vec<String>,
    folder_refs: Vec<String>,
    priority_keys: Vec<String>,
    max_workers: usize,
    cancel: Arc<AtomicBool>,
    priority_loaded: Arc<Mutex<HashSet<String>>>,
    tx: Sender<PreloadMessage>,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    let mut seen = HashSet::new();
    let mut all_targets = Vec::new();

    for path in manifest_files {
        if all_targets.len() >= MAX_PRELOAD_FILES {
            break;
        }
        let key = normalize_path_key(&path);
        if seen.insert(key) {
            all_targets.push(PreloadTarget {
                path,
                folder_ref_root: None,
            });
        }
    }

    for root in folder_refs {
        if cancel.load(Ordering::Relaxed) || all_targets.len() >= MAX_PRELOAD_FILES {
            break;
        }
        discover_folder_ref_files(
            Path::new(&root),
            &root,
            0,
            &cancel,
            &mut seen,
            &mut all_targets,
        );
    }

    if cancel.load(Ordering::Relaxed) {
        return;
    }

    // Prioritize open tabs / requested files at the front of the queue.
    if !priority_keys.is_empty() {
        let priority_rank: HashMap<&str, usize> = priority_keys
            .iter()
            .enumerate()
            .map(|(idx, k)| (k.as_str(), idx))
            .collect();
        all_targets.sort_by_key(|target| {
            let key = normalize_path_key(&target.path);
            priority_rank
                .get(key.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
    }

    let total = all_targets.len();
    let already_loaded_snapshot: HashSet<String> = priority_loaded
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();

    let mut pending = VecDeque::new();
    let mut already_cached = 0usize;
    for target in all_targets {
        let key = normalize_path_key(&target.path);
        if already_loaded_snapshot.contains(&key) {
            already_cached = already_cached.saturating_add(1);
        } else {
            pending.push_back(target);
        }
    }

    let worker_count = if pending.is_empty() {
        0
    } else {
        max_workers.min(pending.len()).max(1)
    };

    if tx
        .send(PreloadMessage::Discovered {
            generation,
            total,
            already_cached,
            worker_threads: worker_count,
        })
        .is_err()
    {
        return;
    }

    if pending.is_empty() {
        let _ = tx.send(PreloadMessage::Finished { generation });
        return;
    }

    let queue = Arc::new(Mutex::new(pending));
    let mut handles = Vec::with_capacity(worker_count);

    for idx in 0..worker_count {
        let queue_w = queue.clone();
        let services_w = services.clone();
        let cancel_w = cancel.clone();
        let priority_w = priority_loaded.clone();
        let tx_w = tx.clone();

        if let Ok(handle) = std::thread::Builder::new()
            .name(format!("collectives-preload-{generation}-w{idx}"))
            .spawn(move || {
                loop {
                    if cancel_w.load(Ordering::Relaxed) {
                        break;
                    }
                    let target = match queue_w.lock() {
                        Ok(mut q) => q.pop_front(),
                        Err(_) => break,
                    };
                    let Some(target) = target else {
                        break;
                    };

                    let key = normalize_path_key(&target.path);
                    let already_done = priority_w.lock().map(|s| s.contains(&key)).unwrap_or(false);
                    if already_done {
                        if tx_w
                            .send(PreloadMessage::SkippedAlreadyLoaded { generation })
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }

                    let result = if let Some(ref root) = target.folder_ref_root {
                        services::read_folderref_snapshot(
                            &services_w,
                            root.clone(),
                            target.path.clone(),
                        )
                        .map_err(|e| e.to_string())
                    } else {
                        services::read_file(&services_w, target.path.clone())
                            .map_err(|e| e.to_string())
                    };

                    if cancel_w.load(Ordering::Relaxed) {
                        break;
                    }

                    if tx_w
                        .send(PreloadMessage::FileResult {
                            generation,
                            path: target.path,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        {
            handles.push(handle);
        }
    }

    for handle in handles {
        let _ = handle.join();
    }

    if !cancel.load(Ordering::Relaxed) {
        let _ = tx.send(PreloadMessage::Finished { generation });
    }
}

fn discover_folder_ref_files(
    dir: &Path,
    root_path: &str,
    depth: usize,
    cancel: &AtomicBool,
    seen: &mut HashSet<String>,
    out: &mut Vec<PreloadTarget>,
) {
    if depth > MAX_PRELOAD_FOLDER_DEPTH
        || cancel.load(Ordering::Relaxed)
        || out.len() >= MAX_PRELOAD_FILES
    {
        return;
    }

    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };

    let mut subdirs = Vec::new();
    let mut files = Vec::new();

    for entry_res in read_dir {
        if cancel.load(Ordering::Relaxed) || out.len() >= MAX_PRELOAD_FILES {
            return;
        }
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_or_symlink(&meta) {
            continue;
        }
        if meta.is_dir() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case("node_modules") {
                continue;
            }
            subdirs.push(path);
        } else if meta.is_file() {
            if meta.len() > MAX_PRELOAD_FILE_BYTES {
                continue;
            }
            if tauri_app_lib::fs_layer::owned_artifacts::is_owned_document_artifact(&path) {
                continue;
            }
            match tauri_app_lib::file_capabilities_generated::classify_path(&path) {
                None => continue,
                Some(kind) if kind.is_media() => continue,
                Some(_) => {}
            }
            files.push(path);
        }
    }

    files.sort();
    subdirs.sort();

    for file in files {
        if out.len() >= MAX_PRELOAD_FILES {
            return;
        }
        let path_str = file.to_string_lossy().replace('\\', "/");
        let key = normalize_path_key(&path_str);
        if seen.insert(key) {
            out.push(PreloadTarget {
                path: path_str,
                folder_ref_root: Some(root_path.to_string()),
            });
        }
    }

    for subdir in subdirs {
        discover_folder_ref_files(&subdir, root_path, depth + 1, cancel, seen, out);
    }
}

#[cfg(windows)]
fn is_reparse_or_symlink(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || (metadata.file_attributes() & 0x0400) != 0
}

#[cfg(not(windows))]
fn is_reparse_or_symlink(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BackendRuntime;
    use std::fs;
    use tauri_app_lib::platform_paths::AppPaths;

    fn wait_for_preload_done(cache: &mut CollectionFileCache) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while cache.is_preload_active() && Instant::now() < deadline {
            cache.poll_preload(Instant::now());
            std::thread::sleep(Duration::from_millis(5));
        }
        cache.poll_preload(Instant::now());
    }

    #[test]
    fn multithreaded_preload_caches_manifest_and_folder_ref_and_prioritizes_foreground_file() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let notes_dir = temp.path().join("notes");
        let ref_dir = temp.path().join("external_folder");
        fs::create_dir_all(&notes_dir).unwrap();
        fs::create_dir_all(&ref_dir).unwrap();

        let mut entries = Vec::new();
        let mut paths = Vec::new();
        for i in 0..8 {
            let p = notes_dir.join(format!("note_{i}.md"));
            fs::write(&p, format!("# Note {i}\nBody content {i}")).unwrap();
            let p_str = p.to_string_lossy().to_string();
            entries.push(Entry::File {
                id: format!("f-{i}"),
                path: p_str.clone(),
            });
            paths.push(p_str);
        }
        let ref_note = ref_dir.join("inside_ref.md");
        fs::write(&ref_note, "# Inside FolderRef").unwrap();
        entries.push(Entry::FolderRef {
            id: "fr-1".into(),
            path: ref_dir.to_string_lossy().to_string(),
        });

        let collection = Collection {
            id: "col-1".into(),
            schema_version: 1,
            name: "Preload Test".into(),
            created_at: "2026-12-25T00:00:00Z".into(),
            updated_at: "2026-12-25T00:00:00Z".into(),
            entries,
            metadata: None,
        };

        let mut cache = CollectionFileCache::new();
        let now = Instant::now();

        // Simulate prioritizing active open file before background preload starts.
        let active_snap = services::read_file(&runtime.services, paths[0].clone()).unwrap();
        cache.insert_foreground_loaded("col-1", &paths[0], None, active_snap, now);

        cache.start_collection_preload(&collection, runtime.services.clone(), &paths[..2]);
        wait_for_preload_done(&mut cache);

        assert!(!cache.is_preload_active());
        assert_eq!(cache.status().percent(), 100);
        assert_eq!(cache.status().total_files, 9);
        assert_eq!(cache.status().completed_files, 9);
        assert_eq!(cache.cached_count(), 9);
        assert!(cache.cached_bytes() > 0);

        for (i, p) in paths.iter().enumerate() {
            let snap = cache.get_and_touch(p, Instant::now()).unwrap();
            assert_eq!(snap.content, format!("# Note {i}\nBody content {i}"));
        }
        let ref_snap = cache
            .get_and_touch(&ref_note.to_string_lossy(), Instant::now())
            .unwrap();
        assert_eq!(ref_snap.content, "# Inside FolderRef");
    }

    #[test]
    fn closed_tab_evicts_after_one_minute_unless_reopened_and_collection_release_frees_all() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = BackendRuntime::initialize(AppPaths::from_root(temp.path())).unwrap();
        let a = temp.path().join("A.md");
        let b = temp.path().join("B.md");
        fs::write(&a, "# A\nAlpha body").unwrap();
        fs::write(&b, "# B\nBeta body").unwrap();
        let a_str = a.to_string_lossy().to_string();
        let b_str = b.to_string_lossy().to_string();

        let snap_a = services::read_file(&runtime.services, a_str.clone()).unwrap();
        let snap_b = services::read_file(&runtime.services, b_str.clone()).unwrap();

        let mut cache = CollectionFileCache::new();
        let t0 = Instant::now();
        cache.insert_foreground_loaded("col-1", &a_str, None, snap_a, t0);
        cache.insert_foreground_loaded("col-1", &b_str, None, snap_b, t0);
        assert_eq!(cache.cached_count(), 2);

        // Close both tabs at t0.
        cache.mark_tab_closed(&a_str, t0);
        cache.mark_tab_closed(&b_str, t0);

        // At 59s, neither file is evicted yet.
        assert_eq!(
            cache.evict_expired_closed_tabs(t0 + Duration::from_secs(59), |_| false),
            0
        );
        assert!(cache.is_cached(&a_str));
        assert!(cache.is_cached(&b_str));

        // Reopen B before 60s -> cancels B's pending eviction.
        cache.mark_opened(&b_str, t0 + Duration::from_secs(59));

        // At 60s, A is evicted and freed, while B stays cached.
        assert_eq!(
            cache.evict_expired_closed_tabs(t0 + TAB_CLOSE_EVICTION_TTL, |_| false),
            1
        );
        assert!(!cache.is_cached(&a_str));
        assert!(cache.is_cached(&b_str));
        assert_eq!(cache.status().evicted_files, 1);

        // Closing/switching collection immediately releases all remaining cached files.
        cache.release_collection();
        assert_eq!(cache.cached_count(), 0);
        assert_eq!(cache.cached_bytes(), 0);
        assert!(cache.collection_id().is_none());
    }
}
