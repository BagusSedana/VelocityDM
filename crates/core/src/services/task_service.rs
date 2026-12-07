use crate::error::CoreError;
use crate::events::EngineEvent;
use crate::file_writer::{meta_path_for, resolve_and_reserve_path, sanitize_filename, ResumeMeta};
use crate::models::{
    AddTaskOptions, AppSettings, Category, ChecksumAlgorithm, MediaFormat, RemoteFile,
    SecurityReport, SecurityStatus, Task, TaskId, TaskStatus,
};
use crate::packs::ytdlp_pack::derive_provisional_media_filename;
use crate::packs::{DownloadRequest, ProgressReport};
use crate::platform::rewrite_mirror_url;
use crate::security::scan_downloaded_file;
use crate::services::category_service::CategoryService;
use crate::services::pack_registry::PackRegistry;
use crate::speed_limiter::{CompositeLimiter, TokenBucketLimiter};
use crate::storage::StateStore;
use chrono::Utc;
use md5::Md5;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

const PROGRESS_THROTTLE: Duration = Duration::from_millis(200);

struct RunningHandle {
    cancel_tx: watch::Sender<bool>,
    done_rx: watch::Receiver<bool>,
    task_limiter: Arc<TokenBucketLimiter>,
}

pub struct TaskService {
    store: Arc<StateStore>,
    categories: Arc<CategoryService>,
    packs: Arc<PackRegistry>,
    events: broadcast::Sender<EngineEvent>,
    global_limiter: Arc<TokenBucketLimiter>,
    tasks: Mutex<HashMap<TaskId, Task>>,
    running: Mutex<HashMap<TaskId, RunningHandle>>,
    scanning: Mutex<HashSet<TaskId>>,
}

impl TaskService {
    pub fn new(
        store: Arc<StateStore>,
        categories: Arc<CategoryService>,
        packs: Arc<PackRegistry>,
        events: broadcast::Sender<EngineEvent>,
        global_limiter: Arc<TokenBucketLimiter>,
    ) -> Result<Arc<Self>, CoreError> {
        let mut map = HashMap::new();
        for mut task in store.list_tasks()? {
            if matches!(task.status, TaskStatus::Running | TaskStatus::Waiting) {
                task.status = TaskStatus::Paused;
                task.speed_bps = 0;
                task.eta_seconds = None;
                let _ = store.update_task(&task);
            }
            if let Some(ref mut rep) = task.security_report {
                if rep.status == SecurityStatus::Scanning {
                    rep.status = SecurityStatus::Pending;
                    rep.summary = "Interrupted scan — click Rescan to inspect".to_string();
                    let _ = store.update_task(&task);
                }
            }
            if task.status != TaskStatus::Completed {
                let meta_path = meta_path_for(&task.target_path());
                if let Ok(meta) = ResumeMeta::load(&meta_path) {
                    task.segments = meta.segments;
                }
            }
            map.insert(task.id.clone(), task);
        }

        Ok(Arc::new(Self {
            store,
            categories,
            packs,
            events,
            global_limiter,
            tasks: Mutex::new(map),
            running: Mutex::new(HashMap::new()),
            scanning: Mutex::new(HashSet::new()),
        }))
    }

    pub async fn probe_url(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        reject_drm_protected_host(url)?;
        let settings = self.store.get_settings().unwrap_or_default();
        let effective_url = rewrite_mirror_url(url, &settings.github_mirror_prefix);
        let pack = self
            .packs
            .resolve_for_url(&effective_url)
            .ok_or_else(|| CoreError::InvalidUrl(format!("unsupported URL scheme: {url}")))?;
        pack.probe(&effective_url, headers).await
    }

    pub async fn add_task(self: &Arc<Self>, opts: AddTaskOptions) -> Result<Task, CoreError> {
        reject_drm_protected_host(&opts.url)?;
        let settings = self.store.get_settings()?;
        let effective_url = rewrite_mirror_url(&opts.url, &settings.github_mirror_prefix);
        let pack = self
            .packs
            .resolve_for_url(&effective_url)
            .ok_or_else(|| {
                CoreError::InvalidUrl(format!("unsupported URL scheme: {}", opts.url))
            })?;

        let media_format = if pack.id() == "ytdlp" {
            opts.media_format.unwrap_or(MediaFormat::Auto)
        } else {
            MediaFormat::Auto
        };
        let has_explicit_filename = opts
            .filename
            .as_ref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        // Keep `add_task` instant:
        // - For `ytdlp`, never spawn a synchronous `yt-dlp --dump-single-json` during `add_task`
        //   (which blocked the UI for 5-30s and ran yt-dlp twice); metadata/title is resolved asynchronously during download.
        // - For HTTP/GDrive/HLS without pre-probed info, cap initial header probe at 2.5s so slow servers never freeze the Add button.
        let probed = match opts.probed {
            Some(p) => Some(p),
            None if pack.id() == "ytdlp" => None,
            None => tokio::time::timeout(
                Duration::from_millis(2500),
                pack.probe(&effective_url, &opts.headers),
            )
            .await
            .ok()
            .and_then(|r| r.ok()),
        };

        let raw_name = opts
            .filename
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| probed.as_ref().map(|p| p.filename.clone()))
            .unwrap_or_else(|| {
                if pack.id() == "ytdlp" && !has_explicit_filename {
                    derive_provisional_media_filename(&effective_url, media_format)
                } else {
                    crate::transport::extract_filename(None, &opts.url)
                }
            });
        let formatted_name = if pack.id() == "ytdlp" {
            adjust_filename_for_media_format(&raw_name, media_format)
        } else {
            raw_name
        };
        let safe_name = sanitize_filename(&formatted_name);

        let category: Category = match opts.category_id.as_deref() {
            Some(cid) if !cid.is_empty() => self
                .categories
                .get_by_id(cid)?
                .unwrap_or_else(|| self.categories.match_category_for_filename(&safe_name)),
            _ => self.categories.match_category_for_filename(&safe_name),
        };

        let output_folder: PathBuf = opts
            .output_folder
            .clone()
            .unwrap_or_else(|| self.categories.resolve_output_folder(&category, &settings.default_folder));

        let policy = opts.conflict_policy.unwrap_or(settings.conflict_policy);
        let reserved_path = resolve_and_reserve_path(&output_folder, &safe_name, policy)?;
        let final_filename = reserved_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(safe_name);

        let _ = self.store.add_recent_folder(&output_folder);

        let now = Utc::now().timestamp();
        let connections = opts
            .connections
            .unwrap_or(settings.default_connections)
            .clamp(1, 32);

        let initial_status = if opts.start_immediately {
            TaskStatus::Waiting
        } else if opts.queue_id.is_some() {
            TaskStatus::Queued
        } else {
            TaskStatus::Paused
        };

        let task = Task {
            id: format!("tsk_{}", Uuid::new_v4().simple()),
            url: effective_url,
            referer_url: opts.referer_url,
            filename: final_filename,
            output_folder,
            category_id: category.id,
            queue_id: opts.queue_id,
            pack_id: pack.id().to_string(),
            media_format,
            status: initial_status,
            total_size: probed.as_ref().and_then(|p| p.file_size),
            downloaded_bytes: 0,
            speed_bps: 0,
            speed_limit_bps: opts.speed_limit_bps.unwrap_or(0),
            eta_seconds: None,
            supports_range: probed.as_ref().map(|p| p.supports_range).unwrap_or(false),
            connections,
            headers: opts.headers,
            etag: probed.as_ref().and_then(|p| p.etag.clone()),
            last_modified: probed.as_ref().and_then(|p| p.last_modified.clone()),
            error_message: None,
            checksums: BTreeMap::new(),
            security_report: None,
            description: opts.description,
            created_at: now,
            updated_at: now,
            completed_at: None,
            segments: Vec::new(),
        };

        self.store.insert_task(&task)?;
        {
            let mut guard = self.tasks.lock().expect("tasks lock poisoned");
            guard.insert(task.id.clone(), task.clone());
        }
        let _ = self.events.send(EngineEvent::TaskAdded { task: task.clone() });

        if opts.start_immediately {
            self.start_task(&task.id).await?;
        }

        let latest = {
            let guard = self.tasks.lock().expect("tasks lock poisoned");
            guard.get(&task.id).cloned().unwrap_or(task)
        };
        Ok(latest)
    }

    pub fn mark_queued(&self, id: &str) -> Result<(), CoreError> {
        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            if t.status != TaskStatus::Completed && t.status != TaskStatus::Running {
                t.status = TaskStatus::Queued;
                t.error_message = None;
                t.updated_at = Utc::now().timestamp();
                self.store.update_task(t)?;
                Some(t.clone())
            } else {
                None
            }
        };
        if let Some(task) = updated {
            let _ = self.events.send(EngineEvent::TaskUpdated { task });
        }
        Ok(())
    }

    pub fn clear_queue_for_tasks(&self, queue_id: &str) -> Result<(), CoreError> {
        let updated: Vec<Task> = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let mut changed = Vec::new();
            let now = Utc::now().timestamp();
            for t in tasks.values_mut() {
                if t.queue_id.as_deref() == Some(queue_id) {
                    t.queue_id = None;
                    if t.status == TaskStatus::Queued {
                        t.status = TaskStatus::Paused;
                    }
                    t.updated_at = now;
                    self.store.update_task(t)?;
                    changed.push(t.clone());
                }
            }
            changed
        };
        for task in updated {
            let _ = self.events.send(EngineEvent::TaskUpdated { task });
        }
        Ok(())
    }

    pub fn set_task_queue(&self, id: &str, queue_id: Option<String>) -> Result<Task, CoreError> {
        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            t.queue_id = queue_id;
            t.updated_at = Utc::now().timestamp();
            self.store.update_task(t)?;
            t.clone()
        };
        let _ = self.events.send(EngineEvent::TaskUpdated {
            task: updated.clone(),
        });
        Ok(updated)
    }

    pub fn set_task_speed_limit(&self, id: &str, limit_bps: u64) -> Result<Task, CoreError> {
        // Live update active worker limiter if running
        {
            let running = self.running.lock().expect("running lock poisoned");
            if let Some(handle) = running.get(id) {
                handle.task_limiter.set_limit(limit_bps);
            }
        }
        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            t.speed_limit_bps = limit_bps;
            t.updated_at = Utc::now().timestamp();
            self.store.update_task(t)?;
            t.clone()
        };
        let _ = self.events.send(EngineEvent::TaskUpdated {
            task: updated.clone(),
        });
        Ok(updated)
    }

    pub async fn start_task(self: &Arc<Self>, id: &str) -> Result<(), CoreError> {
        let settings = self.store.get_settings()?;

        let launch_info = {
            let mut running = self.running.lock().expect("running lock poisoned");
            if running.contains_key(id) {
                return Ok(());
            }
            let at_capacity = running.len() >= settings.max_concurrent_downloads.max(1);
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            if t.status == TaskStatus::Completed {
                return Ok(());
            }
            if at_capacity {
                t.status = TaskStatus::Waiting;
                t.error_message = None;
                t.updated_at = Utc::now().timestamp();
                self.store.update_task(t)?;
                (t.clone(), None)
            } else {
                t.status = TaskStatus::Running;
                t.error_message = None;
                t.updated_at = Utc::now().timestamp();
                self.store.update_task(t)?;
                let (cancel_tx, cancel_rx) = watch::channel(false);
                let (done_tx, done_rx) = watch::channel(false);
                let task_limiter = Arc::new(TokenBucketLimiter::new(t.speed_limit_bps));
                running.insert(
                    t.id.clone(),
                    RunningHandle {
                        cancel_tx,
                        done_rx,
                        task_limiter: Arc::clone(&task_limiter),
                    },
                );
                (t.clone(), Some((cancel_rx, done_tx, task_limiter)))
            }
        };

        let (task, channels) = launch_info;
        let _ = self.events.send(EngineEvent::TaskUpdated { task: task.clone() });
        if let Some((cancel_rx, done_tx, task_limiter)) = channels {
            self.spawn_worker(task, cancel_rx, done_tx, task_limiter);
        }
        Ok(())
    }

    fn spawn_worker(
        self: &Arc<Self>,
        task: Task,
        cancel_rx: watch::Receiver<bool>,
        done_tx: watch::Sender<bool>,
        task_limiter: Arc<TokenBucketLimiter>,
    ) {
        let pack = match self
            .packs
            .get_by_id(&task.pack_id)
            .or_else(|| self.packs.resolve_for_url(&task.url))
        {
            Some(p) => p,
            None => {
                {
                    let mut running = self.running.lock().expect("running lock poisoned");
                    running.remove(&task.id);
                }
                self.mark_failed(&task.id, "No matching download pack".to_string());
                let _ = done_tx.send(true);
                return;
            }
        };

        let svc = Arc::clone(self);
        let task_id = task.id.clone();
        let last_emit = Arc::new(Mutex::new(Instant::now() - PROGRESS_THROTTLE));

        let svc_cb = Arc::clone(self);
        let tid_cb = task_id.clone();
        let last_emit_cb = Arc::clone(&last_emit);

        let on_progress = Arc::new(move |report: ProgressReport| {
            let mut should_emit = false;
            {
                let mut ts = last_emit_cb.lock().expect("throttle lock poisoned");
                if ts.elapsed() >= PROGRESS_THROTTLE {
                    *ts = Instant::now();
                    should_emit = true;
                }
            }

            let status = {
                let mut tasks = svc_cb.tasks.lock().expect("tasks lock poisoned");
                if let Some(t) = tasks.get_mut(&tid_cb) {
                    if t.status != TaskStatus::Running {
                        return;
                    }
                    t.downloaded_bytes = report.downloaded_bytes;
                    if report.total_size.is_some() {
                        t.total_size = report.total_size;
                    }
                    t.speed_bps = report.speed_bps;
                    t.eta_seconds = report.eta_seconds;
                    t.supports_range = report.supports_range;
                    t.segments = report.segments.clone();
                    t.status
                } else {
                    return;
                }
            };

            if should_emit {
                let _ = svc_cb.events.send(EngineEvent::TaskProgress {
                    task_id: tid_cb.clone(),
                    status,
                    downloaded_bytes: report.downloaded_bytes,
                    total_size: report.total_size,
                    speed_bps: report.speed_bps,
                    eta_seconds: report.eta_seconds,
                    segments: report.segments,
                });
            }
        });

        let composite_limiter = Arc::new(CompositeLimiter::new(
            Arc::clone(&self.global_limiter),
            task_limiter,
        ));

        let req = DownloadRequest {
            url: task.url.clone(),
            target_path: task.target_path(),
            headers: task.headers.clone(),
            connections: task.connections,
            media_format: task.media_format,
            speed_limiter: composite_limiter,
            cancel_rx,
            on_progress,
        };

        tokio::spawn(async move {
            let outcome = pack.run_download(req).await;

            match outcome {
                Ok(res) => {
                    let completed_task = {
                        let mut tasks = svc.tasks.lock().expect("tasks lock poisoned");
                        if let Some(t) = tasks.get_mut(&task_id) {
                            if let Some(final_p) = &res.final_path {
                                if let Some(fname) = final_p.file_name() {
                                    t.filename = fname.to_string_lossy().into_owned();
                                }
                            }
                            t.status = TaskStatus::Completed;
                            t.total_size = Some(res.total_bytes);
                            t.downloaded_bytes = res.total_bytes;
                            t.speed_bps = 0;
                            t.eta_seconds = Some(0);
                            t.supports_range = res.supports_range;
                            t.etag = res.etag.or(t.etag.clone());
                            t.last_modified = res.last_modified.or(t.last_modified.clone());
                            t.error_message = None;
                            let now = Utc::now().timestamp();
                            t.updated_at = now;
                            t.completed_at = Some(now);
                            let _ = svc.store.update_task(t);
                            Some(t.clone())
                        } else {
                            None
                        }
                    };
                    if let Some(t) = completed_task {
                        let _ = svc.events.send(EngineEvent::TaskCompleted { task: t.clone() });
                        svc.spawn_security_scan(t.id);
                    }
                }
                Err(CoreError::Cancelled) => {
                    let paused_task = {
                        let mut tasks = svc.tasks.lock().expect("tasks lock poisoned");
                        if let Some(t) = tasks.get_mut(&task_id) {
                            let meta_path = meta_path_for(&t.target_path());
                            if let Ok(meta) = ResumeMeta::load(&meta_path) {
                                t.downloaded_bytes = meta
                                    .segments
                                    .iter()
                                    .map(|s| s.downloaded_bytes())
                                    .sum();
                                t.segments = meta.segments;
                            } else {
                                t.downloaded_bytes = 0;
                                t.segments.clear();
                                t.supports_range = false;
                            }
                            t.status = TaskStatus::Paused;
                            t.speed_bps = 0;
                            t.eta_seconds = None;
                            t.updated_at = Utc::now().timestamp();
                            let _ = svc.store.update_task(t);
                            Some(t.clone())
                        } else {
                            None
                        }
                    };
                    if let Some(t) = paused_task {
                        let _ = svc.events.send(EngineEvent::TaskUpdated { task: t });
                    }
                }
                Err(err) => {
                    svc.mark_failed(&task_id, err.to_string());
                }
            }

            {
                let mut running = svc.running.lock().expect("running lock poisoned");
                running.remove(&task_id);
            }
            let _ = done_tx.send(true);

            svc.promote_waiting_tasks();
        });
    }

    fn mark_failed(&self, task_id: &str, msg: String) {
        let failed_task = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            if let Some(t) = tasks.get_mut(task_id) {
                t.status = TaskStatus::Failed;
                t.speed_bps = 0;
                t.eta_seconds = None;
                t.error_message = Some(msg.clone());
                t.updated_at = Utc::now().timestamp();
                let _ = self.store.update_task(t);
                Some(t.clone())
            } else {
                None
            }
        };
        if let Some(t) = failed_task {
            let _ = self.events.send(EngineEvent::TaskFailed {
                task: t,
                error: msg,
            });
        }
    }

    pub fn promote_waiting_tasks(self: &Arc<Self>) {
        let max_concurrent = self
            .store
            .get_settings()
            .map(|s| s.max_concurrent_downloads.max(1))
            .unwrap_or(3);

        let to_start: Vec<(
            Task,
            watch::Receiver<bool>,
            watch::Sender<bool>,
            Arc<TokenBucketLimiter>,
        )> = {
            let mut running = self.running.lock().expect("running lock poisoned");
            let available = max_concurrent.saturating_sub(running.len());
            if available == 0 {
                return;
            }
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let mut waiting_ids: Vec<(i64, TaskId)> = tasks
                .values()
                .filter(|t| t.status == TaskStatus::Waiting && !running.contains_key(&t.id))
                .map(|t| (t.created_at, t.id.clone()))
                .collect();
            waiting_ids.sort_by_key(|(ts, _)| *ts);

            let mut out = Vec::new();
            for (_, id) in waiting_ids.into_iter().take(available) {
                if let Some(t) = tasks.get_mut(&id) {
                    t.status = TaskStatus::Running;
                    t.updated_at = Utc::now().timestamp();
                    let _ = self.store.update_task(t);
                    let (cancel_tx, cancel_rx) = watch::channel(false);
                    let (done_tx, done_rx) = watch::channel(false);
                    let task_limiter = Arc::new(TokenBucketLimiter::new(t.speed_limit_bps));
                    running.insert(
                        t.id.clone(),
                        RunningHandle {
                            cancel_tx,
                            done_rx,
                            task_limiter: Arc::clone(&task_limiter),
                        },
                    );
                    out.push((t.clone(), cancel_rx, done_tx, task_limiter));
                }
            }
            out
        };

        for (task, cancel_rx, done_tx, task_limiter) in to_start {
            let _ = self.events.send(EngineEvent::TaskUpdated { task: task.clone() });
            self.spawn_worker(task, cancel_rx, done_tx, task_limiter);
        }
    }

    pub async fn pause_task(&self, id: &str) -> Result<(), CoreError> {
        let handle_pair = {
            let running = self.running.lock().expect("running lock poisoned");
            running
                .get(id)
                .map(|h| (h.cancel_tx.clone(), h.done_rx.clone()))
        };

        if let Some((cancel_tx, mut done_rx)) = handle_pair {
            let _ = cancel_tx.send(true);
            let _ = done_rx.wait_for(|&finished| finished).await;
            return Ok(());
        }

        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            if matches!(
                t.status,
                TaskStatus::Waiting | TaskStatus::Queued | TaskStatus::Running
            ) {
                t.status = TaskStatus::Paused;
                t.speed_bps = 0;
                t.eta_seconds = None;
                t.updated_at = Utc::now().timestamp();
                self.store.update_task(t)?;
                Some(t.clone())
            } else {
                None
            }
        };
        if let Some(task) = updated {
            let _ = self.events.send(EngineEvent::TaskUpdated { task });
        }
        Ok(())
    }

    pub async fn pause_all(&self) -> Result<(), CoreError> {
        // First transition Waiting/Queued tasks to Paused under lock so pausing active workers
        // cannot trigger promote_waiting_tasks() to launch them before pause_all reaches them.
        let (paused_early, running_ids): (Vec<Task>, Vec<TaskId>) = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let mut early = Vec::new();
            let mut running = Vec::new();
            let now = Utc::now().timestamp();
            for t in tasks.values_mut() {
                match t.status {
                    TaskStatus::Waiting | TaskStatus::Queued => {
                        t.status = TaskStatus::Paused;
                        t.speed_bps = 0;
                        t.eta_seconds = None;
                        t.updated_at = now;
                        let _ = self.store.update_task(t);
                        early.push(t.clone());
                    }
                    TaskStatus::Running => running.push(t.id.clone()),
                    _ => {}
                }
            }
            (early, running)
        };
        for task in paused_early {
            let _ = self.events.send(EngineEvent::TaskUpdated { task });
        }
        for id in running_ids {
            let _ = self.pause_task(&id).await;
        }
        Ok(())
    }

    pub async fn remove_task(&self, id: &str, delete_files: bool) -> Result<(), CoreError> {
        let _ = self.pause_task(id).await;

        let removed = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            tasks.remove(id)
        }
        .ok_or_else(|| CoreError::NotFound(id.to_string()))?;

        self.store.delete_task(id)?;

        let target = removed.target_path();
        let meta = meta_path_for(&target);
        ResumeMeta::remove_if_exists(&meta);

        if delete_files {
            // Brief retry handles transient Windows Defender file locks during Delete Threat
            for attempt in 0..4 {
                match std::fs::remove_file(&target) {
                    Ok(()) => break,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(_) if attempt < 3 => {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                    }
                    Err(_) => break,
                }
            }
        } else if removed.status != TaskStatus::Completed {
            if let Ok(md) = std::fs::metadata(&target) {
                if md.len() == 0 {
                    let _ = std::fs::remove_file(&target);
                }
            }
        }

        let _ = self.events.send(EngineEvent::TaskRemoved {
            task_id: id.to_string(),
        });
        Ok(())
    }

    pub async fn verify_checksum(
        &self,
        id: &str,
        algo: ChecksumAlgorithm,
    ) -> Result<String, CoreError> {
        let target = {
            let tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            if t.status != TaskStatus::Completed {
                return Err(CoreError::Other(
                    "Checksum verification is only available for completed downloads".to_string(),
                ));
            }
            t.target_path()
        };

        let digest_hex = tokio::task::spawn_blocking(move || compute_file_hash(&target, algo))
            .await
            .map_err(|e| CoreError::Other(e.to_string()))??;

        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            t.checksums.insert(algo, digest_hex.clone());
            t.updated_at = Utc::now().timestamp();
            self.store.update_task(t)?;
            t.clone()
        };

        let _ = self.events.send(EngineEvent::TaskUpdated { task: updated });
        Ok(digest_hex)
    }

    pub async fn relink_task(
        &self,
        id: &str,
        new_url: &str,
        new_headers: BTreeMap<String, String>,
    ) -> Result<Task, CoreError> {
        self.pause_task(id).await?;

        let existing = {
            let tasks = self.tasks.lock().expect("tasks lock poisoned");
            tasks
                .get(id)
                .cloned()
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?
        };

        let settings = self.store.get_settings().unwrap_or_default();
        let effective_url = rewrite_mirror_url(new_url, &settings.github_mirror_prefix);
        let remote = self.probe_url(new_url, &new_headers).await?;
        if !remote.supports_range {
            return Err(CoreError::RelinkMismatch(
                "new URL does not support Range requests for resuming".to_string(),
            ));
        }
        if let Some(old_size) = existing.total_size.filter(|&s| s > 0) {
            if remote.file_size != Some(old_size) {
                return Err(CoreError::RelinkMismatch(format!(
                    "file size mismatch: expected {old_size} bytes, got {:?}",
                    remote.file_size
                )));
            }
        }

        let meta_path = meta_path_for(&existing.target_path());
        if let Ok(mut meta) = ResumeMeta::load(&meta_path) {
            meta.etag = remote.etag.clone();
            meta.last_modified = remote.last_modified.clone();
            meta.save_atomic(&meta_path)?;
        }

        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            t.url = effective_url;
            if !new_headers.is_empty() {
                t.headers = new_headers;
            }
            t.etag = remote.etag;
            t.last_modified = remote.last_modified;
            t.error_message = None;
            t.status = TaskStatus::Paused;
            t.updated_at = Utc::now().timestamp();
            self.store.update_task(t)?;
            t.clone()
        };

        let _ = self.events.send(EngineEvent::TaskUpdated {
            task: updated.clone(),
        });
        Ok(updated)
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>, CoreError> {
        let tasks = self.tasks.lock().expect("tasks lock poisoned");
        let mut out: Vec<Task> = tasks.values().cloned().collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(out)
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>, CoreError> {
        let tasks = self.tasks.lock().expect("tasks lock poisoned");
        Ok(tasks.get(id).cloned())
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        self.store.get_settings()
    }

    pub fn save_settings(self: &Arc<Self>, settings: AppSettings) -> Result<(), CoreError> {
        self.global_limiter.set_limit(settings.speed_limit_bps);
        self.store.save_settings(&settings)?;
        self.promote_waiting_tasks();
        Ok(())
    }

    pub fn spawn_security_scan(self: &Arc<Self>, task_id: String) {
        let svc = Arc::clone(self);
        tokio::spawn(async move {
            let _ = svc.rescan_task_security(&task_id).await;
        });
    }

    pub async fn rescan_task_security(&self, id: &str) -> Result<SecurityReport, CoreError> {
        {
            let mut scanning = self.scanning.lock().expect("scanning lock poisoned");
            if !scanning.insert(id.to_string()) {
                return Err(CoreError::Other("Security scan already in progress".to_string()));
            }
        }
        let result = self.run_security_scan_inner(id).await;
        {
            let mut scanning = self.scanning.lock().expect("scanning lock poisoned");
            scanning.remove(id);
        }
        result
    }

    async fn run_security_scan_inner(&self, id: &str) -> Result<SecurityReport, CoreError> {
        let (target_path, filename, url) = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            let t = tasks
                .get_mut(id)
                .ok_or_else(|| CoreError::NotFound(id.to_string()))?;
            if t.status != TaskStatus::Completed {
                return Err(CoreError::Other(
                    "Security scan is only available for completed downloads".to_string(),
                ));
            }
            let scanning = SecurityReport {
                status: SecurityStatus::Scanning,
                sha256: t.checksums.get(&ChecksumAlgorithm::Sha256).cloned(),
                magic_type: None,
                spoofing_detected: false,
                suspicious_filename: false,
                reputation_checked: false,
                reputation_source: None,
                reputation_hits: 0,
                av_scanned: false,
                av_engine: None,
                summary: "Scanning file integrity & threats...".to_string(),
                scan_duration_ms: 0,
            };
            t.security_report = Some(scanning);
            let snapshot = t.clone();
            drop(tasks);
            let _ = self.events.send(EngineEvent::TaskUpdated { task: snapshot.clone() });
            (snapshot.target_path(), snapshot.filename, snapshot.url)
        };

        let settings = self.store.get_settings().unwrap_or_default();
        let report = scan_downloaded_file(&target_path, &filename, &url, &settings).await;

        let updated = {
            let mut tasks = self.tasks.lock().expect("tasks lock poisoned");
            if let Some(t) = tasks.get_mut(id) {
                if let Some(sha) = &report.sha256 {
                    t.checksums.insert(ChecksumAlgorithm::Sha256, sha.clone());
                }
                t.security_report = Some(report.clone());
                t.updated_at = Utc::now().timestamp();
                let _ = self.store.update_task(t);
                Some(t.clone())
            } else {
                None
            }
        };

        if let Some(task) = updated {
            let _ = self.events.send(EngineEvent::TaskUpdated { task });
        }
        Ok(report)
    }

    pub fn set_global_speed_limit(&self, limit_bps: u64) -> Result<(), CoreError> {
        self.global_limiter.set_limit(limit_bps);
        let mut settings = self.store.get_settings()?;
        settings.speed_limit_bps = limit_bps;
        self.store.save_settings(&settings)
    }
}

fn reject_drm_protected_host(raw_url: &str) -> Result<(), CoreError> {
    if let Ok(parsed) = url::Url::parse(raw_url.trim()) {
        if let Some(host) = parsed.host_str() {
            let lower = host.to_ascii_lowercase();
            if lower == "spotify.com" || lower.ends_with(".spotify.com") {
                return Err(CoreError::InvalidUrl(
                    "Spotify streams are DRM-protected and cannot be downloaded directly. Use a YouTube, SoundCloud, Google Drive, or direct audio/video URL instead."
                        .to_string(),
                ));
            }
        }
    }
    Ok(())
}

fn adjust_filename_for_media_format(raw_name: &str, fmt: MediaFormat) -> String {
    let wanted_ext = match fmt {
        MediaFormat::AudioMp3 => Some("mp3"),
        MediaFormat::AudioM4a => Some("m4a"),
        MediaFormat::VideoBest | MediaFormat::Video1080p | MediaFormat::Video720p => Some("mp4"),
        MediaFormat::Auto => None,
    };
    let Some(ext) = wanted_ext else {
        return raw_name.to_string();
    };
    let p = std::path::Path::new(raw_name);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("media");
    format!("{stem}.{ext}")
}

fn compute_file_hash(path: &std::path::Path, algo: ChecksumAlgorithm) -> Result<String, CoreError> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    match algo {
        ChecksumAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(hex::encode(hasher.finalize()))
        }
        ChecksumAlgorithm::Md5 => {
            let mut hasher = Md5::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(hex::encode(hasher.finalize()))
        }
    }
}
