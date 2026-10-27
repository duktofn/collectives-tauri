use rusqlite::Connection;
use std::fs;
use std::sync::Arc;
use tauri_app_lib::repositories::quick_notes::{
    DeleteQuickNoteResult, QuickNoteRepository, WriteQuickNoteResult,
};
fn store(dir: &tempfile::TempDir) -> QuickNoteRepository {
    QuickNoteRepository::open(dir.path().join("notes.sqlite")).unwrap()
}
fn write_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[test]
fn wal_restart_unicode_long_body_and_manual_title_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let repository = store(&dir);
    let body = "Tiếng Việt 🌱\r\n**literal**\r\n".repeat(100_000);
    let note = repository
        .create(Some("Tên riêng".into()), body.clone())
        .unwrap();
    assert_eq!(note.revision, 1);
    assert_eq!(repository.list().unwrap()[0].id, note.id);
    let connection = Connection::open(dir.path().join("notes.sqlite")).unwrap();
    let mode: String = connection
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(connection);
    drop(repository);
    let reopened = store(&dir);
    assert_eq!(reopened.read(&note.id).unwrap().unwrap(), note);
    assert_eq!(
        reopened.read(&note.id).unwrap().unwrap().content.as_bytes(),
        body.as_bytes()
    );
}
#[test]
fn cas_and_idempotent_lost_receipt_retry_never_roll_back() {
    let dir = tempfile::tempdir().unwrap();
    let repository = store(&dir);
    let note = repository.create(None, "before".into()).unwrap();
    let op = write_id();
    let saved = repository
        .write(&note.id, 1, None, "after".into(), &op)
        .unwrap();
    assert_eq!(
        repository
            .write(&note.id, 1, None, "after".into(), &op)
            .unwrap(),
        saved
    );
    assert!(repository
        .write(&note.id, 1, None, "different".into(), &op)
        .is_err());
    assert!(matches!(
        repository
            .write(&note.id, 1, None, "stale".into(), &write_id())
            .unwrap(),
        WriteQuickNoteResult::Stale { .. }
    ));
    let current = repository.read(&note.id).unwrap().unwrap();
    assert_eq!(current.revision, 2);
    assert_eq!(current.content, "after");
    let json = serde_json::to_value(saved).unwrap();
    assert_eq!(json["kind"], "saved");
    assert_eq!(json["note"]["writeId"], op);
}
#[test]
fn concurrent_connections_allow_one_revision_winner() {
    let dir = tempfile::tempdir().unwrap();
    let first = Arc::new(store(&dir));
    let second = Arc::new(store(&dir));
    let note = first.create(None, String::new()).unwrap();
    let workers: Vec<_> = [first.clone(), second]
        .into_iter()
        .map(|repository| {
            let id = note.id.clone();
            std::thread::spawn(move || {
                repository
                    .write(&id, 1, None, write_id(), &write_id())
                    .unwrap()
            })
        })
        .collect();
    let results: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, WriteQuickNoteResult::Saved { .. }))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, WriteQuickNoteResult::Stale { .. }))
            .count(),
        1
    );
}
#[test]
fn failed_transaction_preserves_old_revision_and_other_notes() {
    let dir = tempfile::tempdir().unwrap();
    let repository = store(&dir);
    let a = repository.create(None, "A".into()).unwrap();
    let b = repository.create(None, "B".into()).unwrap();
    Connection::open(dir.path().join("notes.sqlite")).unwrap().execute_batch("CREATE TRIGGER fail_update BEFORE UPDATE ON quick_notes BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;").unwrap();
    assert!(repository
        .write(&a.id, 1, None, "new".into(), &write_id())
        .is_err());
    assert_eq!(repository.read(&a.id).unwrap().unwrap(), a);
    assert_eq!(repository.read(&b.id).unwrap().unwrap(), b);
}
#[test]
fn delete_requires_confirmation_and_current_revision_and_recovery_cannot_recreate() {
    let dir = tempfile::tempdir().unwrap();
    let repository = store(&dir);
    let note = repository.create(None, "body".into()).unwrap();
    assert_eq!(
        repository.delete(&note.id, 1, false).unwrap(),
        DeleteQuickNoteResult::ConfirmationRequired
    );
    assert!(matches!(
        repository.delete(&note.id, 2, true).unwrap(),
        DeleteQuickNoteResult::Stale { .. }
    ));
    assert_eq!(
        repository.delete(&note.id, 1, true).unwrap(),
        DeleteQuickNoteResult::Deleted {
            id: note.id.clone()
        }
    );
    assert!(matches!(
        repository
            .write(&note.id, 1, None, "recovery".into(), &write_id())
            .unwrap(),
        WriteQuickNoteResult::NotFound { .. }
    ));
    assert!(repository.list().unwrap().is_empty());
}
#[test]
fn corrupt_or_future_database_preserves_original_bytes_and_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.sqlite");
    fs::write(&path, b"not a sqlite database").unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(QuickNoteRepository::open(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let path = dir.path().join("future.sqlite");
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(QuickNoteRepository::open(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let settings = dir.path().join("settings.json");
    fs::write(&settings, "preserved settings").unwrap();
    let repository = store(&dir);
    repository.create(None, "note".into()).unwrap();
    assert_eq!(fs::read_to_string(settings).unwrap(), "preserved settings");
}
#[test]
fn crash_writer_child() {
    let Some(path) = std::env::var_os("COLLECTIVES_QUICK_NOTES_CRASH_DB") else {
        return;
    };
    let repository = QuickNoteRepository::open(path).unwrap();
    repository
        .create(
            Some("crash".into()),
            "committed before process termination 🌱".into(),
        )
        .unwrap();
    std::process::exit(42);
}
#[test]
fn committed_wal_survives_process_exit_without_connection_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crash.sqlite");
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash_writer_child", "--nocapture"])
        .env("COLLECTIVES_QUICK_NOTES_CRASH_DB", &path)
        .status()
        .unwrap();
    assert_eq!(result.code(), Some(42));
    let repository = QuickNoteRepository::open(path).unwrap();
    let notes = repository.list().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        repository.read(&notes[0].id).unwrap().unwrap().content,
        "committed before process termination 🌱"
    );
}

#[test]
fn malformed_or_unrecognized_schema_is_rejected_before_journal_changes() {
    let directory = tempfile::tempdir().unwrap();
    for (name, ddl) in [
        (
            "incomplete.sqlite",
            "CREATE TABLE quick_notes(id TEXT); PRAGMA user_version=1;",
        ),
        (
            "foreign.sqlite",
            "CREATE TABLE unrelated(value TEXT); INSERT INTO unrelated VALUES ('preserved');",
        ),
    ] {
        let path = directory.path().join(name);
        Connection::open(&path).unwrap().execute_batch(ddl).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(QuickNoteRepository::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn summaries_derive_titles_and_preserve_manual_override_after_body_edits() {
    let directory = tempfile::tempdir().unwrap();
    let repository = store(&directory);
    let note = repository
        .create(None, "\r\n \r\nTiếng Việt 🌱\r\nBody".into())
        .unwrap();
    assert_eq!(repository.list().unwrap()[0].display_title, "Tiếng Việt 🌱");
    repository
        .write(
            &note.id,
            1,
            Some("Manual".into()),
            "Different first line".into(),
            &write_id(),
        )
        .unwrap();
    let summary = &repository.list().unwrap()[0];
    assert_eq!(summary.display_title, "Manual");
    let json = serde_json::to_value(summary).unwrap();
    assert_eq!(json["displayTitle"], "Manual");
    assert!(json.get("content").is_none());
    assert_eq!(
        tauri_app_lib::repositories::quick_notes::display_title(None, " \n\n"),
        "Untitled"
    );
}
