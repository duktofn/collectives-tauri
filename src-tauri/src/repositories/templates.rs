use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
#[cfg(feature = "tauri-runtime")]
use tauri::Manager;

const TEMPLATE_SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomTemplate {
    pub id: String,
    pub name: String,
    pub content: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CreateTemplateResult {
    Created { template: CustomTemplate },
    Conflict { existing: CustomTemplate },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum WriteTemplateResult {
    Updated { template: CustomTemplate },
    Stale { current: CustomTemplate },
    NotFound { id: String },
    ConfirmationRequired,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RenameTemplateResult {
    Renamed {
        template: CustomTemplate,
    },
    Conflict {
        source: CustomTemplate,
        target: CustomTemplate,
    },
    Stale {
        current: CustomTemplate,
    },
    NotFound {
        id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReplaceTemplateResult {
    Replaced { template: CustomTemplate },
    ConfirmationRequired,
    StaleSource { current: CustomTemplate },
    StaleTarget { current: CustomTemplate },
    SourceNotFound { id: String },
    TargetNotFound { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeleteTemplateResult {
    Deleted { id: String },
    ConfirmationRequired,
    Stale { current: CustomTemplate },
    NotFound { id: String },
}

pub struct TemplateRepository {
    connection: Mutex<Connection>,
}

impl TemplateRepository {
    pub fn from_paths(paths: &crate::platform_paths::AppPaths) -> Result<Self, String> {
        Self::open(paths.templates_db_path())
    }

    #[cfg(feature = "tauri-runtime")]
    pub fn from_app(app: &tauri::AppHandle) -> Result<Self, String> {
        let app_data = app
            .path()
            .app_data_dir()
            .map_err(|error| format!("templates_storage_unavailable: {error}"))?;
        Self::open(app_data.join("custom-templates.sqlite"))
    }

    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "templates_storage_unavailable: could not create app data directory: {error}"
                )
            })?;
        }
        let mut connection = Connection::open(&path).map_err(|error| {
            format!(
                "templates_storage_unavailable: could not open {}: {error}",
                path.display()
            )
        })?;
        initialize_connection(&mut connection, &path)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn in_memory() -> Result<Self, String> {
        let mut connection = Connection::open_in_memory()
            .map_err(|error| format!("templates_storage_unavailable: {error}"))?;
        initialize_connection(&mut connection, Path::new(":memory:"))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn list(&self) -> Result<Vec<CustomTemplate>, String> {
        let connection = self.lock_connection()?;
        let mut statement = connection
            .prepare(
                "SELECT id, name, content, revision
                 FROM custom_templates
                 ORDER BY normalized_name, name, id",
            )
            .map_err(storage_error)?;
        let rows = statement
            .query_map([], read_template)
            .map_err(storage_error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
    }

    pub fn create(&self, name: String, content: String) -> Result<CreateTemplateResult, String> {
        validate_name(&name)?;
        let normalized_name = normalize_name(&name);
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        if let Some(existing) = find_by_normalized_name(&transaction, &normalized_name)? {
            return Ok(CreateTemplateResult::Conflict { existing });
        }

        let template = CustomTemplate {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            content,
            revision: 1,
        };
        insert_template(&transaction, &template, &normalized_name)?;
        transaction.commit().map_err(storage_error)?;
        Ok(CreateTemplateResult::Created { template })
    }

    pub fn update(
        &self,
        id: &str,
        expected_revision: u64,
        content: String,
    ) -> Result<WriteTemplateResult, String> {
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        let Some(current) = find_by_id(&transaction, id)? else {
            return Ok(WriteTemplateResult::NotFound { id: id.to_string() });
        };
        if current.revision != expected_revision {
            return Ok(WriteTemplateResult::Stale { current });
        }
        let template = CustomTemplate {
            id: current.id,
            content,
            revision: next_revision(current.revision)?,
            ..current
        };
        write_template(&transaction, &template, &normalize_name(&template.name))?;
        transaction.commit().map_err(storage_error)?;
        Ok(WriteTemplateResult::Updated { template })
    }

    /// Applies a user-confirmed overwrite to the existing target identity.
    pub fn overwrite(
        &self,
        target_id: &str,
        expected_revision: u64,
        content: String,
        confirmed: bool,
    ) -> Result<WriteTemplateResult, String> {
        if !confirmed {
            return Ok(WriteTemplateResult::ConfirmationRequired);
        }
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        let Some(current) = find_by_id(&transaction, target_id)? else {
            return Ok(WriteTemplateResult::NotFound {
                id: target_id.to_string(),
            });
        };
        if current.revision != expected_revision {
            return Ok(WriteTemplateResult::Stale { current });
        }
        let template = CustomTemplate {
            revision: next_revision(current.revision)?,
            content,
            ..current
        };
        let normalized_name = normalize_name(&template.name);
        write_template(&transaction, &template, &normalized_name)?;
        transaction.commit().map_err(storage_error)?;
        Ok(WriteTemplateResult::Updated { template })
    }

    pub fn rename(
        &self,
        id: &str,
        expected_revision: u64,
        new_name: String,
    ) -> Result<RenameTemplateResult, String> {
        validate_name(&new_name)?;
        let normalized_name = normalize_name(&new_name);
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        let Some(current) = find_by_id(&transaction, id)? else {
            return Ok(RenameTemplateResult::NotFound { id: id.to_string() });
        };
        if current.revision != expected_revision {
            return Ok(RenameTemplateResult::Stale { current });
        }
        if let Some(target) = find_by_normalized_name(&transaction, &normalized_name)? {
            if target.id != id {
                return Ok(RenameTemplateResult::Conflict {
                    source: current,
                    target,
                });
            }
        }

        let template = CustomTemplate {
            name: new_name,
            revision: next_revision(current.revision)?,
            ..current
        };
        write_template(&transaction, &template, &normalized_name)?;
        transaction.commit().map_err(storage_error)?;
        Ok(RenameTemplateResult::Renamed { template })
    }

    /// Atomically replaces the confirmed target with source content and removes source.
    pub fn replace_from_rename(
        &self,
        source_id: &str,
        expected_source_revision: u64,
        target_id: &str,
        expected_target_revision: u64,
        confirmed_name: &str,
        confirmed: bool,
    ) -> Result<ReplaceTemplateResult, String> {
        if !confirmed {
            return Ok(ReplaceTemplateResult::ConfirmationRequired);
        }
        if source_id == target_id {
            return Err("templates_invalid_replace: source and target must differ".into());
        }
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        let Some(source) = find_by_id(&transaction, source_id)? else {
            return Ok(ReplaceTemplateResult::SourceNotFound {
                id: source_id.to_string(),
            });
        };
        let Some(target) = find_by_id(&transaction, target_id)? else {
            return Ok(ReplaceTemplateResult::TargetNotFound {
                id: target_id.to_string(),
            });
        };
        if source.revision != expected_source_revision {
            return Ok(ReplaceTemplateResult::StaleSource { current: source });
        }
        if target.revision != expected_target_revision {
            return Ok(ReplaceTemplateResult::StaleTarget { current: target });
        }
        validate_name(confirmed_name)?;
        if normalize_name(confirmed_name) != normalize_name(&target.name) {
            return Err(
                "templates_invalid_replace: source and target names do not conflict".into(),
            );
        }

        let replaced = CustomTemplate {
            content: source.content,
            revision: next_revision(target.revision)?,
            ..target
        };
        write_template(&transaction, &replaced, &normalize_name(&replaced.name))?;
        let deleted = transaction
            .execute(
                "DELETE FROM custom_templates WHERE id = ?1 AND revision = ?2",
                params![source_id, revision_to_sql(expected_source_revision)?],
            )
            .map_err(storage_error)?;
        if deleted != 1 {
            return Err("templates_stale_source: source changed during replacement".into());
        }
        transaction.commit().map_err(storage_error)?;
        Ok(ReplaceTemplateResult::Replaced { template: replaced })
    }

    pub fn delete(
        &self,
        id: &str,
        expected_revision: u64,
        confirmed: bool,
    ) -> Result<DeleteTemplateResult, String> {
        if !confirmed {
            return Ok(DeleteTemplateResult::ConfirmationRequired);
        }
        let mut connection = self.lock_connection()?;
        let transaction = begin_write(&mut connection)?;
        let Some(current) = find_by_id(&transaction, id)? else {
            return Ok(DeleteTemplateResult::NotFound { id: id.to_string() });
        };
        if current.revision != expected_revision {
            return Ok(DeleteTemplateResult::Stale { current });
        }
        let deleted = transaction
            .execute(
                "DELETE FROM custom_templates WHERE id = ?1 AND revision = ?2",
                params![id, revision_to_sql(expected_revision)?],
            )
            .map_err(storage_error)?;
        if deleted != 1 {
            return Err("templates_stale_delete: template changed before deletion".into());
        }
        transaction.commit().map_err(storage_error)?;
        Ok(DeleteTemplateResult::Deleted { id: id.to_string() })
    }

    fn lock_connection(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.connection
            .lock()
            .map_err(|_| "templates_storage_unavailable: repository lock is poisoned".to_string())
    }
}

fn initialize_connection(connection: &mut Connection, path: &Path) -> Result<(), String> {
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(storage_error)?;
    connection
        .pragma_update(None, "foreign_keys", "ON")
        .map_err(storage_error)?;

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Exclusive)
        .map_err(|error| {
            format!(
                "templates_storage_invalid: could not start migration for {}: {error}",
                path.display()
            )
        })?;
    let version: i64 = transaction
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(storage_error)?;
    match version {
        0 => {
            transaction
                .execute_batch(
                    "CREATE TABLE custom_templates (
                        id TEXT PRIMARY KEY NOT NULL,
                        name TEXT NOT NULL,
                        normalized_name TEXT NOT NULL UNIQUE,
                        content TEXT NOT NULL,
                        revision INTEGER NOT NULL CHECK (revision > 0)
                    );
                    PRAGMA user_version = 1;",
                )
                .map_err(storage_error)?;
        }
        TEMPLATE_SCHEMA_VERSION => {
            let _schema = transaction
                .prepare(
                    "SELECT id, name, normalized_name, content, revision
                     FROM custom_templates LIMIT 0",
                )
                .map_err(|error| {
                    format!("templates_storage_invalid: schema v1 is incomplete: {error}")
                })?;
        }
        unsupported => {
            return Err(format!(
                "templates_future_version: database schema {unsupported} is newer than supported schema {TEMPLATE_SCHEMA_VERSION}"
            ));
        }
    }
    transaction.commit().map_err(storage_error)?;

    let check: String = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| {
            format!("templates_storage_invalid: database integrity check failed: {error}")
        })?;
    if check != "ok" {
        return Err(format!(
            "templates_storage_invalid: database integrity check failed: {check}"
        ));
    }
    Ok(())
}

fn begin_write(connection: &mut Connection) -> Result<rusqlite::Transaction<'_>, String> {
    connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage_error)
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("templates_invalid_name: name must not be empty".into());
    }
    if name.chars().any(char::is_control) {
        return Err("templates_invalid_name: name must not contain control characters".into());
    }
    Ok(())
}

fn normalize_name(name: &str) -> String {
    name.to_lowercase()
}

fn next_revision(revision: u64) -> Result<u64, String> {
    revision
        .checked_add(1)
        .ok_or_else(|| "templates_revision_overflow: template revision is exhausted".into())
}

fn revision_to_sql(revision: u64) -> Result<i64, String> {
    i64::try_from(revision)
        .map_err(|_| "templates_revision_overflow: revision exceeds SQLite integer range".into())
}

fn insert_template(
    transaction: &Transaction<'_>,
    template: &CustomTemplate,
    normalized_name: &str,
) -> Result<(), String> {
    transaction
        .execute(
            "INSERT INTO custom_templates (id, name, normalized_name, content, revision)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                template.id,
                template.name,
                normalized_name,
                template.content,
                revision_to_sql(template.revision)?
            ],
        )
        .map_err(storage_error)?;
    Ok(())
}

fn write_template(
    transaction: &Transaction<'_>,
    template: &CustomTemplate,
    normalized_name: &str,
) -> Result<(), String> {
    let changed = transaction
        .execute(
            "UPDATE custom_templates
             SET name = ?2, normalized_name = ?3, content = ?4, revision = ?5
             WHERE id = ?1",
            params![
                template.id,
                template.name,
                normalized_name,
                template.content,
                revision_to_sql(template.revision)?
            ],
        )
        .map_err(storage_error)?;
    if changed != 1 {
        return Err("templates_not_found: template disappeared during update".into());
    }
    Ok(())
}

fn find_by_id(connection: &Connection, id: &str) -> Result<Option<CustomTemplate>, String> {
    connection
        .query_row(
            "SELECT id, name, content, revision FROM custom_templates WHERE id = ?1",
            params![id],
            read_template,
        )
        .optional()
        .map_err(storage_error)
}

fn find_by_normalized_name(
    connection: &Connection,
    normalized_name: &str,
) -> Result<Option<CustomTemplate>, String> {
    connection
        .query_row(
            "SELECT id, name, content, revision FROM custom_templates WHERE normalized_name = ?1",
            params![normalized_name],
            read_template,
        )
        .optional()
        .map_err(storage_error)
}

fn read_template(row: &Row<'_>) -> rusqlite::Result<CustomTemplate> {
    let revision: i64 = row.get(3)?;
    let revision = u64::try_from(revision).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Integer,
            Box::new(error),
        )
    })?;
    Ok(CustomTemplate {
        id: row.get(0)?,
        name: row.get(1)?,
        content: row.get(2)?,
        revision,
    })
}

fn storage_error(error: rusqlite::Error) -> String {
    format!("templates_storage_error: {error}")
}
