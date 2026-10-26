use crate::application::services::AppServices;
use crate::repositories::quick_notes::{
    DeleteQuickNoteResult, QuickNote, QuickNoteRepository, QuickNoteSummary, WriteQuickNoteResult,
};
use std::sync::Arc;
use tauri::State;

async fn run<T: Send + 'static>(
    repository: Arc<QuickNoteRepository>,
    action: impl FnOnce(Arc<QuickNoteRepository>) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || action(repository))
        .await
        .map_err(|error| format!("quick_notes_worker_error: {error}"))?
}
#[tauri::command]
pub async fn list_quick_notes(
    state: State<'_, AppServices>,
) -> Result<Vec<QuickNoteSummary>, String> {
    run(state.quick_notes.clone(), |repository| repository.list()).await
}
#[tauri::command]
pub async fn read_quick_note(
    state: State<'_, AppServices>,
    id: String,
) -> Result<Option<QuickNote>, String> {
    run(state.quick_notes.clone(), move |repository| {
        repository.read(&id)
    })
    .await
}
#[tauri::command]
pub async fn create_quick_note(
    state: State<'_, AppServices>,
    title: Option<String>,
    content: String,
) -> Result<QuickNote, String> {
    run(state.quick_notes.clone(), move |repository| {
        repository.create(title, content)
    })
    .await
}
#[tauri::command]
pub async fn write_quick_note(
    state: State<'_, AppServices>,
    id: String,
    expected_revision: u64,
    title: Option<String>,
    content: String,
    write_id: String,
) -> Result<WriteQuickNoteResult, String> {
    run(state.quick_notes.clone(), move |repository| {
        repository.write(&id, expected_revision, title, content, &write_id)
    })
    .await
}
#[tauri::command]
pub async fn delete_quick_note(
    state: State<'_, AppServices>,
    id: String,
    expected_revision: u64,
    confirmed: bool,
) -> Result<DeleteQuickNoteResult, String> {
    run(state.quick_notes.clone(), move |repository| {
        repository.delete(&id, expected_revision, confirmed)
    })
    .await
}
