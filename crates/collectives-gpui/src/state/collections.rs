use crate::platform::UiStateStore;
use crate::state::document_session::{
    MetadataDeltaKind, MetadataEntryDelta, normalize_path_key, paths_equal,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri_app_lib::application::domain::{
    BrokenEntry, Collection, Entry, FileSnapshot, FsEntry, ZipConflict,
};
use tauri_app_lib::application::services::{self, AppServices};
use tauri_app_lib::fs_layer::file_identity::FileIdentityCache;
use tauri_app_lib::fs_layer::watcher::{WatchCursor, WatchSpec, WatchState};
use tauri_app_lib::ipc::dto::{CollectionDeltaV2, FilesystemChangesV2};
use tauri_app_lib::metadata::{MutationRequest, MutationResult};
use tauri_app_lib::safety_error::SafetyError;

const ROOT_KEY: &str = "__root__";

/// Bounded FolderRef readiness retry delays matching `folderRefReadiness.ts`.
pub const FOLDER_REF_RETRY_DELAYS_MS: &[u64] = &[0, 25, 75, 175];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedEntry {
    pub collection_id: String,
    pub id: String,
    pub parent_id: Option<String>,
    pub entry_type: String,
    pub name: Option<String>,
    pub path: Option<String>,
    pub sort_order: usize,
}

#[derive(Debug, Clone)]
pub struct MetadataCacheState {
    pub collection_id: String,
    pub entries: HashMap<String, NormalizedEntry>,
    pub children_by_parent: HashMap<String, Vec<String>>,
    pub active_revision: i64,
    pub filesystem_stream_id: String,
    pub filesystem_subscription_epoch: String,
    pub filesystem_sequence: u64,
    pub filesystem_cursor_trusted: bool,
    pub fallback_count: u64,
}

impl MetadataCacheState {
    pub fn empty(collection_id: &str) -> Self {
        let mut children_by_parent = HashMap::new();
        children_by_parent.insert(ROOT_KEY.to_string(), Vec::new());
        Self {
            collection_id: collection_id.to_string(),
            entries: HashMap::new(),
            children_by_parent,
            active_revision: 0,
            filesystem_stream_id: String::new(),
            filesystem_subscription_epoch: String::new(),
            filesystem_sequence: 0,
            filesystem_cursor_trusted: false,
            fallback_count: 0,
        }
    }

    pub fn from_collection(collection: &Collection, revision: i64, fallback_count: u64) -> Self {
        let mut state = Self::empty(&collection.id);
        state.active_revision = revision;
        state.fallback_count = fallback_count;

        fn visit(
            collection_id: &str,
            entries: &[Entry],
            parent_id: Option<&str>,
            out: &mut MetadataCacheState,
        ) {
            let parent_key = parent_id
                .map(|pid| entry_key(collection_id, pid))
                .unwrap_or_else(|| ROOT_KEY.to_string());
            let mut bucket = out
                .children_by_parent
                .remove(&parent_key)
                .unwrap_or_default();
            let mut nested_groups: Vec<(String, &[Entry])> = Vec::new();
            for (sort_order, entry) in entries.iter().enumerate() {
                let (id, entry_type, name, path, children) = match entry {
                    Entry::File { id, path } => (
                        id.clone(),
                        "file".to_string(),
                        None,
                        Some(path.clone()),
                        None,
                    ),
                    Entry::FolderRef { id, path } => (
                        id.clone(),
                        "folder-ref".to_string(),
                        None,
                        Some(path.clone()),
                        None,
                    ),
                    Entry::Group { id, name, children } => (
                        id.clone(),
                        "group".to_string(),
                        Some(name.clone()),
                        None,
                        Some(children.as_slice()),
                    ),
                };
                let key = entry_key(collection_id, &id);
                bucket.push(key.clone());
                out.entries.insert(
                    key,
                    NormalizedEntry {
                        collection_id: collection_id.to_string(),
                        id: id.clone(),
                        parent_id: parent_id.map(str::to_string),
                        entry_type,
                        name,
                        path,
                        sort_order,
                    },
                );
                if let Some(group_children) = children {
                    nested_groups.push((id, group_children));
                }
            }
            out.children_by_parent.insert(parent_key, bucket);
            for (group_id, group_children) in nested_groups {
                visit(collection_id, group_children, Some(&group_id), out);
            }
        }

        visit(&collection.id, &collection.entries, None, &mut state);
        state
    }

    pub fn install_snapshot(
        collection: &Collection,
        revision: i64,
        cursor: &WatchCursor,
        fallback_count: u64,
    ) -> Self {
        let mut cache = Self::from_collection(collection, revision, fallback_count);
        cache.filesystem_stream_id = cursor.stream_id.clone();
        cache.filesystem_subscription_epoch = cursor.subscription_epoch.clone();
        cache.filesystem_sequence = cursor.sequence;
        cache.filesystem_cursor_trusted = true;
        cache
    }

    pub fn materialize(&self, template: &Collection) -> Collection {
        fn build(cache: &MetadataCacheState, parent_id: Option<&str>) -> Vec<Entry> {
            let parent_key = parent_id
                .map(|pid| entry_key(&cache.collection_id, pid))
                .unwrap_or_else(|| ROOT_KEY.to_string());
            let Some(keys) = cache.children_by_parent.get(&parent_key) else {
                return Vec::new();
            };
            keys.iter()
                .filter_map(|key| {
                    let item = cache.entries.get(key)?;
                    Some(match item.entry_type.as_str() {
                        "group" => Entry::Group {
                            id: item.id.clone(),
                            name: item.name.clone().unwrap_or_default(),
                            children: build(cache, Some(&item.id)),
                        },
                        "folder-ref" => Entry::FolderRef {
                            id: item.id.clone(),
                            path: item.path.clone().unwrap_or_default(),
                        },
                        _ => Entry::File {
                            id: item.id.clone(),
                            path: item.path.clone().unwrap_or_default(),
                        },
                    })
                })
                .collect()
        }

        let mut projected = template.clone();
        projected.entries = build(self, None);
        projected
    }

    pub fn derive_deltas_against(&self, after: &Self) -> Vec<MetadataEntryDelta> {
        let mut deltas = Vec::new();
        for (key, previous) in &self.entries {
            match after.entries.get(key) {
                None => deltas.push(MetadataEntryDelta {
                    entry_id: previous.id.clone(),
                    kind: MetadataDeltaKind::Removed,
                    path: None,
                }),
                Some(next) if next != previous => deltas.push(MetadataEntryDelta {
                    entry_id: previous.id.clone(),
                    kind: MetadataDeltaKind::Updated,
                    path: next.path.clone(),
                }),
                _ => {}
            }
        }
        for (key, next) in &after.entries {
            if !self.entries.contains_key(key) {
                deltas.push(MetadataEntryDelta {
                    entry_id: next.id.clone(),
                    kind: MetadataDeltaKind::Added,
                    path: next.path.clone(),
                });
            }
        }
        deltas
    }

    /// Apply a revisioned collection delta strictly (`revision == active_revision + 1`).
    /// Returns `(accepted, needs_snapshot, parsed_deltas)`.
    pub fn apply_collection_delta(
        &mut self,
        delta: &CollectionDeltaV2,
    ) -> (bool, bool, Vec<MetadataEntryDelta>) {
        if delta.collection_id != self.collection_id || delta.revision != self.active_revision + 1 {
            self.fallback_count = self.fallback_count.saturating_add(1);
            return (false, true, Vec::new());
        }
        let Some(raw_changes) = delta.changes.as_array() else {
            self.fallback_count = self.fallback_count.saturating_add(1);
            return (false, true, Vec::new());
        };

        let mut next_entries = self.entries.clone();
        let mut changed = HashSet::new();
        let mut structural_parents = HashSet::new();
        let mut parsed_deltas = Vec::new();

        let parent_key_for = |collection_id: &str, parent_id: Option<&str>| {
            parent_id
                .map(|pid| entry_key(collection_id, pid))
                .unwrap_or_else(|| ROOT_KEY.to_string())
        };

        for raw in raw_changes {
            let Some(obj) = raw.as_object() else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let Some(entry_id) = obj
                .get("entryId")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let Some(kind_str) = obj.get("kind").and_then(|v| v.as_str()) else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let key = entry_key(&self.collection_id, entry_id);
            if !changed.insert(key.clone()) {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            }

            let previous = self.entries.get(&key);
            if kind_str == "removed" {
                let Some(prev) = previous else {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                };
                structural_parents.insert(parent_key_for(
                    &self.collection_id,
                    prev.parent_id.as_deref(),
                ));
                if prev.entry_type == "group" {
                    structural_parents.insert(key.clone());
                }
                next_entries.remove(&key);
                parsed_deltas.push(MetadataEntryDelta {
                    entry_id: entry_id.to_string(),
                    kind: MetadataDeltaKind::Removed,
                    path: None,
                });
                continue;
            }

            let delta_kind = match kind_str {
                "added" if previous.is_none() => MetadataDeltaKind::Added,
                "updated" if previous.is_some() => MetadataDeltaKind::Updated,
                _ => {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                }
            };

            let Some(entry_obj) = obj.get("entry").and_then(|v| v.as_object()) else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let Some(entry_type) = entry_obj
                .get("entryType")
                .and_then(|v| v.as_str())
                .filter(|t| matches!(*t, "file" | "folder-ref" | "group"))
            else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let Some(sort_order) = entry_obj
                .get("sortOrder")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
            else {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            };
            let parent_id = match entry_obj.get("parentId") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(s)) if !s.is_empty() => Some(s.clone()),
                _ => {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                }
            };
            let name = entry_obj
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let path = entry_obj
                .get("path")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            if (entry_type == "group" && name.is_none())
                || (entry_type != "group" && path.is_none())
            {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            }

            let next = NormalizedEntry {
                collection_id: self.collection_id.clone(),
                id: entry_id.to_string(),
                parent_id: parent_id.clone(),
                entry_type: entry_type.to_string(),
                name,
                path: path.clone(),
                sort_order,
            };

            if previous.is_none_or(|prev| {
                prev.parent_id != next.parent_id || prev.sort_order != next.sort_order
            }) {
                if let Some(prev) = previous {
                    structural_parents.insert(parent_key_for(
                        &self.collection_id,
                        prev.parent_id.as_deref(),
                    ));
                }
                structural_parents.insert(parent_key_for(
                    &self.collection_id,
                    next.parent_id.as_deref(),
                ));
            }
            if previous.is_some_and(|prev| prev.entry_type == "group" && next.entry_type != "group")
            {
                structural_parents.insert(key.clone());
            }
            next_entries.insert(key, next);
            parsed_deltas.push(MetadataEntryDelta {
                entry_id: entry_id.to_string(),
                kind: delta_kind,
                path,
            });
        }

        let mut next_children = self.children_by_parent.clone();
        for parent in &structural_parents {
            let mut children: Vec<String> = self
                .children_by_parent
                .get(parent)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|child_key| {
                    next_entries.get(child_key).is_some_and(|entry| {
                        parent_key_for(&self.collection_id, entry.parent_id.as_deref()) == *parent
                    })
                })
                .collect();
            let existing: HashSet<String> = children.iter().cloned().collect();
            for changed_key in &changed {
                if let Some(entry) = next_entries.get(changed_key)
                    && parent_key_for(&self.collection_id, entry.parent_id.as_deref()) == *parent
                    && !existing.contains(changed_key)
                {
                    children.push(changed_key.clone());
                }
            }
            if parent != ROOT_KEY
                && !children.is_empty()
                && next_entries.get(parent).map(|e| e.entry_type.as_str()) != Some("group")
            {
                self.fallback_count = self.fallback_count.saturating_add(1);
                return (false, true, Vec::new());
            }
            children.sort_by(|left, right| {
                let l = &next_entries[left];
                let r = &next_entries[right];
                l.sort_order
                    .cmp(&r.sort_order)
                    .then_with(|| l.id.cmp(&r.id))
            });
            if parent != ROOT_KEY && !next_entries.contains_key(parent) {
                next_children.remove(parent);
            } else {
                next_children.insert(parent.clone(), children);
            }
        }

        // Cycle & dangling parent check on changed nodes.
        for key in &changed {
            if !next_entries.contains_key(key) {
                continue;
            }
            let mut visited = HashSet::new();
            let mut current = Some(key.clone());
            while let Some(curr) = current {
                if !visited.insert(curr.clone()) {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                }
                let Some(entry) = next_entries.get(&curr) else {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                };
                let Some(ref pid) = entry.parent_id else {
                    break;
                };
                let next_parent = entry_key(&self.collection_id, pid);
                if next_entries
                    .get(&next_parent)
                    .map(|e| e.entry_type.as_str())
                    != Some("group")
                {
                    self.fallback_count = self.fallback_count.saturating_add(1);
                    return (false, true, Vec::new());
                }
                current = Some(next_parent);
            }
        }

        self.entries = next_entries;
        self.children_by_parent = next_children;
        self.active_revision = delta.revision;
        (true, false, parsed_deltas)
    }

    /// Verify Watcher v2 cursor/epoch/sequence continuity; returns `(accepted, needs_snapshot)`.
    pub fn apply_filesystem_feed(&mut self, feed: &FilesystemChangesV2) -> (bool, bool) {
        if feed.collection_id != self.collection_id || feed.overflow || feed.sequence < 1 {
            self.fallback_count = self.fallback_count.saturating_add(1);
            return (false, true);
        }
        let mismatched_cursor = !self.filesystem_stream_id.is_empty()
            && (feed.stream_id != self.filesystem_stream_id
                || feed.subscription_epoch != self.filesystem_subscription_epoch);
        if mismatched_cursor {
            if self.filesystem_cursor_trusted {
                // Stale envelope from prior epoch after a fresh sync: drop silently.
                return (false, false);
            }
            self.fallback_count = self.fallback_count.saturating_add(1);
            return (false, true);
        }
        if !self.filesystem_stream_id.is_empty() && feed.sequence <= self.filesystem_sequence {
            return (false, false);
        }
        if feed.sequence != self.filesystem_sequence + 1 {
            self.fallback_count = self.fallback_count.saturating_add(1);
            return (false, true);
        }
        self.filesystem_stream_id = feed.stream_id.clone();
        self.filesystem_subscription_epoch = feed.subscription_epoch.clone();
        self.filesystem_sequence = feed.sequence;
        self.filesystem_cursor_trusted = false;
        (true, false)
    }
}

fn entry_key(collection_id: &str, entry_id: &str) -> String {
    format!("{collection_id}:{entry_id}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovePrompt {
    pub entry_id: String,
    pub old_path: String,
    pub new_path: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderRefReadinessStatus {
    Checking,
    Ready,
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRefIntent {
    pub collection_id: String,
    pub folder_ref_entry_id: String,
    pub root_path: String,
    pub child_path: String,
    pub stream_id: String,
    pub subscription_epoch: String,
    pub generation: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderRefReadinessRecord {
    pub key: String,
    pub intent: FolderRefIntent,
    pub status: FolderRefReadinessStatus,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub retryable: bool,
}

/// Manages guarded FolderRef child readiness retries (`[0, 25, 75, 175]` ms backoff).
#[derive(Debug, Clone, Default)]
pub struct FolderRefReadiness {
    pub active_intent: Option<FolderRefIntent>,
    pub records: HashMap<String, FolderRefReadinessRecord>,
    invalidation: u64,
}

impl FolderRefReadiness {
    pub fn record_key(collection_id: &str, folder_ref_entry_id: &str, child_path: &str) -> String {
        format!(
            "{collection_id}:{folder_ref_entry_id}:{}",
            normalize_path_key(child_path)
        )
    }

    pub fn get(
        &self,
        collection_id: &str,
        folder_ref_entry_id: &str,
        child_path: &str,
    ) -> Option<&FolderRefReadinessRecord> {
        let key = Self::record_key(collection_id, folder_ref_entry_id, child_path);
        self.records.get(&key)
    }

    pub fn active_record(&self) -> Option<&FolderRefReadinessRecord> {
        let intent = self.active_intent.as_ref()?;
        self.get(
            &intent.collection_id,
            &intent.folder_ref_entry_id,
            &intent.child_path,
        )
    }

    pub fn begin_intent(&mut self, intent: FolderRefIntent) {
        self.invalidation = self.invalidation.saturating_add(1);
        let key = Self::record_key(
            &intent.collection_id,
            &intent.folder_ref_entry_id,
            &intent.child_path,
        );
        self.records.insert(
            key.clone(),
            FolderRefReadinessRecord {
                key,
                intent: intent.clone(),
                status: FolderRefReadinessStatus::Checking,
                error_code: None,
                error_message: None,
                retryable: false,
            },
        );
        self.active_intent = Some(intent);
    }

    /// Resolve a FolderRef child snapshot using the `[0, 25, 75, 175]` ms bounded retry schedule.
    pub fn resolve_intent_blocking(
        &mut self,
        services: &AppServices,
        intent: &FolderRefIntent,
    ) -> Result<FileSnapshot, SafetyError> {
        self.resolve_intent_with_delays(services, intent, FOLDER_REF_RETRY_DELAYS_MS)
    }

    pub fn resolve_intent_with_delays(
        &mut self,
        services: &AppServices,
        intent: &FolderRefIntent,
        delays_ms: &[u64],
    ) -> Result<FileSnapshot, SafetyError> {
        let key = Self::record_key(
            &intent.collection_id,
            &intent.folder_ref_entry_id,
            &intent.child_path,
        );
        let mut last_error: Option<SafetyError> = None;

        for &delay_ms in delays_ms {
            if delay_ms > 0 {
                std::thread::sleep(Duration::from_millis(delay_ms));
            }
            if !self.is_active_intent(intent) {
                return Err(SafetyError::new(
                    "stale_read",
                    "FolderRef readiness request was superseded",
                ));
            }
            match services::read_folderref_snapshot(
                services,
                intent.root_path.clone(),
                intent.child_path.clone(),
            ) {
                Ok(snapshot) => {
                    self.records.insert(
                        key.clone(),
                        FolderRefReadinessRecord {
                            key,
                            intent: intent.clone(),
                            status: FolderRefReadinessStatus::Ready,
                            error_code: None,
                            error_message: None,
                            retryable: false,
                        },
                    );
                    return Ok(snapshot);
                }
                Err(error) => {
                    let retryable = is_retryable_stale_read(&error);
                    last_error = Some(error);
                    if !retryable {
                        break;
                    }
                }
            }
        }

        let err = last_error.unwrap_or_else(|| {
            SafetyError::new("stale_read", "FolderRef child could not be read")
                .with_details(serde_json::json!({ "classification": "terminal" }))
        });
        let retryable = is_retryable_stale_read(&err);
        self.records.insert(
            key.clone(),
            FolderRefReadinessRecord {
                key,
                intent: intent.clone(),
                status: FolderRefReadinessStatus::Broken,
                error_code: Some(err.code.clone()),
                error_message: Some(err.message.clone()),
                retryable,
            },
        );
        Err(err)
    }

    pub fn cancel(
        &mut self,
        folder_ref_entry_id: Option<&str>,
        collection_id: Option<&str>,
        child_path: Option<&str>,
    ) {
        let matches = |intent: &FolderRefIntent| {
            folder_ref_entry_id.is_none_or(|id| intent.folder_ref_entry_id == id)
                && collection_id.is_none_or(|cid| intent.collection_id == cid)
                && child_path.is_none_or(|p| paths_equal(Some(&intent.child_path), Some(p)))
        };
        if self.active_intent.as_ref().is_some_and(matches) {
            self.active_intent = None;
            self.invalidation = self.invalidation.saturating_add(1);
        }
        self.records.retain(|_, record| !matches(&record.intent));
    }

    /// Returns `Some(intent)` if a filesystem event matches a broken retryable active intent.
    pub fn matching_retryable_intent(
        &self,
        batch: &FilesystemChangesV2,
        root_path: &str,
        folder_ref_entry_id: &str,
    ) -> Option<FolderRefIntent> {
        let intent = self.active_intent.as_ref()?;
        if intent.collection_id != batch.collection_id
            || intent.folder_ref_entry_id != folder_ref_entry_id
            || intent.stream_id != batch.stream_id
            || intent.subscription_epoch != batch.subscription_epoch
        {
            return None;
        }
        let record = self.get(
            &intent.collection_id,
            &intent.folder_ref_entry_id,
            &intent.child_path,
        )?;
        if record.status != FolderRefReadinessStatus::Broken || !record.retryable {
            return None;
        }
        let root_norm = normalize_path_key(root_path);
        let target_norm = normalize_path_key(&intent.child_path);
        let matched = batch.changes.iter().any(|change| {
            let changed = change.changed_file_path.as_deref().unwrap_or(&change.path);
            let norm = normalize_path_key(changed);
            norm == target_norm && norm.starts_with(&format!("{root_norm}/"))
        });
        matched.then(|| intent.clone())
    }

    fn is_active_intent(&self, intent: &FolderRefIntent) -> bool {
        self.active_intent.as_ref().is_some_and(|active| {
            active.generation == intent.generation
                && active.collection_id == intent.collection_id
                && active.folder_ref_entry_id == intent.folder_ref_entry_id
                && paths_equal(Some(&active.child_path), Some(&intent.child_path))
        })
    }
}

fn is_retryable_stale_read(error: &SafetyError) -> bool {
    error.code == "stale_read"
        && error.details.get("classification").and_then(|v| v.as_str()) == Some("retryable")
}

#[derive(Debug, Clone)]
pub struct DeltaApplyOutcome {
    pub accepted: bool,
    pub needs_snapshot: bool,
    pub continuity_deltas: Vec<MetadataEntryDelta>,
}

#[derive(Debug, Clone)]
pub struct FilesystemApplyOutcome {
    pub accepted: bool,
    pub reconciled: bool,
    pub invalidate_link_cache: bool,
    pub changed_paths: Vec<(String, bool)>,
    pub continuity_deltas: Vec<MetadataEntryDelta>,
}

/// Owns collection manifests, SQLite v2 normalized cache, Watcher v2 cursor reconciliation,
/// lazy FolderRef trees, broken-entry move detection, and archive workflows.
#[derive(Debug, Clone, Default)]
pub struct CollectionsState {
    pub collections: Vec<Collection>,
    pub active_collection_id: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub broken_entries: Vec<BrokenEntry>,
    pub move_prompt: Option<MovePrompt>,
    pub move_prompt_deferred: bool,
    pub normalized_caches: HashMap<String, MetadataCacheState>,
    pub folder_ref_children: HashMap<String, Vec<FsEntry>>,
    pub folder_ref_readiness: FolderRefReadiness,
    installed_watch_signature: Option<String>,
}

impl CollectionsState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_collection(&self) -> Option<&Collection> {
        let id = self.active_collection_id.as_deref()?;
        self.collections.iter().find(|c| c.id == id)
    }

    pub fn get_collection(&self, id: &str) -> Option<&Collection> {
        self.collections.iter().find(|c| c.id == id)
    }

    pub fn active_revision(&self, collection_id: &str) -> i64 {
        self.normalized_caches
            .get(collection_id)
            .map(|cache| cache.active_revision)
            .unwrap_or(0)
    }

    pub fn get_parent_group_id(&self, entry_id: &str) -> Option<String> {
        let collection = self.active_collection()?;
        fn find(entries: &[Entry], target: &str, parent: Option<&str>) -> Option<Option<String>> {
            for entry in entries {
                match entry {
                    Entry::File { id, .. } | Entry::FolderRef { id, .. } if id == target => {
                        return Some(parent.map(str::to_string));
                    }
                    Entry::Group { id, children, .. } => {
                        if id == target {
                            return Some(parent.map(str::to_string));
                        }
                        if let Some(found) = find(children, target, Some(id)) {
                            return Some(found);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        find(&collection.entries, entry_id, None).flatten()
    }

    pub fn get_folder_ref_watch_cursor(&self, collection_id: &str) -> Option<WatchCursor> {
        let cache = self.normalized_caches.get(collection_id)?;
        if !cache.filesystem_cursor_trusted
            || cache.filesystem_stream_id.is_empty()
            || cache.filesystem_subscription_epoch.is_empty()
        {
            return None;
        }
        Some(WatchCursor {
            stream_id: cache.filesystem_stream_id.clone(),
            subscription_epoch: cache.filesystem_subscription_epoch.clone(),
            sequence: cache.filesystem_sequence,
        })
    }

    pub fn load_collections(&mut self, services: &AppServices) -> Result<(), String> {
        self.loading = true;
        self.error = None;
        match services::get_collections(services) {
            Ok(cols) => {
                for collection in &cols {
                    let prev_rev = self
                        .normalized_caches
                        .get(&collection.id)
                        .map(|c| c.active_revision)
                        .unwrap_or(0);
                    let prev_fallbacks = self
                        .normalized_caches
                        .get(&collection.id)
                        .map(|c| c.fallback_count)
                        .unwrap_or(0);
                    self.normalized_caches.insert(
                        collection.id.clone(),
                        MetadataCacheState::from_collection(collection, prev_rev, prev_fallbacks),
                    );
                }
                self.collections = cols;
                self.loading = false;
                Ok(())
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.loading = false;
                Err(error)
            }
        }
    }

    /// Open a collection. Caller must flush/close any open dirty editor before invoking.
    #[allow(clippy::too_many_arguments)]
    pub fn open_collection(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        ui_state: &UiStateStore,
        id: &str,
        expanded_nodes: &HashMap<String, bool>,
        defer_background_work: bool,
    ) -> Result<(), String> {
        if !self.collections.iter().any(|c| c.id == id) {
            return Err(format!("Collection '{id}' not found"));
        }
        self.active_collection_id = Some(id.to_string());
        self.broken_entries.clear();
        self.move_prompt = None;
        self.move_prompt_deferred = false;
        self.folder_ref_children.clear();
        self.folder_ref_readiness.cancel(None, None, None);

        let mut persisted = ui_state.load_ui_state();
        persisted.last_active_collection_id = Some(id.to_string());
        let _ = ui_state.save_ui_state(&persisted);

        if !defer_background_work {
            self.hydrate_active_collection_watch(
                services,
                watch_state,
                identity_cache,
                expanded_nodes,
            )?;
            self.validate_collection_entries(services, identity_cache, id)?;
        }
        Ok(())
    }

    pub fn hydrate_active_collection_watch(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<(), String> {
        let Some(id) = self.active_collection_id.clone() else {
            return Ok(());
        };
        services::initialize_identity_cache(services, identity_cache, id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)
    }

    pub fn create_collection(
        &mut self,
        services: &AppServices,
        name: &str,
    ) -> Result<Collection, String> {
        self.error = None;
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Collection name cannot be empty".into());
        }
        if self.collections.iter().any(|c| {
            c.name.eq_ignore_ascii_case(trimmed) || c.name.to_lowercase() == trimmed.to_lowercase()
        }) {
            let msg = format!("Collection name '{trimmed}' already exists");
            self.error = Some(msg.clone());
            return Err(msg);
        }
        let created =
            services::create_collection(services, trimmed.to_string()).inspect_err(|e| {
                self.error = Some(e.clone());
            })?;
        self.normalized_caches.insert(
            created.id.clone(),
            MetadataCacheState::from_collection(&created, 1, 0),
        );
        self.collections.push(created.clone());
        Ok(created)
    }

    pub fn rename_collection(
        &mut self,
        services: &AppServices,
        id: &str,
        new_name: &str,
    ) -> Result<(), String> {
        self.error = None;
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Collection name cannot be empty".into());
        }
        if self
            .collections
            .iter()
            .any(|c| c.id != id && c.name.to_lowercase() == trimmed.to_lowercase())
        {
            let msg = format!("Collection name '{trimmed}' already exists");
            self.error = Some(msg.clone());
            return Err(msg);
        }
        let Some(mut updated) = self.collections.iter().find(|c| c.id == id).cloned() else {
            return Err("Collection not found".into());
        };
        updated.name = trimmed.to_string();
        services::update_collection(services, updated).inspect_err(|e| {
            self.error = Some(e.clone());
        })?;
        if let Some(col) = self.collections.iter_mut().find(|c| c.id == id) {
            col.name = trimmed.to_string();
        }
        Ok(())
    }

    pub fn delete_collection(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        ui_state: &UiStateStore,
        id: &str,
    ) -> Result<(), String> {
        let needs_clear = self.delete_collection_deferred_watch(services, ui_state, id)?;
        if needs_clear {
            let _ = services::clear_watches(services, watch_state);
        }
        Ok(())
    }

    /// Delete a collection and update in-memory/UI state immediately without blocking on OS
    /// `ReadDirectoryChangesWatcher::unwatch` calls. Returns `true` when the caller should clear
    /// watches on a background thread.
    pub fn delete_collection_deferred_watch(
        &mut self,
        services: &AppServices,
        ui_state: &UiStateStore,
        id: &str,
    ) -> Result<bool, String> {
        self.error = None;
        services::delete_collection(services, id.to_string()).inspect_err(|e| {
            self.error = Some(e.clone());
        })?;
        self.collections.retain(|c| c.id != id);
        self.normalized_caches.remove(id);
        let mut needs_clear_watches = false;
        if self.active_collection_id.as_deref() == Some(id) {
            self.active_collection_id = None;
            self.broken_entries.clear();
            self.move_prompt = None;
            self.move_prompt_deferred = false;
            self.installed_watch_signature = None;
            let mut persisted = ui_state.load_ui_state();
            persisted.last_active_collection_id = None;
            let _ = ui_state.save_ui_state(&persisted);
            needs_clear_watches = true;
        }
        Ok(needs_clear_watches)
    }

    /// Execute a revisioned SQLite v2 mutation directly through `AppServices`.
    pub fn apply_mutation_v2(
        &mut self,
        services: &AppServices,
        request: MutationRequest,
    ) -> Result<MutationResult, SafetyError> {
        services::apply_collection_mutation_v2(services, request)
    }

    /// Add existing file paths to the active collection (at root or inside `parent_group_id`).
    pub fn add_files(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        paths: &[String],
        parent_group_id: Option<&str>,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        if let Some(group_id) = parent_group_id {
            let parent_path = self
                .active_collection()
                .and_then(|c| find_group_index_path(&c.entries, group_id))
                .ok_or_else(|| {
                    "The selected group is no longer available. Choose where to add the note again."
                        .to_string()
                })?;
            for path in paths {
                services::add_entry(
                    services,
                    active_id.clone(),
                    parent_path.clone(),
                    Entry::File {
                        id: uuid::Uuid::new_v4().to_string(),
                        path: path.clone(),
                    },
                )?;
            }
        } else {
            services::add_file_entries(services, active_id.clone(), paths.to_vec())?;
        }
        let deltas =
            self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.validate_collection_entries(services, identity_cache, &active_id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(deltas)
    }

    /// Exclusively create any missing `.md`/`.markdown` files before adding them to the active collection.
    /// Existing files are never overwritten; they are linked directly as-is.
    pub fn add_markdown_files_exclusive(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        paths: &[String],
        parent_group_id: Option<&str>,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        for path in paths {
            let candidate = Path::new(path);
            let is_md = candidate
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
                });
            if is_md && !candidate.exists() {
                let title = candidate
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Untitled Note");
                let initial_content = format!("# {title}\n\n");
                services::create_file(services, path.clone(), initial_content)
                    .map_err(|error| error.to_string())?;
            }
        }
        self.add_files(
            services,
            watch_state,
            identity_cache,
            paths,
            parent_group_id,
            expanded_nodes,
        )
    }

    pub fn add_folder_ref(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        path: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        services::add_folder_ref(services, active_id.clone(), path.to_string())?;
        let deltas =
            self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.validate_collection_entries(services, identity_cache, &active_id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(deltas)
    }

    pub fn create_group(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        name: &str,
        parent_path: Vec<usize>,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Entry, String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        let created =
            services::create_group(services, active_id.clone(), name.to_string(), parent_path)?;
        self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(created)
    }

    pub fn rename_group(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        group_id: &str,
        new_name: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<(), String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        services::rename_group(
            services,
            active_id.clone(),
            group_id.to_string(),
            new_name.to_string(),
        )?;
        self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(())
    }

    pub fn remove_entry(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        _identity_cache: &FileIdentityCache,
        entry_id: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let deltas = self.remove_entry_deferred_watch(services, entry_id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(deltas)
    }

    /// Remove an entry and reconcile authoritative metadata immediately without blocking the UI
    /// thread on full filesystem validation or synchronous OS watcher `unwatch` calls.
    pub fn remove_entry_deferred_watch(
        &mut self,
        services: &AppServices,
        entry_id: &str,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        services::remove_entry(services, active_id.clone(), entry_id.to_string())?;
        self.broken_entries.retain(|b| b.id != entry_id);
        if self
            .move_prompt
            .as_ref()
            .is_some_and(|p| p.entry_id == entry_id)
        {
            self.move_prompt = None;
            self.move_prompt_deferred = false;
        }
        self.installed_watch_signature = None;
        self.reconcile_metadata_only(services, &active_id)
    }

    pub fn delete_group_and_promote(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        _identity_cache: &FileIdentityCache,
        group_id: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let deltas = self.delete_group_deferred_watch(services, group_id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(deltas)
    }

    /// Delete a virtual group (promoting children) without blocking the UI thread on full
    /// filesystem validation or synchronous OS watcher `unwatch` calls.
    pub fn delete_group_deferred_watch(
        &mut self,
        services: &AppServices,
        group_id: &str,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        services::delete_group_and_promote(services, active_id.clone(), group_id.to_string())?;
        self.installed_watch_signature = None;
        self.reconcile_metadata_only(services, &active_id)
    }

    /// Compute the desired `(collection_id, watch_specs, signature)` for background watcher sync.
    pub fn active_watch_sync_payload(
        &self,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Option<(String, Vec<WatchSpec>, String)> {
        let active = self.active_collection()?;
        let specs = watch_specs_for_collection(active, expanded_nodes);
        let signature = watch_signature(&active.id, &specs);
        Some((active.id.clone(), specs, signature))
    }

    /// Fast metadata-only snapshot reconciliation (reads SQLite/collection state with zero OS
    /// watcher syscalls).
    fn reconcile_metadata_only(
        &mut self,
        services: &AppServices,
        collection_id: &str,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let previous = self.normalized_caches.get(collection_id).cloned();
        let (collection, revision, cursor) = if let Some(meta) = &services.metadata {
            let cursor = self
                .get_folder_ref_watch_cursor(collection_id)
                .unwrap_or(WatchCursor {
                    stream_id: String::new(),
                    subscription_epoch: String::new(),
                    sequence: 0,
                });
            let snap = meta
                .snapshot(collection_id, cursor)
                .map_err(|error| error.to_string())?;
            (snap.collection, snap.revision, snap.cursor)
        } else {
            let col = services.collections.load(collection_id)?;
            let next_rev = previous
                .as_ref()
                .map(|p| p.active_revision + 1)
                .unwrap_or(1);
            (
                col,
                next_rev,
                WatchCursor {
                    stream_id: String::new(),
                    subscription_epoch: String::new(),
                    sequence: 0,
                },
            )
        };
        let installed = MetadataCacheState::install_snapshot(
            &collection,
            revision,
            &cursor,
            previous.as_ref().map(|p| p.fallback_count).unwrap_or(0),
        );
        let deltas = previous
            .as_ref()
            .map(|prev| prev.derive_deltas_against(&installed))
            .unwrap_or_default();
        self.normalized_caches
            .insert(collection_id.to_string(), installed);
        for item in &mut self.collections {
            if item.id == collection_id {
                *item = collection.clone();
            }
        }
        Ok(deltas)
    }

    pub fn move_entry(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        entry_id: &str,
        new_parent_path: Vec<usize>,
        new_index: usize,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<(), String> {
        let Some(active_id) = self.active_collection_id.clone() else {
            return Err("No active collection".into());
        };
        services::move_entry(
            services,
            active_id.clone(),
            entry_id.to_string(),
            new_parent_path,
            new_index,
        )?;
        self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(())
    }

    pub fn relink_entry(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        identity_cache: &FileIdentityCache,
        entry_id: &str,
        new_path: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(mut updated) = self.active_collection().cloned() else {
            return Err("No active collection".into());
        };
        let active_id = updated.id.clone();
        fn update_path(entries: &mut [Entry], target: &str, next_path: &str) -> bool {
            for entry in entries {
                match entry {
                    Entry::File { id, path } | Entry::FolderRef { id, path } if id == target => {
                        *path = next_path.to_string();
                        return true;
                    }
                    Entry::Group { children, .. } => {
                        if update_path(children, target, next_path) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        if !update_path(&mut updated.entries, entry_id, new_path) {
            return Err(format!("Entry '{entry_id}' not found"));
        }
        services::update_collection(services, updated)?;
        let deltas =
            self.reconcile_collection_snapshot(services, watch_state, &active_id, expanded_nodes)?;
        self.validate_collection_entries(services, identity_cache, &active_id)?;
        self.watch_active_collection(services, watch_state, expanded_nodes)?;
        Ok(deltas)
    }

    /// Update a collection entry's path without blocking the UI thread on full filesystem
    /// validation or synchronous OS watch updates (caller dispatches watch sync in background).
    pub fn relink_entry_deferred_watch(
        &mut self,
        services: &AppServices,
        entry_id: &str,
        new_path: &str,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(mut updated) = self.active_collection().cloned() else {
            return Err("No active collection".into());
        };
        let active_id = updated.id.clone();
        fn update_path(entries: &mut [Entry], target: &str, next_path: &str) -> bool {
            for entry in entries {
                match entry {
                    Entry::File { id, path } | Entry::FolderRef { id, path } if id == target => {
                        *path = next_path.to_string();
                        return true;
                    }
                    Entry::Group { children, .. } => {
                        if update_path(children, target, next_path) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }
        if !update_path(&mut updated.entries, entry_id, new_path) {
            return Err(format!("Entry '{entry_id}' not found"));
        }
        services::update_collection(services, updated)?;
        self.broken_entries.retain(|b| b.id != entry_id);
        self.installed_watch_signature = None;
        self.reconcile_metadata_only(services, &active_id)
    }

    /// Refresh a cached FolderRef directory listing if present (used after file rename/delete).
    pub fn refresh_cached_folder_ref_dir(
        &mut self,
        services: &AppServices,
        dir_path: &str,
    ) -> Result<(), String> {
        let key = normalize_path_key(dir_path);
        if let std::collections::hash_map::Entry::Occupied(mut entry) =
            self.folder_ref_children.entry(key)
        {
            let contents = services::read_folder_children(services, dir_path.to_string())?;
            entry.insert(contents);
        }
        Ok(())
    }

    /// Lazy-load children of a FolderRef directory and cache reconciled entries.
    pub fn load_folder_ref_children(
        &mut self,
        services: &AppServices,
        folder_path: &str,
    ) -> Result<&[FsEntry], String> {
        let contents = services::read_folder_children(services, folder_path.to_string())?;
        let key = normalize_path_key(folder_path);
        self.folder_ref_children.insert(key.clone(), contents);
        Ok(self.folder_ref_children[&key].as_slice())
    }

    pub fn cached_folder_ref_children(&self, folder_path: &str) -> &[FsEntry] {
        let key = normalize_path_key(folder_path);
        self.folder_ref_children
            .get(&key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Synchronize active collection watches (files + expanded FolderRefs) and update cursor trust.
    pub fn watch_active_collection(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<(), String> {
        let Some(active) = self.active_collection().cloned() else {
            return Ok(());
        };
        let specs = watch_specs_for_collection(&active, expanded_nodes);
        let signature = watch_signature(&active.id, &specs);
        if self.installed_watch_signature.as_deref() == Some(signature.as_str()) {
            return Ok(());
        }
        let cursor =
            services::sync_collection_watches(services, watch_state, active.id.clone(), specs)?;
        if let Some(cache) = self.normalized_caches.get_mut(&active.id) {
            let same_epoch = cache.filesystem_stream_id == cursor.stream_id
                && cache.filesystem_subscription_epoch == cursor.subscription_epoch;
            if !same_epoch {
                cache.filesystem_stream_id = cursor.stream_id;
                cache.filesystem_subscription_epoch = cursor.subscription_epoch;
                cache.filesystem_sequence = 0;
                cache.filesystem_cursor_trusted = true;
            }
        }
        self.installed_watch_signature = Some(signature);
        Ok(())
    }

    /// Reconcile a collection from authoritative SQLite metadata + fresh watch cursor.
    pub fn reconcile_collection_snapshot(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        collection_id: &str,
        expanded_nodes: &HashMap<String, bool>,
    ) -> Result<Vec<MetadataEntryDelta>, String> {
        let Some(current) = self.get_collection(collection_id).cloned() else {
            return Ok(Vec::new());
        };
        let specs = watch_specs_for_collection(&current, expanded_nodes);
        let snapshot = services::reconcile_collection_snapshot(
            services,
            watch_state,
            collection_id.to_string(),
            specs,
        )
        .map_err(|error| error.to_string())?;

        let previous = self.normalized_caches.get(collection_id).cloned();
        if let Some(ref prev) = previous
            && snapshot.revision < prev.active_revision
        {
            return Ok(Vec::new());
        }
        let installed = MetadataCacheState::install_snapshot(
            &snapshot.collection,
            snapshot.revision,
            &snapshot.cursor,
            previous.as_ref().map(|p| p.fallback_count).unwrap_or(0),
        );
        let deltas = previous
            .as_ref()
            .map(|prev| prev.derive_deltas_against(&installed))
            .unwrap_or_default();
        self.normalized_caches
            .insert(collection_id.to_string(), installed);
        for item in &mut self.collections {
            if item.id == collection_id {
                *item = snapshot.collection.clone();
            }
        }
        Ok(deltas)
    }

    /// Apply incoming `CollectionDeltaV2` or reconcile snapshot on gap/invalid delta.
    pub fn handle_collection_delta_v2(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        delta: &CollectionDeltaV2,
        expanded_nodes: &HashMap<String, bool>,
    ) -> DeltaApplyOutcome {
        let Some(collection) = self.get_collection(&delta.collection_id).cloned() else {
            return DeltaApplyOutcome {
                accepted: false,
                needs_snapshot: false,
                continuity_deltas: Vec::new(),
            };
        };
        let cache = self
            .normalized_caches
            .entry(collection.id.clone())
            .or_insert_with(|| {
                MetadataCacheState::from_collection(
                    &collection,
                    delta.revision.saturating_sub(1),
                    0,
                )
            });
        if cache.active_revision >= delta.revision {
            return DeltaApplyOutcome {
                accepted: false,
                needs_snapshot: false,
                continuity_deltas: Vec::new(),
            };
        }
        let (accepted, needs_snapshot, parsed_deltas) = cache.apply_collection_delta(delta);
        if !accepted {
            let continuity_deltas = self
                .reconcile_collection_snapshot(
                    services,
                    watch_state,
                    &delta.collection_id,
                    expanded_nodes,
                )
                .unwrap_or_default();
            return DeltaApplyOutcome {
                accepted: false,
                needs_snapshot,
                continuity_deltas,
            };
        }
        let projected = cache.materialize(&collection);
        for item in &mut self.collections {
            if item.id == projected.id {
                *item = projected.clone();
            }
        }
        if self.active_collection_id.as_deref() == Some(delta.collection_id.as_str()) {
            let _ = self.watch_active_collection(services, watch_state, expanded_nodes);
        }
        DeltaApplyOutcome {
            accepted: true,
            needs_snapshot: false,
            continuity_deltas: parsed_deltas,
        }
    }

    /// Apply incoming `FilesystemChangesV2` batch, reconciling snapshot on gap/overflow.
    pub fn handle_filesystem_changes_v2(
        &mut self,
        services: &AppServices,
        watch_state: &WatchState,
        batch: &FilesystemChangesV2,
        expanded_nodes: &HashMap<String, bool>,
    ) -> FilesystemApplyOutcome {
        let Some(collection) = self.get_collection(&batch.collection_id).cloned() else {
            return FilesystemApplyOutcome {
                accepted: false,
                reconciled: false,
                invalidate_link_cache: false,
                changed_paths: Vec::new(),
                continuity_deltas: Vec::new(),
            };
        };
        let cache = self
            .normalized_caches
            .entry(collection.id.clone())
            .or_insert_with(|| MetadataCacheState::from_collection(&collection, 0, 0));
        let (accepted, needs_snapshot) = cache.apply_filesystem_feed(batch);
        if !accepted {
            if !needs_snapshot {
                return FilesystemApplyOutcome {
                    accepted: false,
                    reconciled: false,
                    invalidate_link_cache: false,
                    changed_paths: Vec::new(),
                    continuity_deltas: Vec::new(),
                };
            }
            let continuity_deltas = self
                .reconcile_collection_snapshot(
                    services,
                    watch_state,
                    &batch.collection_id,
                    expanded_nodes,
                )
                .unwrap_or_default();
            return FilesystemApplyOutcome {
                accepted: false,
                reconciled: true,
                invalidate_link_cache: true,
                changed_paths: Vec::new(),
                continuity_deltas,
            };
        }

        let mut path_flags: HashMap<String, bool> = HashMap::new();
        for change in &batch.changes {
            let path = change
                .changed_file_path
                .as_deref()
                .unwrap_or(&change.path)
                .to_string();
            let modified = change.kind == "modified";
            path_flags
                .entry(path)
                .and_modify(|flag| *flag = *flag || modified)
                .or_insert(modified);
        }
        FilesystemApplyOutcome {
            accepted: true,
            reconciled: false,
            invalidate_link_cache: !batch.changes.is_empty(),
            changed_paths: path_flags.into_iter().collect(),
            continuity_deltas: Vec::new(),
        }
    }

    pub fn handle_entry_deleted(&mut self, entry_id: &str, path: &str) {
        if !self.broken_entries.iter().any(|b| b.id == entry_id) {
            self.broken_entries.push(BrokenEntry {
                id: entry_id.to_string(),
                path: path.to_string(),
                reason: "File not found (deleted outside app)".into(),
            });
        }
    }

    /// Validate all File and FolderRef entries in `collection_id` and run OS file-ID move detection.
    pub fn validate_collection_entries(
        &mut self,
        services: &AppServices,
        identity_cache: &FileIdentityCache,
        collection_id: &str,
    ) -> Result<Vec<BrokenEntry>, String> {
        let mut collection = services.collections.load(collection_id)?;
        let mut entries = Vec::new();
        fn collect(entries: &[Entry], out: &mut Vec<(String, String, bool)>) {
            for entry in entries {
                match entry {
                    Entry::File { id, path } => out.push((id.clone(), path.clone(), true)),
                    Entry::FolderRef { id, path } => out.push((id.clone(), path.clone(), false)),
                    Entry::Group { children, .. } => collect(children, out),
                }
            }
        }
        collect(&collection.entries, &mut entries);

        let mut broken = Vec::new();
        for (id, path, is_file) in entries {
            if !services.filesystem.exists(&path) {
                broken.push(BrokenEntry {
                    id,
                    path,
                    reason: if is_file {
                        "File not found".into()
                    } else {
                        "Folder not found".into()
                    },
                });
            }
        }

        collection.metadata = Some(tauri_app_lib::application::domain::CollectionMetadata {
            last_validated_at: Some(
                chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            ),
            broken_entry_ids: broken.iter().map(|entry| entry.id.clone()).collect(),
        });
        services.collections.save(&collection)?;
        if let Some(meta) = &services.metadata {
            let cursor = self
                .get_folder_ref_watch_cursor(collection_id)
                .unwrap_or(WatchCursor {
                    stream_id: String::new(),
                    subscription_epoch: String::new(),
                    sequence: 0,
                });
            if let Ok(snapshot) = meta.snapshot(collection_id, cursor)
                && let Some(cache) = self.normalized_caches.get_mut(collection_id)
            {
                cache.active_revision = snapshot.revision;
            }
        }

        if self.active_collection_id.as_deref() == Some(collection_id) {
            self.broken_entries = broken.clone();
            for broken_entry in &broken {
                if self.move_prompt.as_ref().map(|p| p.entry_id.as_str())
                    != Some(broken_entry.id.as_str())
                    && let Ok(Some(detected_path)) = services::detect_moved_entry(
                        services,
                        identity_cache,
                        collection_id.to_string(),
                        broken_entry.id.clone(),
                        broken_entry.path.clone(),
                    )
                {
                    let file_name = Path::new(&broken_entry.path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&broken_entry.path)
                        .to_string();
                    self.move_prompt = Some(MovePrompt {
                        entry_id: broken_entry.id.clone(),
                        old_path: broken_entry.path.clone(),
                        new_path: detected_path,
                        file_name,
                    });
                    self.move_prompt_deferred = false;
                    break;
                }
            }
        }

        Ok(broken)
    }

    pub fn clear_move_prompt(&mut self) {
        self.move_prompt = None;
        self.move_prompt_deferred = false;
    }

    pub fn defer_move_prompt(&mut self) {
        if self.move_prompt.is_some() {
            self.move_prompt_deferred = true;
        }
    }

    pub fn review_move_prompt(&mut self) {
        if self.move_prompt.is_some() {
            self.move_prompt_deferred = false;
        }
    }

    // --- Archive export / import workflows ---

    pub fn import_folder(
        &mut self,
        services: &AppServices,
        path: &str,
        name: &str,
    ) -> Result<Collection, String> {
        self.error = None;
        if self
            .collections
            .iter()
            .any(|c| c.name.to_lowercase() == name.to_lowercase())
        {
            let msg = format!("Collection name '{name}' already exists");
            self.error = Some(msg.clone());
            return Err(msg);
        }
        let imported = services::import_folder(services, path.to_string(), name.to_string())
            .inspect_err(|e| {
                self.error = Some(e.clone());
            })?;
        self.normalized_caches.insert(
            imported.id.clone(),
            MetadataCacheState::from_collection(&imported, 1, 0),
        );
        self.collections.push(imported.clone());
        Ok(imported)
    }

    pub fn export_collection_to_folder(
        &mut self,
        services: &AppServices,
        collection_id: &str,
        dest_path: &str,
    ) -> Result<(), String> {
        self.error = None;
        services::export_collection_to_folder(
            services,
            collection_id.to_string(),
            dest_path.to_string(),
        )
        .map_err(|error| {
            let msg = error.to_string();
            self.error = Some(msg.clone());
            msg
        })
    }

    pub fn export_collection_to_zip(
        &mut self,
        services: &AppServices,
        collection_id: &str,
        dest_zip_path: &str,
    ) -> Result<(), String> {
        self.error = None;
        services::export_collection_to_zip(
            services,
            collection_id.to_string(),
            dest_zip_path.to_string(),
        )
        .map_err(|error| {
            let msg = error.to_string();
            self.error = Some(msg.clone());
            msg
        })
    }

    pub fn check_zip_conflicts(
        &self,
        services: &AppServices,
        zip_path: &str,
        dest_folder: &str,
    ) -> Result<Vec<ZipConflict>, String> {
        services::check_zip_conflicts(services, zip_path.to_string(), dest_folder.to_string())
            .map_err(|error| error.to_string())
    }

    pub fn import_zip(
        &mut self,
        services: &AppServices,
        zip_path: &str,
        dest_folder: &str,
        resolutions: HashMap<String, String>,
    ) -> Result<Collection, String> {
        self.error = None;
        let imported = services::import_zip(
            services,
            zip_path.to_string(),
            dest_folder.to_string(),
            resolutions,
        )
        .map_err(|error| {
            let msg = error.to_string();
            self.error = Some(msg.clone());
            msg
        })?;
        self.normalized_caches.insert(
            imported.id.clone(),
            MetadataCacheState::from_collection(&imported, 1, 0),
        );
        self.collections.push(imported.clone());
        Ok(imported)
    }
}

pub fn find_group_index_path(entries: &[Entry], group_id: &str) -> Option<Vec<usize>> {
    for (index, entry) in entries.iter().enumerate() {
        if let Entry::Group { id, children, .. } = entry {
            if id == group_id {
                return Some(vec![index]);
            }
            if let Some(mut nested) = find_group_index_path(children, group_id) {
                nested.insert(0, index);
                return Some(nested);
            }
        }
    }
    None
}

pub fn find_entry_by_id<'a>(entries: &'a [Entry], target_id: &str) -> Option<&'a Entry> {
    for entry in entries {
        match entry {
            Entry::File { id, .. } | Entry::FolderRef { id, .. } if id == target_id => {
                return Some(entry);
            }
            Entry::Group { id, children, .. } => {
                if id == target_id {
                    return Some(entry);
                }
                if let Some(found) = find_entry_by_id(children, target_id) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

pub fn find_entry_id_by_path(entries: &[Entry], target_path: &str) -> Option<String> {
    for entry in entries {
        match entry {
            Entry::File { id, path } if paths_equal(Some(path), Some(target_path)) => {
                return Some(id.clone());
            }
            Entry::Group { children, .. } => {
                if let Some(found) = find_entry_id_by_path(children, target_path) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

pub fn watch_specs_for_collection(
    collection: &Collection,
    expanded_nodes: &HashMap<String, bool>,
) -> Vec<WatchSpec> {
    let mut specs = Vec::new();
    fn visit(
        entries: &[Entry],
        expanded_nodes: &HashMap<String, bool>,
        specs: &mut Vec<WatchSpec>,
    ) {
        for entry in entries {
            match entry {
                Entry::File { id, path } => specs.push(WatchSpec {
                    path: PathBuf::from(path),
                    entry_id: id.clone(),
                    recursive: false,
                }),
                Entry::FolderRef { id, path }
                    if expanded_nodes.get(id).copied().unwrap_or(false) =>
                {
                    specs.push(WatchSpec {
                        path: PathBuf::from(path),
                        entry_id: id.clone(),
                        recursive: true,
                    });
                }
                Entry::Group { children, .. } => visit(children, expanded_nodes, specs),
                Entry::FolderRef { .. } => {}
            }
        }
    }
    visit(&collection.entries, expanded_nodes, &mut specs);
    specs
}

fn watch_signature(collection_id: &str, specs: &[WatchSpec]) -> String {
    let mut parts: Vec<String> = specs
        .iter()
        .map(|spec| {
            format!(
                "{}\0{}\0{}",
                spec.path.to_string_lossy(),
                spec.entry_id,
                spec.recursive
            )
        })
        .collect();
    parts.sort();
    format!("{collection_id}\0{}", parts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BackendRuntime;
    use tauri_app_lib::ipc::dto::FilesystemChangeV2;
    use tauri_app_lib::metadata::MutationOperation;
    use tauri_app_lib::platform_paths::AppPaths;

    #[test]
    fn collection_crud_exclusive_markdown_add_and_zip_roundtrip() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let mut state = CollectionsState::new();
        let expanded = HashMap::new();

        let col = state.create_collection(&runtime.services, "Notes").unwrap();
        state
            .open_collection(
                &runtime.services,
                &runtime.watch_state,
                &runtime.identity_cache,
                &runtime.ui_state_store,
                &col.id,
                &expanded,
                false,
            )
            .unwrap();

        // Exclusive add creates missing `.md` without overwriting existing `.md`.
        let new_md = temp.path().join("fresh.md");
        let existing_md = temp.path().join("existing.md");
        std::fs::write(&existing_md, "keep me").unwrap();
        state
            .add_markdown_files_exclusive(
                &runtime.services,
                &runtime.watch_state,
                &runtime.identity_cache,
                &[
                    new_md.to_string_lossy().into_owned(),
                    existing_md.to_string_lossy().into_owned(),
                ],
                None,
                &expanded,
            )
            .unwrap();
        assert_eq!(std::fs::read_to_string(&new_md).unwrap(), "# fresh\n\n");
        assert_eq!(std::fs::read_to_string(&existing_md).unwrap(), "keep me");
        assert_eq!(state.active_collection().unwrap().entries.len(), 2);

        // Export & preflight/import ZIP (rename source first so imported name doesn't collide).
        let zip_path = temp.path().join("export.zip");
        state
            .export_collection_to_zip(&runtime.services, &col.id, &zip_path.to_string_lossy())
            .unwrap();
        state
            .rename_collection(&runtime.services, &col.id, "Notes Original")
            .unwrap();
        let extract_dir = temp.path().join("extracted");
        std::fs::create_dir_all(&extract_dir).unwrap();
        let conflicts = state
            .check_zip_conflicts(
                &runtime.services,
                &zip_path.to_string_lossy(),
                &extract_dir.to_string_lossy(),
            )
            .unwrap();
        assert!(conflicts.is_empty());
        let imported = state
            .import_zip(
                &runtime.services,
                &zip_path.to_string_lossy(),
                &extract_dir.to_string_lossy(),
                HashMap::new(),
            )
            .unwrap();
        assert_eq!(imported.entries.len(), 2);
    }

    #[test]
    fn v2_delta_gap_and_filesystem_overflow_reconcile_from_sqlite_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let mut state = CollectionsState::new();
        let expanded = HashMap::new();

        let col = state.create_collection(&runtime.services, "Delta").unwrap();
        state
            .open_collection(
                &runtime.services,
                &runtime.watch_state,
                &runtime.identity_cache,
                &runtime.ui_state_store,
                &col.id,
                &expanded,
                false,
            )
            .unwrap();

        let note = temp.path().join("alpha.md");
        std::fs::write(&note, "# Alpha").unwrap();

        let base_rev = state.active_revision(&col.id);
        let res = state
            .apply_mutation_v2(
                &runtime.services,
                MutationRequest {
                    collection_id: col.id.clone(),
                    expected_revision: base_rev,
                    mutation_id: "m-1".into(),
                    operation: MutationOperation::AddEntry {
                        parent_path: vec![],
                        entry: Entry::File {
                            id: "e-alpha".into(),
                            path: note.to_string_lossy().into_owned(),
                        },
                    },
                },
            )
            .unwrap();
        assert_eq!(res.revision, base_rev + 1);

        // Apply contiguous delta -> accepted without snapshot fallback.
        let ok = state.handle_collection_delta_v2(
            &runtime.services,
            &runtime.watch_state,
            &CollectionDeltaV2 {
                collection_id: col.id.clone(),
                revision: res.revision,
                mutation_id: "m-1".into(),
                changes: res.changes,
                origin: "ui".into(),
            },
            &expanded,
        );
        assert!(ok.accepted);
        assert!(!ok.needs_snapshot);
        assert_eq!(state.active_collection().unwrap().entries.len(), 1);

        // Gap revision 99 -> triggers snapshot reconciliation.
        let gap = state.handle_collection_delta_v2(
            &runtime.services,
            &runtime.watch_state,
            &CollectionDeltaV2 {
                collection_id: col.id.clone(),
                revision: 99,
                mutation_id: "m-99".into(),
                changes: serde_json::json!([]),
                origin: "ui".into(),
            },
            &expanded,
        );
        assert!(!gap.accepted);
        assert!(gap.needs_snapshot);

        // Filesystem overflow -> triggers snapshot reconciliation.
        let overflow = state.handle_filesystem_changes_v2(
            &runtime.services,
            &runtime.watch_state,
            &FilesystemChangesV2 {
                collection_id: col.id.clone(),
                stream_id: "s".into(),
                subscription_epoch: "e".into(),
                sequence: 1,
                overflow: true,
                changes: vec![FilesystemChangeV2 {
                    kind: "modified".into(),
                    entry_id: Some("e-alpha".into()),
                    path: note.to_string_lossy().into_owned(),
                    old_path: None,
                    changed_file_path: None,
                }],
            },
            &expanded,
        );
        assert!(!overflow.accepted);
        assert!(overflow.reconciled);
    }

    #[test]
    fn folder_ref_readiness_and_moved_file_detection_work() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let folder_root = temp.path().join("vault");
        std::fs::create_dir_all(&folder_root).unwrap();
        let child = folder_root.join("child.md");
        std::fs::write(&child, "# Child").unwrap();

        let mut readiness = FolderRefReadiness::default();
        let intent = FolderRefIntent {
            collection_id: "col-1".into(),
            folder_ref_entry_id: "fr-1".into(),
            root_path: folder_root.to_string_lossy().into_owned(),
            child_path: child.to_string_lossy().into_owned(),
            stream_id: "stream".into(),
            subscription_epoch: "epoch".into(),
            generation: 1,
        };
        readiness.begin_intent(intent.clone());
        let snap = readiness
            .resolve_intent_with_delays(&runtime.services, &intent, &[0, 5])
            .unwrap();
        assert_eq!(snap.content, "# Child");
        assert_eq!(
            readiness.active_record().unwrap().status,
            FolderRefReadinessStatus::Ready
        );

        // Missing child becomes Broken + retryable.
        let missing_intent = FolderRefIntent {
            child_path: folder_root.join("later.md").to_string_lossy().into_owned(),
            generation: 2,
            ..intent
        };
        readiness.begin_intent(missing_intent.clone());
        assert!(
            readiness
                .resolve_intent_with_delays(&runtime.services, &missing_intent, &[0, 5])
                .is_err()
        );
        let rec = readiness.active_record().unwrap();
        assert_eq!(rec.status, FolderRefReadinessStatus::Broken);
        assert!(rec.retryable);

        // Move detection with FileIdentityCache.
        let mut state = CollectionsState::new();
        let expanded = HashMap::new();
        let col = state
            .create_collection(&runtime.services, "MoveTest")
            .unwrap();
        state
            .open_collection(
                &runtime.services,
                &runtime.watch_state,
                &runtime.identity_cache,
                &runtime.ui_state_store,
                &col.id,
                &expanded,
                false,
            )
            .unwrap();
        let old_note = folder_root.join("before.md");
        std::fs::write(&old_note, "move me").unwrap();
        state
            .add_files(
                &runtime.services,
                &runtime.watch_state,
                &runtime.identity_cache,
                &[old_note.to_string_lossy().into_owned()],
                None,
                &expanded,
            )
            .unwrap();
        services::initialize_identity_cache(
            &runtime.services,
            &runtime.identity_cache,
            col.id.clone(),
        )
        .unwrap();
        let renamed_note = folder_root.join("after.md");
        std::fs::rename(&old_note, &renamed_note).unwrap();
        let broken = state
            .validate_collection_entries(&runtime.services, &runtime.identity_cache, &col.id)
            .unwrap();
        assert_eq!(broken.len(), 1);
        assert!(state.move_prompt.is_some());
        assert!(paths_equal(
            Some(&state.move_prompt.as_ref().unwrap().new_path),
            Some(&renamed_note.to_string_lossy())
        ));

        // Deferred-watch removal clears matching broken entry & move prompt immediately
        // without blocking on filesystem validation or watcher unwatch.
        let removed_id = state.broken_entries[0].id.clone();
        let deltas = state
            .remove_entry_deferred_watch(&runtime.services, &removed_id)
            .unwrap();
        assert!(
            deltas
                .iter()
                .any(|d| d.entry_id == removed_id && d.kind == MetadataDeltaKind::Removed)
        );
        assert!(state.broken_entries.is_empty());
        assert!(state.move_prompt.is_none());

        // Deferred-watch collection deletion clears active collection immediately.
        let needs_clear = state
            .delete_collection_deferred_watch(&runtime.services, &runtime.ui_state_store, &col.id)
            .unwrap();
        assert!(needs_clear);
        assert!(state.active_collection_id.is_none());
        assert!(state.collections.is_empty());
    }
}
