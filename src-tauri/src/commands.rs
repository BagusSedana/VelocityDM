use crate::windows;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::Semaphore;
use velocity_core::engine::Engine;
use velocity_core::models::{
    AddTaskOptions, AppSettings, Category, ChecksumAlgorithm, DownloadQueue, RemoteFile,
    SecurityReport, Task, ToolchainStatus,
};

pub type EngineState = Arc<Engine>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatusDto {
    pub listening_port: Option<u16>,
    pub connected_clients: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchFailureDto {
    pub url: String,
    pub error: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResultDto {
    pub created: Vec<Task>,
    pub failed: Vec<BatchFailureDto>,
}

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
pub async fn add_batch_tasks(
    engine: State<'_, EngineState>,
    urls: Vec<String>,
    output_folder: Option<String>,
    category_id: Option<String>,
    queue_id: Option<String>,
    connections: Option<u8>,
    start_immediately: bool,
) -> Result<BatchResultDto, String> {
    let clean_urls: Vec<String> = urls
        .into_iter()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .collect();
    let folder = output_folder
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);

    // Bound concurrent probing/creation to 6 workers so large batch lists do not stall sequentially
    let sem = Arc::new(Semaphore::new(6));
    let mut handles = Vec::with_capacity(clean_urls.len());
    for url in clean_urls {
        let eng = Arc::clone(engine.inner());
        let sem = Arc::clone(&sem);
        let folder = folder.clone();
        let category_id = category_id.clone();
        let queue_id = queue_id.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await;
            let opts = AddTaskOptions {
                url: url.clone(),
                referer_url: None,
                filename: None,
                output_folder: folder,
                category_id,
                queue_id,
                media_format: None,
                connections,
                speed_limit_bps: None,
                headers: BTreeMap::new(),
                description: "Batch download".to_string(),
                conflict_policy: None,
                start_immediately,
                probed: None,
            };
            match eng.add_task(opts).await {
                Ok(task) => Ok(task),
                Err(e) => Err(BatchFailureDto {
                    url,
                    error: e.to_string(),
                }),
            }
        }));
    }

    let mut created = Vec::new();
    let mut failed = Vec::new();
    for h in handles {
        match h.await {
            Ok(Ok(task)) => created.push(task),
            Ok(Err(fail)) => failed.push(fail),
            Err(je) => failed.push(BatchFailureDto {
                url: String::new(),
                error: je.to_string(),
            }),
        }
    }
    Ok(BatchResultDto { created, failed })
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
pub fn upsert_category(
    engine: State<'_, EngineState>,
    category: Category,
) -> Result<(), String> {
    engine
        .upsert_category(category)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_queues(engine: State<'_, EngineState>) -> Result<Vec<DownloadQueue>, String> {
    engine.list_queues().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_queue(engine: State<'_, EngineState>, queue: DownloadQueue) -> Result<(), String> {
    engine.upsert_queue(queue).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_queue(engine: State<'_, EngineState>, id: String) -> Result<(), String> {
    engine.delete_queue(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn start_queue(engine: State<'_, EngineState>, id: String) -> Result<(), String> {
    engine.start_queue(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_queue(engine: State<'_, EngineState>, id: String) -> Result<(), String> {
    engine.stop_queue(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_task_queue(
    engine: State<'_, EngineState>,
    id: String,
    queue_id: Option<String>,
) -> Result<Task, String> {
    engine
        .set_task_queue(&id, queue_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_task_speed_limit(
    engine: State<'_, EngineState>,
    id: String,
    limit_bps: u64,
) -> Result<Task, String> {
    engine
        .set_task_speed_limit(&id, limit_bps)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_global_speed_limit(
    engine: State<'_, EngineState>,
    limit_bps: u64,
) -> Result<(), String> {
    engine
        .set_global_speed_limit(limit_bps)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_bridge_status(engine: State<'_, EngineState>) -> BridgeStatusDto {
    let (listening_port, connected_clients) = engine.get_bridge_status();
    BridgeStatusDto {
        listening_port,
        connected_clients,
    }
}

#[tauri::command]
pub fn set_relink_capture_task(engine: State<'_, EngineState>, task_id: Option<String>) {
    engine.set_relink_capture_task(task_id);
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
pub async fn rescan_task_security(
    engine: State<'_, EngineState>,
    id: String,
) -> Result<SecurityReport, String> {
    engine
        .rescan_task_security(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_toolchain_status(engine: State<'_, EngineState>) -> ToolchainStatus {
    engine.get_toolchain_status()
}

#[tauri::command]
pub async fn install_ytdlp(engine: State<'_, EngineState>) -> Result<ToolchainStatus, String> {
    engine.install_ytdlp().await.map_err(|e| e.to_string())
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
pub async fn save_settings(
    app: AppHandle,
    engine: State<'_, EngineState>,
    settings: AppSettings,
) -> Result<(), String> {
    engine
        .inner()
        .save_settings(settings.clone())
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.emit("settings-updated", &settings);
    Ok(())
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
pub async fn open_file_info_window(
    app: AppHandle,
    initial_url: Option<String>,
    initial_format: Option<String>,
) -> Result<(), String> {
    windows::open_file_info(&app, initial_url.as_deref(), initial_format.as_deref())
}

#[tauri::command]
pub async fn open_progress_window(app: AppHandle, task_id: String) -> Result<(), String> {
    windows::open_progress(&app, &task_id)
}

#[tauri::command]
pub async fn toggle_drop_basket_window(app: AppHandle) -> Result<bool, String> {
    windows::toggle_drop_basket(&app)
}

#[tauri::command]
pub async fn lookup_spotify_preview(url: String) -> Result<String, String> {
    velocity_core::platform::lookup_spotify_public_query(&url)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_search_in_browser(
    app: AppHandle,
    provider: String,
    query: String,
) -> Result<(), String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Search query cannot be empty".to_string());
    }
    let search_url = match provider.as_str() {
        "youtube" => url::Url::parse_with_params(
            "https://www.youtube.com/results",
            &[("search_query", trimmed)],
        ),
        "soundcloud" => {
            url::Url::parse_with_params("https://soundcloud.com/search", &[("q", trimmed)])
        }
        _ => return Err(format!("Unsupported search provider: {provider}")),
    }
    .map_err(|e| e.to_string())?;

    app.opener()
        .open_url(search_url.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn inspect_instagram_grid(
    engine: State<'_, EngineState>,
    input: String,
    browser_cookies: Option<String>,
    cookie_header: Option<String>,
) -> Result<velocity_core::instagram_grid::InstagramGridResponse, String> {
    engine
        .inspect_instagram_grid(&input, browser_cookies, cookie_header)
        .await
        .map_err(|e| e.to_string())
}
