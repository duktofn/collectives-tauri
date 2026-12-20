use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
#[cfg(feature = "tauri-runtime")]
use tauri::Manager;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickNote {
    pub id: String,
    pub title: Option<String>,
    pub content: String,
    pub revision: u64,
    pub updated_at: u64,
    pub write_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickNoteSummary {
    pub id: String,
    pub display_title: String,
    pub title: Option<String>,
    pub revision: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WriteQuickNoteResult {
    Saved { note: QuickNote },
    Stale { current: QuickNote },
    NotFound { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeleteQuickNoteResult {
    Deleted { id: String },
    Stale { current: QuickNote },
    NotFound { id: String },
    ConfirmationRequired,
}

/// One serialized connection, opened lazily so a broken Quick Notes store does
/// not prevent unrelated collections from opening.
pub struct QuickNoteRepository {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
}

impl QuickNoteRepository {
    pub fn from_paths(paths: &crate::platform_paths::AppPaths) -> Self {
        Self::lazy(paths.quick_notes_db_path())
    }

    #[cfg(feature = "tauri-runtime")]
    pub fn from_app(app: &tauri::AppHandle) -> Result<Self, String> {
        Ok(Self::lazy(
            app.path()
                .app_data_dir()
                .map_err(|e| e.to_string())?
                .join("quick-notes.sqlite"),
        ))
    }

    pub fn in_memory() -> Result<Self, String> {
        Self::open(":memory:")
    }

    fn lazy(path: PathBuf) -> Self {
        Self {
            path,
            connection: Mutex::new(None),
        }
    }

    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let repository = Self::lazy(path.into());
        repository.with(|_| Ok(()))?;
        Ok(repository)
    }

    fn with<T>(
        &self,
        action: impl FnOnce(&mut Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut slot = self
            .connection
            .lock()
            .map_err(|_| "quick_notes_lock_poisoned".to_string())?;
        if slot.is_none() {
            *slot = Some(connect(&self.path)?);
        }
        action(slot.as_mut().expect("connection initialized"))
    }

    pub fn list(&self) -> Result<Vec<QuickNoteSummary>, String> {
        self.with(|connection| {
            let mut statement = connection.prepare("SELECT id, title, revision, updated_at, content FROM quick_notes ORDER BY updated_at DESC, id").map_err(error)?;
            let rows = statement.query_map([], |row| Ok(QuickNoteSummary {
                id: row.get(0)?, title: row.get(1)?, revision: row.get(2)?, updated_at: row.get(3)?,
                display_title: display_title(row.get::<_, Option<String>>(1)?.as_deref(), &row.get::<_, String>(4)?),
            })).map_err(error)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(error)
        })
    }

    pub fn read(&self, id: &str) -> Result<Option<QuickNote>, String> {
        self.with(|connection| find(connection, id))
    }

    pub fn create(&self, title: Option<String>, content: String) -> Result<QuickNote, String> {
        self.with(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
            let note = QuickNote { id: uuid::Uuid::new_v4().to_string(), title, content, revision: 1,
                updated_at: now()?, write_id: uuid::Uuid::new_v4().to_string() };
            transaction.execute("INSERT INTO quick_notes (id,title,content,revision,updated_at,write_id) VALUES (?1,?2,?3,1,?4,?5)",
                params![note.id,note.title,note.content,note.updated_at,note.write_id]).map_err(error)?;
            transaction.commit().map_err(error)?;
            Ok(note)
        })
    }

    pub fn write(
        &self,
        id: &str,
        expected_revision: u64,
        title: Option<String>,
        content: String,
        write_id: &str,
    ) -> Result<WriteQuickNoteResult, String> {
        if uuid::Uuid::parse_str(write_id).is_err() {
            return Err("quick_notes_invalid_write_id".into());
        }
        self.with(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
            let Some(current) = find(&transaction, id)? else { return Ok(WriteQuickNoteResult::NotFound { id: id.into() }); };
            if current.write_id == write_id {
                if current.content != content || current.title != title { return Err("quick_notes_write_id_reused".into()); }
                return Ok(WriteQuickNoteResult::Saved { note: current });
            }
            if current.revision != expected_revision { return Ok(WriteQuickNoteResult::Stale { current }); }
            // Revisions cross the JS boundary and must remain exact integers.
            let revision = current.revision.checked_add(1).filter(|v| *v <= 9_007_199_254_740_991).ok_or("quick_notes_revision_exhausted")?;
            let note = QuickNote { title, content, revision, updated_at: now()?, write_id: write_id.into(), ..current };
            transaction.execute("UPDATE quick_notes SET title=?2,content=?3,revision=?4,updated_at=?5,write_id=?6 WHERE id=?1 AND revision=?7",
                params![id,note.title,note.content,note.revision,note.updated_at,note.write_id,expected_revision]).map_err(error)?;
            transaction.commit().map_err(error)?;
            Ok(WriteQuickNoteResult::Saved { note })
        })
    }

    pub fn delete(
        &self,
        id: &str,
        expected_revision: u64,
        confirmed: bool,
    ) -> Result<DeleteQuickNoteResult, String> {
        if !confirmed {
            return Ok(DeleteQuickNoteResult::ConfirmationRequired);
        }
        self.with(|connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(error)?;
            let Some(current) = find(&transaction, id)? else {
                return Ok(DeleteQuickNoteResult::NotFound { id: id.into() });
            };
            if current.revision != expected_revision {
                return Ok(DeleteQuickNoteResult::Stale { current });
            }
            transaction
                .execute(
                    "DELETE FROM quick_notes WHERE id=?1 AND revision=?2",
                    params![id, expected_revision],
                )
                .map_err(error)?;
            transaction.commit().map_err(error)?;
            Ok(DeleteQuickNoteResult::Deleted { id: id.into() })
        })
    }
}

fn connect(path: &PathBuf) -> Result<Connection, String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut connection = Connection::open(path).map_err(error)?;
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(error)?;
    let check: String = connection
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(error)?;
    if check != "ok" {
        return Err("quick_notes_corrupt_database".into());
    }
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(error)?;
    if !(0..=1).contains(&version) {
        return Err("quick_notes_unsupported_schema".into());
    }
    // Validate known schema shape before changing journal metadata on an existing file.
    if version == 1 {
        connection
            .prepare(
                "SELECT id,title,content,revision,updated_at,write_id FROM quick_notes LIMIT 0",
            )
            .map_err(error)?;
    } else {
        let tables: i64 = connection.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'", [], |r| r.get(0)).map_err(error)?;
        if tables != 0 {
            return Err("quick_notes_unrecognized_schema".into());
        }
    }
    let mode: String = connection
        .pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))
        .map_err(error)?;
    if !mode.eq_ignore_ascii_case("wal") && path != std::path::Path::new(":memory:") {
        return Err("quick_notes_wal_unavailable".into());
    }
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(error)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    // Recheck under the write lock: another process may have migrated while
    // this connection waited for BEGIN IMMEDIATE.
    let version: i64 = transaction
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(error)?;
    if !(0..=1).contains(&version) {
        return Err("quick_notes_unsupported_schema".into());
    }
    if version == 0 {
        transaction.execute_batch("CREATE TABLE quick_notes (id TEXT PRIMARY KEY NOT NULL,title TEXT,content TEXT NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),updated_at INTEGER NOT NULL,write_id TEXT NOT NULL); PRAGMA user_version=1;").map_err(error)?;
    }
    transaction
        .prepare("SELECT id,title,content,revision,updated_at,write_id FROM quick_notes LIMIT 0")
        .map_err(error)?;
    transaction.commit().map_err(error)?;
    Ok(connection)
}

fn find(connection: &Connection, id: &str) -> Result<Option<QuickNote>, String> {
    connection
        .query_row(
            "SELECT id,title,content,revision,updated_at,write_id FROM quick_notes WHERE id=?1",
            [id],
            |row| {
                Ok(QuickNote {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    content: row.get(2)?,
                    revision: row.get(3)?,
                    updated_at: row.get(4)?,
                    write_id: row.get(5)?,
                })
            },
        )
        .optional()
        .map_err(error)
}
fn now() -> Result<u64, String> {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis(),
    )
    .map_err(|e| e.to_string())
}
fn error(error: rusqlite::Error) -> String {
    format!("quick_notes_storage_error: {error}")
}

pub fn display_title(title: Option<&str>, content: &str) -> String {
    title
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            content
                .lines()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.trim().to_owned())
        })
        .unwrap_or_else(|| "Untitled".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sqlite_full_rolls_back_without_claiming_a_receipt() {
        let directory = tempfile::tempdir().unwrap();
        let repository = QuickNoteRepository::open(directory.path().join("full.sqlite")).unwrap();
        let note = repository.create(None, "preserved".into()).unwrap();
        repository
            .with(|connection| {
                let pages: i64 = connection
                    .pragma_query_value(None, "page_count", |r| r.get(0))
                    .map_err(error)?;
                connection
                    .pragma_update(None, "max_page_count", pages)
                    .map_err(error)
            })
            .unwrap();
        let failure = repository
            .write(
                &note.id,
                1,
                None,
                "x".repeat(2 * 1024 * 1024),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap_err();
        assert!(failure.contains("full"), "{failure}");
        assert_eq!(repository.read(&note.id).unwrap().unwrap(), note);
    }
}
