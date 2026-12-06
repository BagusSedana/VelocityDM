use crate::error::CoreError;
use crate::events::EngineEvent;
use crate::models::{
    AddTaskOptions, AppSettings, Category, ChecksumAlgorithm, RemoteFile, Task,
};
use crate::packs::http_pack::HttpPack;
use crate::services::category_service::CategoryService;
use crate::services::pack_registry::PackRegistry;
use crate::services::task_service::TaskService;
use crate::speed_limiter::TokenBucketLimiter;
use crate::storage::StateStore;
use crate::transport::ReqwestTransport;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;

pub struct Engine {
    store: Arc<StateStore>,
    categories: Arc<CategoryService>,
    task_service: Arc<TaskService>,
    events_tx: broadcast::Sender<EngineEvent>,
}

impl Engine {
    pub fn open(data_dir: PathBuf) -> Result<Arc<Self>, CoreError> {
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join("velocity_dm.db");
        let store = Arc::new(StateStore::open(&db_path)?);
        let categories = Arc::new(CategoryService::new(Arc::clone(&store))?);

        let settings = store.get_settings()?;
        let global_limiter = Arc::new(TokenBucketLimiter::new(settings.speed_limit_bps));

        let transport = Arc::new(ReqwestTransport::new()?);
        let mut registry = PackRegistry::new();
        registry.register(Arc::new(HttpPack::new(transport)));
        let packs = Arc::new(registry);

        let (events_tx, _) = broadcast::channel(512);
        let task_service = TaskService::new(
            Arc::clone(&store),
            Arc::clone(&categories),
            packs,
            events_tx.clone(),
            global_limiter,
        )?;

        Ok(Arc::new(Self {
            store,
            categories,
            task_service,
            events_tx,
        }))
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

    pub async fn verify_checksum(
        &self,
        id: &str,
        algo: ChecksumAlgorithm,
    ) -> Result<String, CoreError> {
        self.task_service.verify_checksum(id, algo).await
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

    pub fn save_settings(&self, settings: AppSettings) -> Result<(), CoreError> {
        self.task_service.save_settings(settings)
    }

    pub async fn shutdown(&self) {
        let _ = self.task_service.pause_all().await;
    }
}
