use crate::error::CoreError;
use crate::events::EngineEvent;
use crate::models::{
    AddTaskOptions, AppSettings, Category, ChecksumAlgorithm, DownloadQueue, RemoteFile,
    SecurityReport, Task, ToolchainStatus,
};
use crate::packs::gdrive_pack::GoogleDrivePack;
use crate::packs::hls_pack::HlsPack;
use crate::packs::http_pack::HttpPack;
use crate::packs::ytdlp_pack::YtDlpPack;
use crate::platform::{find_binary, install_ffmpeg_binary, install_ytdlp_binary};
use crate::services::bridge_service::{BrowserBridgeService, CANDIDATE_BRIDGE_PORTS};
use crate::services::category_service::CategoryService;
use crate::services::pack_registry::PackRegistry;
use crate::services::queue_service::QueueService;
use crate::services::task_service::TaskService;
use crate::speed_limiter::TokenBucketLimiter;
use crate::storage::StateStore;
use crate::transport::ReqwestTransport;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, watch};

pub struct Engine {
    data_dir: PathBuf,
    store: Arc<StateStore>,
    categories: Arc<CategoryService>,
    task_service: Arc<TaskService>,
    queue_service: Arc<QueueService>,
    events_tx: broadcast::Sender<EngineEvent>,
    scheduler_stop_tx: watch::Sender<bool>,
    scheduler_started: AtomicBool,
    bridge: Mutex<Option<Arc<BrowserBridgeService>>>,
    bridge_status: Mutex<(Option<u16>, usize)>,
}

impl Engine {
    pub fn open(data_dir: PathBuf) -> Result<Arc<Self>, CoreError> {
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join("velocity_dm.db");
        let store = Arc::new(StateStore::open(&db_path)?);
        let categories = Arc::new(CategoryService::new(Arc::clone(&store))?);

        let settings = store.get_settings()?;
        let global_limiter = Arc::new(TokenBucketLimiter::new(settings.speed_limit_bps));

        let transport: Arc<dyn crate::transport::HttpTransport> =
            Arc::new(ReqwestTransport::new()?);
        let http_pack = Arc::new(HttpPack::new(Arc::clone(&transport)));
        let mut registry = PackRegistry::new();
        registry.register(Arc::clone(&http_pack) as _);
        registry.register(Arc::new(HlsPack::new(
            Arc::clone(&transport),
            Some(data_dir.clone()),
        )));
        registry.register(Arc::new(GoogleDrivePack::new(
            transport,
            http_pack,
        )));
        registry.register(Arc::new(YtDlpPack::new(Some(data_dir.clone()))));
        let packs = Arc::new(registry);

        let (events_tx, _) = broadcast::channel(512);
        let task_service = TaskService::new(
            Arc::clone(&store),
            Arc::clone(&categories),
            packs,
            events_tx.clone(),
            global_limiter,
        )?;
        let queue_service = QueueService::new(
            Arc::clone(&store),
            Arc::clone(&task_service),
            events_tx.clone(),
        )?;

        let (scheduler_stop_tx, scheduler_stop_rx) = watch::channel(false);
        let scheduler_started = if tokio::runtime::Handle::try_current().is_ok() {
            queue_service.spawn_scheduler(scheduler_stop_rx);
            true
        } else {
            false
        };

        Ok(Arc::new(Self {
            data_dir,
            store,
            categories,
            task_service,
            queue_service,
            events_tx,
            scheduler_stop_tx,
            scheduler_started: AtomicBool::new(scheduler_started),
            bridge: Mutex::new(None),
            bridge_status: Mutex::new((None, 0)),
        }))
    }

    pub async fn start_background_services(self: &Arc<Self>) {
        if !self.scheduler_started.swap(true, Ordering::SeqCst) {
            let rx = self.scheduler_stop_tx.subscribe();
            self.queue_service.spawn_scheduler(rx);
        }
        let settings = self.get_settings().unwrap_or_default();
        if settings.browser_bridge_enabled {
            let has_bridge = self.bridge.lock().expect("bridge lock").is_some();
            if !has_bridge {
                if let Ok(b) =
                    BrowserBridgeService::start(Arc::clone(self), CANDIDATE_BRIDGE_PORTS).await
                {
                    *self.bridge.lock().expect("bridge lock") = Some(b);
                }
            }
        }
    }

    pub fn emit_bridge_status(&self, listening_port: Option<u16>, connected_clients: usize) {
        *self.bridge_status.lock().expect("bridge status lock") =
            (listening_port, connected_clients);
        let _ = self.events_tx.send(EngineEvent::BridgeStatusChanged {
            listening_port,
            connected_clients,
        });
    }

    pub fn set_relink_capture_task(&self, task_id: Option<String>) {
        if let Some(b) = self.bridge.lock().expect("bridge lock").as_ref() {
            b.set_relink_task(task_id);
        }
    }

    pub fn get_bridge_status(&self) -> (Option<u16>, usize) {
        *self.bridge_status.lock().expect("bridge status lock")
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.events_tx.subscribe()
    }

    pub async fn probe_url(
        &self,
        url: &str,
        headers: BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        self.task_service.probe_url(url, &headers).await
    }

    pub async fn add_task(&self, opts: AddTaskOptions) -> Result<Task, CoreError> {
        self.task_service.add_task(opts).await
    }

    pub async fn start_task(&self, id: &str) -> Result<(), CoreError> {
        self.task_service.start_task(id).await
    }

    pub async fn pause_task(&self, id: &str) -> Result<(), CoreError> {
        self.task_service.pause_task(id).await
    }

    pub async fn pause_all(&self) -> Result<(), CoreError> {
        self.task_service.pause_all().await
    }

    pub async fn remove_task(&self, id: &str, delete_files: bool) -> Result<(), CoreError> {
        self.task_service.remove_task(id, delete_files).await
    }

    pub fn set_task_speed_limit(&self, id: &str, limit_bps: u64) -> Result<Task, CoreError> {
        self.task_service.set_task_speed_limit(id, limit_bps)
    }

    pub fn set_global_speed_limit(&self, limit_bps: u64) -> Result<(), CoreError> {
        self.task_service.set_global_speed_limit(limit_bps)
    }

    pub fn set_task_queue(&self, id: &str, queue_id: Option<String>) -> Result<Task, CoreError> {
        self.task_service.set_task_queue(id, queue_id)
    }

    pub async fn verify_checksum(
        &self,
        id: &str,
        algo: ChecksumAlgorithm,
    ) -> Result<String, CoreError> {
        self.task_service.verify_checksum(id, algo).await
    }

    pub async fn rescan_task_security(&self, id: &str) -> Result<SecurityReport, CoreError> {
        self.task_service.rescan_task_security(id).await
    }

    pub fn get_toolchain_status(&self) -> ToolchainStatus {
        ToolchainStatus {
            ytdlp_path: find_binary("yt-dlp", Some(&self.data_dir))
                .map(|p| p.to_string_lossy().into_owned()),
            ffmpeg_path: find_binary("ffmpeg", Some(&self.data_dir))
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }

    pub async fn install_ytdlp(&self) -> Result<ToolchainStatus, CoreError> {
        let _ = install_ytdlp_binary(&self.data_dir).await?;
        if find_binary("ffmpeg", Some(&self.data_dir)).is_none() {
            let _ = install_ffmpeg_binary(&self.data_dir).await?;
        }
        Ok(self.get_toolchain_status())
    }

    pub async fn relink_task(
        &self,
        id: &str,
        new_url: &str,
        new_headers: BTreeMap<String, String>,
    ) -> Result<Task, CoreError> {
        self.task_service
            .relink_task(id, new_url, new_headers)
            .await
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>, CoreError> {
        self.task_service.list_tasks()
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>, CoreError> {
        self.task_service.get_task(id)
    }

    pub fn list_categories(&self) -> Result<Vec<Category>, CoreError> {
        self.categories.list_categories()
    }

    pub fn upsert_category(&self, category: Category) -> Result<(), CoreError> {
        self.categories.upsert_category(&category)?;
        if let Ok(cats) = self.categories.list_categories() {
            let _ = self
                .events_tx
                .send(EngineEvent::CategoriesUpdated { categories: cats });
        }
        Ok(())
    }

    pub fn list_queues(&self) -> Result<Vec<DownloadQueue>, CoreError> {
        self.queue_service.list_queues()
    }

    pub fn upsert_queue(&self, queue: DownloadQueue) -> Result<(), CoreError> {
        self.queue_service.upsert_queue(queue)
    }

    pub async fn delete_queue(&self, id: &str) -> Result<(), CoreError> {
        self.queue_service.delete_queue(id).await
    }

    pub async fn start_queue(&self, queue_id: &str) -> Result<(), CoreError> {
        self.queue_service.start_queue(queue_id).await
    }

    pub async fn stop_queue(&self, queue_id: &str) -> Result<(), CoreError> {
        self.queue_service.stop_queue(queue_id).await
    }

    pub fn resolve_category_folder(&self, category_id: &str) -> Result<PathBuf, CoreError> {
        let settings = self.store.get_settings()?;
        let cat = self
            .categories
            .get_by_id(category_id)?
            .unwrap_or_else(|| self.categories.match_category_for_filename(""));
        Ok(self
            .categories
            .resolve_output_folder(&cat, &settings.default_folder))
    }

    pub fn list_recent_folders(&self, limit: usize) -> Result<Vec<PathBuf>, CoreError> {
        self.store.list_recent_folders(limit)
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        self.task_service.get_settings()
    }

    pub async fn save_settings(self: &Arc<Self>, settings: AppSettings) -> Result<(), CoreError> {
        let want_bridge = settings.browser_bridge_enabled;
        self.task_service.save_settings(settings)?;

        if want_bridge {
            let has_bridge = self.bridge.lock().expect("bridge lock").is_some();
            if !has_bridge {
                if let Ok(b) =
                    BrowserBridgeService::start(Arc::clone(self), CANDIDATE_BRIDGE_PORTS).await
                {
                    *self.bridge.lock().expect("bridge lock") = Some(b);
                }
            }
        } else if let Some(b) = self.bridge.lock().expect("bridge lock").take() {
            b.stop();
        }
        Ok(())
    }

    pub async fn inspect_instagram_grid(
        &self,
        url_or_username: &str,
        browser_cookies: Option<String>,
        cookie_header: Option<String>,
    ) -> Result<crate::instagram_grid::InstagramGridResponse, CoreError> {
        crate::instagram_grid::inspect_instagram_grid(
            Some(self.data_dir.as_path()),
            url_or_username,
            browser_cookies.as_deref(),
            cookie_header.as_deref(),
        )
        .await
    }

    pub async fn shutdown(&self) {
        let _ = self.scheduler_stop_tx.send(true);
        if let Some(b) = self.bridge.lock().expect("bridge lock").take() {
            b.stop();
        }
        let _ = self.task_service.pause_all().await;
    }
}
