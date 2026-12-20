use crate::ipc::dto::{
    CollectionDeltaV2, FileEventPayload, FilesystemChangesV2, FolderEventPayload,
    RenameEventPayload,
};
use crate::settings::Settings;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;

/// Kind of high-level collection mutation notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionChangeKind {
    Created,
    Updated,
    Deleted,
    EntriesChanged,
}

/// Individual watched filesystem entry change event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsEntryChangeKind {
    Renamed {
        entry_id: String,
        old_path: String,
        new_path: String,
    },
    Modified {
        entry_id: String,
        path: String,
    },
    Deleted {
        entry_id: String,
        path: String,
    },
    FolderChanged {
        entry_id: String,
        path: String,
        changed_file_path: String,
    },
}

/// Pure-Rust backend events decoupled from Tauri's IPC emitter.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    /// Revisioned SQLite v2 metadata delta (`collection-delta-v2`).
    CollectionMetadataChangedV2(CollectionDeltaV2),
    /// Coalesced Watcher v2 filesystem change batch (`filesystem-changes-v2`).
    WatchChangesV2(FilesystemChangesV2),
    /// Individual watched entry event (`entry-renamed`, `file-modified`, `entry-deleted`, `folder-changed`).
    FsEntryChanged(FsEntryChangeKind),
    /// Emitted when watcher channel overflows or batch truncation requires snapshot rescan.
    WatchRescanNeeded {
        collection_id: String,
        stream_id: String,
        subscription_epoch: String,
        sequence: u64,
    },
    /// High-level collection lifecycle or entry mutation event.
    CollectionChanged {
        collection_id: String,
        kind: CollectionChangeKind,
    },
    /// Emitted when settings are saved or recovered.
    SettingsChanged(Box<Settings>),
}

/// Thread-safe event sink implemented by GPUI channels, tests, or Tauri's emitter.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: BackendEvent);
}

/// No-op event sink used when no listener is attached.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEventSink;

impl EventSink for NoopEventSink {
    fn emit(&self, _event: BackendEvent) {}
}

/// Multi-subscriber in-process `mpsc` event sink for GPUI windows, background workers, and tests.
pub struct ChannelEventSink {
    subscribers: Mutex<Vec<Sender<BackendEvent>>>,
}

impl ChannelEventSink {
    pub fn new() -> Self {
        Self {
            subscribers: Mutex::new(Vec::new()),
        }
    }

    pub fn from_sender(sender: Sender<BackendEvent>) -> Self {
        Self {
            subscribers: Mutex::new(vec![sender]),
        }
    }

    /// Subscribe a new receiver to all subsequent backend events.
    pub fn subscribe(&self) -> Receiver<BackendEvent> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut list) = self.subscribers.lock() {
            list.push(tx);
        }
        rx
    }

    /// Attach an existing channel sender.
    pub fn add_sender(&self, sender: Sender<BackendEvent>) {
        if let Ok(mut list) = self.subscribers.lock() {
            list.push(sender);
        }
    }
}

impl Default for ChannelEventSink {
    fn default() -> Self {
        Self::new()
    }
}

impl EventSink for ChannelEventSink {
    fn emit(&self, event: BackendEvent) {
        if let Ok(mut list) = self.subscribers.lock() {
            list.retain(|sender| sender.send(event.clone()).is_ok());
        }
    }
}

/// Tauri adapter bridging `BackendEvent` to `tauri::Emitter::emit`.
#[cfg(feature = "tauri-runtime")]
#[derive(Clone)]
pub struct TauriEventSink(tauri::AppHandle);

#[cfg(feature = "tauri-runtime")]
impl TauriEventSink {
    pub fn new(app: tauri::AppHandle) -> Self {
        Self(app)
    }

    pub fn app_handle(&self) -> &tauri::AppHandle {
        &self.0
    }
}

#[cfg(feature = "tauri-runtime")]
impl EventSink for TauriEventSink {
    fn emit(&self, event: BackendEvent) {
        use tauri::Emitter;
        match event {
            BackendEvent::CollectionMetadataChangedV2(delta) => {
                let _ = self.0.emit("collection-delta-v2", delta);
            }
            BackendEvent::WatchChangesV2(changes) => {
                let _ = self.0.emit("filesystem-changes-v2", changes);
            }
            BackendEvent::FsEntryChanged(kind) => match kind {
                FsEntryChangeKind::Renamed {
                    entry_id,
                    old_path,
                    new_path,
                } => {
                    let _ = self.0.emit(
                        "entry-renamed",
                        RenameEventPayload {
                            entry_id,
                            old_path,
                            new_path,
                        },
                    );
                }
                FsEntryChangeKind::Modified { entry_id, path } => {
                    let _ = self
                        .0
                        .emit("file-modified", FileEventPayload { entry_id, path });
                }
                FsEntryChangeKind::Deleted { entry_id, path } => {
                    let _ = self
                        .0
                        .emit("entry-deleted", FileEventPayload { entry_id, path });
                }
                FsEntryChangeKind::FolderChanged {
                    entry_id,
                    path,
                    changed_file_path,
                } => {
                    let _ = self.0.emit(
                        "folder-changed",
                        FolderEventPayload {
                            entry_id,
                            path,
                            changed_file_path,
                        },
                    );
                }
            },
            BackendEvent::WatchRescanNeeded { .. }
            | BackendEvent::CollectionChanged { .. }
            | BackendEvent::SettingsChanged(_) => {}
        }
    }
}

/// Convert `FsEntryChangeKind` into legacy payload types when needed for tests or bridges.
impl FsEntryChangeKind {
    pub fn as_file_payload(&self) -> Option<FileEventPayload> {
        match self {
            Self::Modified { entry_id, path } | Self::Deleted { entry_id, path } => {
                Some(FileEventPayload {
                    entry_id: entry_id.clone(),
                    path: path.clone(),
                })
            }
            _ => None,
        }
    }

    pub fn as_rename_payload(&self) -> Option<RenameEventPayload> {
        match self {
            Self::Renamed {
                entry_id,
                old_path,
                new_path,
            } => Some(RenameEventPayload {
                entry_id: entry_id.clone(),
                old_path: old_path.clone(),
                new_path: new_path.clone(),
            }),
            _ => None,
        }
    }

    pub fn as_folder_payload(&self) -> Option<FolderEventPayload> {
        match self {
            Self::FolderChanged {
                entry_id,
                path,
                changed_file_path,
            } => Some(FolderEventPayload {
                entry_id: entry_id.clone(),
                path: path.clone(),
                changed_file_path: changed_file_path.clone(),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_event_sink_delivers_to_multiple_subscribers_and_prunes_dropped() {
        let sink = ChannelEventSink::new();
        let rx1 = sink.subscribe();
        let rx2 = sink.subscribe();

        sink.emit(BackendEvent::CollectionChanged {
            collection_id: "col-1".into(),
            kind: CollectionChangeKind::Created,
        });

        assert!(matches!(
            rx1.try_recv().unwrap(),
            BackendEvent::CollectionChanged {
                ref collection_id,
                kind: CollectionChangeKind::Created
            } if collection_id == "col-1"
        ));
        assert!(matches!(
            rx2.try_recv().unwrap(),
            BackendEvent::CollectionChanged {
                ref collection_id,
                kind: CollectionChangeKind::Created
            } if collection_id == "col-1"
        ));

        drop(rx1);
        sink.emit(BackendEvent::SettingsChanged(Box::default()));
        assert!(matches!(
            rx2.try_recv().unwrap(),
            BackendEvent::SettingsChanged(_)
        ));
        assert_eq!(sink.subscribers.lock().unwrap().len(), 1);
    }
}
