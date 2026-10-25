use rusqlite::Connection;
use std::fs;
use std::sync::Arc;
use tauri_app_lib::repositories::templates::{
    CreateTemplateResult, DeleteTemplateResult, RenameTemplateResult, ReplaceTemplateResult,
    TemplateRepository, WriteTemplateResult,
};

fn repository(directory: &tempfile::TempDir) -> TemplateRepository {
    TemplateRepository::open(directory.path().join("custom-templates.sqlite")).unwrap()
}

fn created(result: CreateTemplateResult) -> tauri_app_lib::repositories::templates::CustomTemplate {
    match result {
        CreateTemplateResult::Created { template } => template,
        other => panic!("expected template creation, got {other:?}"),
    }
}

#[test]
fn creates_global_templates_with_stable_ids_and_exact_multiline_source() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let source = "# Meeting\r\n\r\n- **Owner**: [[Name]]\r\n```rust\r\nfn main() {}\r\n```";

    let first = created(store.create("Meeting Notes".into(), source.into()).unwrap());
    assert_eq!(first.revision, 1);
    assert_eq!(first.content.as_bytes(), source.as_bytes());
    assert_eq!(store.list().unwrap(), vec![first.clone()]);

    drop(store);
    let reopened = repository(&directory);
    assert_eq!(reopened.list().unwrap(), vec![first]);
}

#[test]
fn detects_case_insensitive_unicode_name_conflicts_without_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let original = created(store.create("Ångström".into(), "first".into()).unwrap());

    let result = store
        .create("ångström".into(), "replacement".into())
        .unwrap();
    assert_eq!(
        result,
        CreateTemplateResult::Conflict {
            existing: original.clone()
        }
    );
    assert_eq!(store.list().unwrap(), vec![original]);
    assert!(store.create("\n \t".into(), "x".into()).is_err());
    assert!(store.create("bad\nname".into(), "x".into()).is_err());
}

#[test]
fn typed_results_use_the_ipc_camel_case_discriminants_and_fields() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let template = created(store.create("Meeting".into(), "body".into()).unwrap());
    let conflict = store.create("meeting".into(), "new body".into()).unwrap();
    let value = serde_json::to_value(conflict).unwrap();
    assert_eq!(value["kind"], "conflict");
    assert_eq!(value["existing"]["id"], template.id);
    assert_eq!(value["existing"]["revision"], 1);

    let confirmation = serde_json::to_value(DeleteTemplateResult::ConfirmationRequired).unwrap();
    assert_eq!(confirmation["kind"], "confirmationRequired");
}

#[test]
fn edits_are_revision_checked_and_preserve_the_template_name() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let first = created(store.create("First".into(), "one".into()).unwrap());

    let updated = match store
        .update(&first.id, first.revision, "edited content".into())
        .unwrap()
    {
        WriteTemplateResult::Updated { template } => template,
        other => panic!("expected update, got {other:?}"),
    };
    assert_eq!(updated.name, first.name);
    assert_eq!(updated.revision, first.revision + 1);
    assert_eq!(updated.content, "edited content");

    assert_eq!(
        store
            .update(&first.id, first.revision, "stale content".into())
            .unwrap(),
        WriteTemplateResult::Stale {
            current: updated.clone()
        }
    );
    assert_eq!(store.list().unwrap(), vec![updated]);
}
#[test]
fn confirmed_overwrite_keeps_target_identity_and_rejects_stale_confirmation() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let target = created(store.create("Meeting".into(), "old".into()).unwrap());
    assert!(matches!(
        store.create("meeting".into(), "new".into()).unwrap(),
        CreateTemplateResult::Conflict { .. }
    ));
    assert_eq!(
        store
            .overwrite(&target.id, target.revision, "unconfirmed".into(), false)
            .unwrap(),
        WriteTemplateResult::ConfirmationRequired
    );
    assert_eq!(store.list().unwrap(), vec![target.clone()]);

    let overwritten = match store
        .overwrite(&target.id, target.revision, "new\r\nsource".into(), true)
        .unwrap()
    {
        WriteTemplateResult::Updated { template } => template,
        other => panic!("expected overwrite, got {other:?}"),
    };
    assert_eq!(overwritten.id, target.id);
    assert_eq!(overwritten.name, "Meeting");
    assert_eq!(overwritten.revision, target.revision + 1);
    assert_eq!(overwritten.content.as_bytes(), b"new\r\nsource");
    assert_eq!(store.list().unwrap(), vec![overwritten.clone()]);

    assert_eq!(
        store
            .overwrite(
                &target.id,
                target.revision,
                "stale replacement".into(),
                true
            )
            .unwrap(),
        WriteTemplateResult::Stale {
            current: overwritten.clone()
        }
    );
    assert_eq!(store.list().unwrap(), vec![overwritten]);
}

#[test]
fn rename_collision_cancel_preserves_both_and_confirm_replaces_atomically() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let source = created(store.create("Draft".into(), "source body".into()).unwrap());
    let target = created(store.create("Final".into(), "target body".into()).unwrap());

    let collision = store
        .rename(&source.id, source.revision, "fINAL".into())
        .unwrap();
    assert_eq!(
        collision,
        RenameTemplateResult::Conflict {
            source: source.clone(),
            target: target.clone()
        }
    );
    // Cancellation means the confirmation endpoint is never called.
    assert_eq!(store.list().unwrap(), vec![source.clone(), target.clone()]);
    assert_eq!(
        store
            .replace_from_rename(
                &source.id,
                source.revision,
                &target.id,
                target.revision,
                "Final",
                false
            )
            .unwrap(),
        ReplaceTemplateResult::ConfirmationRequired
    );
    assert_eq!(store.list().unwrap(), vec![source.clone(), target.clone()]);

    let replaced = match store
        .replace_from_rename(
            &source.id,
            source.revision,
            &target.id,
            target.revision,
            "fINAL",
            true,
        )
        .unwrap()
    {
        ReplaceTemplateResult::Replaced { template } => template,
        other => panic!("expected atomic rename replacement, got {other:?}"),
    };
    assert_eq!(replaced.id, target.id);
    assert_eq!(replaced.name, "Final");
    assert_eq!(replaced.content, "source body");
    assert_eq!(replaced.revision, target.revision + 1);
    assert_eq!(store.list().unwrap(), vec![replaced]);
}

#[test]
fn rename_collision_rejects_stale_source_or_target_without_partial_changes() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let source = created(store.create("Draft".into(), "source".into()).unwrap());
    let target = created(store.create("Final".into(), "target".into()).unwrap());

    let changed_source = match store
        .update(&source.id, source.revision, "new source".into())
        .unwrap()
    {
        WriteTemplateResult::Updated { template } => template,
        other => panic!("expected source update, got {other:?}"),
    };
    assert_eq!(
        store
            .replace_from_rename(
                &source.id,
                source.revision,
                &target.id,
                target.revision,
                "Final",
                true
            )
            .unwrap(),
        ReplaceTemplateResult::StaleSource {
            current: changed_source.clone()
        }
    );
    assert_eq!(
        store.list().unwrap(),
        vec![changed_source.clone(), target.clone()]
    );

    let changed_target = match store
        .overwrite(&target.id, target.revision, "new target".into(), true)
        .unwrap()
    {
        WriteTemplateResult::Updated { template } => template,
        other => panic!("expected target update, got {other:?}"),
    };
    assert_eq!(
        store
            .replace_from_rename(
                &source.id,
                changed_source.revision,
                &target.id,
                target.revision,
                "Final",
                true
            )
            .unwrap(),
        ReplaceTemplateResult::StaleTarget {
            current: changed_target.clone()
        }
    );
    assert_eq!(store.list().unwrap(), vec![changed_source, changed_target]);
}

#[test]
fn failed_rename_replacement_rolls_back_the_target_write() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("custom-templates.sqlite");
    let store = TemplateRepository::open(&path).unwrap();
    let source = created(store.create("Draft".into(), "source body".into()).unwrap());
    let target = created(store.create("Final".into(), "target body".into()).unwrap());
    let trigger = format!(
        "CREATE TRIGGER reject_source_delete BEFORE DELETE ON custom_templates
         WHEN OLD.id = '{}' BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END;",
        source.id
    );
    Connection::open(&path)
        .unwrap()
        .execute_batch(&trigger)
        .unwrap();

    assert!(store
        .replace_from_rename(
            &source.id,
            source.revision,
            &target.id,
            target.revision,
            "Final",
            true
        )
        .is_err());
    assert_eq!(store.list().unwrap(), vec![source, target]);
}

#[test]
fn renames_a_template_without_a_collision_and_advances_its_revision() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let template = created(store.create("Draft".into(), "source".into()).unwrap());

    let renamed = match store
        .rename(&template.id, template.revision, "Final".into())
        .unwrap()
    {
        RenameTemplateResult::Renamed { template } => template,
        other => panic!("expected rename, got {other:?}"),
    };
    assert_eq!(renamed.id, template.id);
    assert_eq!(renamed.name, "Final");
    assert_eq!(renamed.content, template.content);
    assert_eq!(renamed.revision, template.revision + 1);
    assert_eq!(store.list().unwrap(), vec![renamed]);
}

#[test]
fn delete_is_permanent_and_revision_checked() {
    let directory = tempfile::tempdir().unwrap();
    let store = repository(&directory);
    let template = created(store.create("Delete me".into(), "source".into()).unwrap());
    let updated = match store
        .update(&template.id, template.revision, "latest".into())
        .unwrap()
    {
        WriteTemplateResult::Updated { template } => template,
        other => panic!("expected update, got {other:?}"),
    };

    assert_eq!(
        store
            .delete(&template.id, template.revision, false)
            .unwrap(),
        DeleteTemplateResult::ConfirmationRequired
    );
    assert_eq!(store.list().unwrap(), vec![updated.clone()]);
    assert_eq!(
        store.delete(&template.id, template.revision, true).unwrap(),
        DeleteTemplateResult::Stale {
            current: updated.clone()
        }
    );
    assert_eq!(store.list().unwrap(), vec![updated.clone()]);
    assert_eq!(
        store.delete(&updated.id, updated.revision, true).unwrap(),
        DeleteTemplateResult::Deleted {
            id: updated.id.clone()
        }
    );
    assert!(store.list().unwrap().is_empty());
    assert_eq!(
        store.delete(&updated.id, updated.revision, true).unwrap(),
        DeleteTemplateResult::NotFound { id: updated.id }
    );
}

#[test]
fn migrates_empty_schema_without_touching_existing_settings() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("custom-templates.sqlite");
    let settings = directory.path().join("settings.json");
    let settings_bytes = br#"{"schemaVersion":1,"theme":"preserved"}"#;
    fs::write(&settings, settings_bytes).unwrap();
    Connection::open(&database)
        .unwrap()
        .pragma_update(None, "user_version", 0)
        .unwrap();

    let store = TemplateRepository::open(&database).unwrap();
    assert!(store.list().unwrap().is_empty());
    assert_eq!(
        created(store.create("Migrated".into(), "body".into()).unwrap()).revision,
        1
    );
    let version: i64 = Connection::open(&database)
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
    assert_eq!(fs::read(settings).unwrap(), settings_bytes);
}

#[test]
fn refuses_future_or_corrupt_databases_without_rewriting_them() {
    let directory = tempfile::tempdir().unwrap();
    let future_path = directory.path().join("future.sqlite");
    Connection::open(&future_path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let future_bytes = fs::read(&future_path).unwrap();
    assert!(TemplateRepository::open(&future_path).is_err());
    assert_eq!(fs::read(&future_path).unwrap(), future_bytes);

    let corrupt_path = directory.path().join("corrupt.sqlite");
    let corrupt_bytes = b"preserve these unreadable template bytes";
    fs::write(&corrupt_path, corrupt_bytes).unwrap();
    assert!(TemplateRepository::open(&corrupt_path).is_err());
    assert_eq!(fs::read(&corrupt_path).unwrap(), corrupt_bytes);
}

#[test]
fn concurrent_updates_with_same_revision_allow_only_one_writer() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("custom-templates.sqlite");
    let first_store = Arc::new(TemplateRepository::open(&path).unwrap());
    let template = created(
        first_store
            .create("Concurrent".into(), "initial".into())
            .unwrap(),
    );
    let second_store = Arc::new(TemplateRepository::open(&path).unwrap());

    let first = {
        let store = first_store.clone();
        let id = template.id.clone();
        let revision = template.revision;
        std::thread::spawn(move || store.update(&id, revision, "writer one".into()))
    };
    let second = {
        let store = second_store.clone();
        let id = template.id.clone();
        let revision = template.revision;
        std::thread::spawn(move || store.update(&id, revision, "writer two".into()))
    };

    let results = [
        first.join().unwrap().unwrap(),
        second.join().unwrap().unwrap(),
    ];
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, WriteTemplateResult::Updated { .. }))
            .count(),
        1
    );
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, WriteTemplateResult::Stale { .. }))
            .count(),
        1
    );
    assert_eq!(first_store.list().unwrap().len(), 1);
}
