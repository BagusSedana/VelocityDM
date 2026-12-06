use crate::windows;
use std::collections::BTreeMap;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use velocity_core::engine::Engine;
use velocity_core::models::{
    AddTaskOptions, AppSettings, Category, ChecksumAlgorithm, RemoteFile, Task,
};

pub type EngineState = Arc<Engine>;

#[tauri::command]
pub async fn probe_url(
    engine: State<'_, EngineState>,
    url: String,
    headers: Option<BTreeMap<String, String>>,
) -> Result<RemoteFile, String> {
    engine
        .probe_url(&url, headers.unwrap_or_default())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_task(
    engine: State<'_, EngineState>,
    options: AddTaskOptions,
) -> Result<Task, String> {
    engine.add_task(options).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_tasks(engine: State<'_, EngineState>) -> Result<Vec<Task>, String> {
    engine.list_tasks().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_task(engine: State<'_, EngineState>, id: String) -> Result<Option<Task>, String> {
    engine.get_task(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_categories(engine: State<'_, EngineState>) -> Result<Vec<Category>, String> {
    engine.list_categories().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resolve_category_folder(
    engine: State<'_, EngineState>,
    category_id: String,
) -> Result<String, String> {
    engine
        .resolve_category_folder(&category_id)
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_recent_folders(
    engine: State<'_, EngineState>,
    limit: Option<usize>,
) -> Result<Vec<String>, String> {
    engine
        .list_recent_folders(limit.unwrap_or(8))
        .map(|list| {
            list.into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn start_task(engine: State<'_, EngineState>, id: String) -> Result<(), String> {
    engine.start_task(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pause_task(engine: State<'_, EngineState>, id: String) -> Result<(), String> {
    engine.pause_task(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pause_all(engine: State<'_, EngineState>) -> Result<(), String> {
    engine.pause_all().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn remove_task(
    engine: State<'_, EngineState>,
    id: String,
    delete_files: bool,
) -> Result<(), String> {
    engine
        .remove_task(&id, delete_files)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn verify_checksum(
    engine: State<'_, EngineState>,
    id: String,
    algorithm: ChecksumAlgorithm,
) -> Result<String, String> {
    engine
        .verify_checksum(&id, algorithm)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn relink_task(
    engine: State<'_, EngineState>,
    id: String,
    new_url: String,
    headers: Option<BTreeMap<String, String>>,
) -> Result<Task, String> {
    engine
        .relink_task(&id, &new_url, headers.unwrap_or_default())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(engine: State<'_, EngineState>) -> Result<AppSettings, String> {
    engine.get_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_settings(
    engine: State<'_, EngineState>,
    settings: AppSettings,
) -> Result<(), String> {
    engine.save_settings(settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_file(
    app: AppHandle,
    engine: State<'_, EngineState>,
    id: String,
) -> Result<(), String> {
    let task = engine
        .get_task(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Task {id} not found"))?;
    let path = task.target_path();
    app.opener()
        .open_path(path.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_in_explorer(
    app: AppHandle,
    engine: State<'_, EngineState>,
    id: String,
) -> Result<(), String> {
    let task = engine
        .get_task(&id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("Task {id} not found"))?;
    let path = task.target_path();
    if path.exists() {
        app.opener()
            .reveal_item_in_dir(&path)
            .map_err(|e| e.to_string())
    } else {
        app.opener()
            .open_path(task.output_folder.to_string_lossy().as_ref(), None::<&str>)
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn open_file_info_window(app: AppHandle, initial_url: Option<String>) -> Result<(), String> {
    windows::open_file_info(&app, initial_url.as_deref())
}

#[tauri::command]
pub fn open_progress_window(app: AppHandle, task_id: String) -> Result<(), String> {
    windows::open_progress(&app, &task_id)
}
