use crate::error::CoreError;
use crate::events::EngineEvent;
use crate::models::{DownloadQueue, PostQueueAction, TaskStatus};
use crate::services::task_service::TaskService;
use crate::storage::StateStore;
use chrono::Local;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, watch};

pub fn should_fire_once_at(
    map: &mut HashMap<String, String>,
    key: &str,
    date_hhmm: &str,
) -> bool {
    if map.get(key).map(|s| s.as_str()) == Some(date_hhmm) {
        return false;
    }
    map.insert(key.to_string(), date_hhmm.to_string());
    true
}

pub struct QueueService {
    store: Arc<StateStore>,
    tasks: Arc<TaskService>,
    events: broadcast::Sender<EngineEvent>,
    running_queues: Mutex<HashSet<String>>,
    /// Tracks whether a running queue actually launched/observed at least one active task,
    /// preventing accidental Shutdown/Sleep/ExitApp on empty queues.
    had_activity: Mutex<HashSet<String>>,
    last_trigger_minute: Mutex<HashMap<String, String>>,
    op_lock: tokio::sync::Mutex<()>,
}

impl QueueService {
    pub fn new(
        store: Arc<StateStore>,
        tasks: Arc<TaskService>,
        events: broadcast::Sender<EngineEvent>,
    ) -> Result<Arc<Self>, CoreError> {
        let svc = Arc::new(Self {
            store,
            tasks,
            events,
            running_queues: Mutex::new(HashSet::new()),
            had_activity: Mutex::new(HashSet::new()),
            last_trigger_minute: Mutex::new(HashMap::new()),
            op_lock: tokio::sync::Mutex::new(()),
        });
        svc.seed_defaults()?;
        Ok(svc)
    }

    fn seed_defaults(&self) -> Result<(), CoreError> {
        if !self.store.list_queues()?.is_empty() {
            return Ok(());
        }
        let defaults = [
            DownloadQueue {
                id: "main".to_string(),
                name: "Main Queue".to_string(),
                max_concurrent: 2,
                schedule_enabled: false,
                start_time_hhmm: None,
                stop_time_hhmm: None,
                post_action: PostQueueAction::None,
                is_running: false,
                is_builtin: true,
            },
            DownloadQueue {
                id: "sync".to_string(),
                name: "Synchronization Queue".to_string(),
                max_concurrent: 1,
                schedule_enabled: false,
                start_time_hhmm: None,
                stop_time_hhmm: None,
                post_action: PostQueueAction::None,
                is_running: false,
                is_builtin: true,
            },
        ];
        for q in defaults {
            self.store.upsert_queue(&q)?;
        }
        Ok(())
    }

    pub fn list_queues(&self) -> Result<Vec<DownloadQueue>, CoreError> {
        let running = self
            .running_queues
            .lock()
            .expect("running_queues lock poisoned");
        let mut list = self.store.list_queues()?;
        for q in &mut list {
            q.is_running = running.contains(&q.id);
        }
        Ok(list)
    }

    pub fn upsert_queue(&self, queue: DownloadQueue) -> Result<(), CoreError> {
        self.store.upsert_queue(&queue)?;
        self.emit_queues();
        Ok(())
    }

    pub async fn delete_queue(&self, id: &str) -> Result<(), CoreError> {
        let _guard = self.op_lock.lock().await;
        // Built-in queues cannot be deleted
        let is_builtin = self
            .store
            .list_queues()?
            .into_iter()
            .find(|q| q.id == id)
            .map(|q| q.is_builtin)
            .unwrap_or(false);
        if is_builtin {
            return Ok(());
        }

        {
            let mut running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.remove(id);
            let mut act = self.had_activity.lock().expect("had_activity lock poisoned");
            act.remove(id);
        }

        // Pause any running/waiting/queued tasks in this queue, then unassign queue_id in memory + DB
        let all_tasks = self.tasks.list_tasks()?;
        for t in all_tasks {
            if t.queue_id.as_deref() == Some(id)
                && matches!(
                    t.status,
                    TaskStatus::Running | TaskStatus::Waiting | TaskStatus::Queued
                )
            {
                let _ = self.tasks.pause_task(&t.id).await;
            }
        }
        self.tasks.clear_queue_for_tasks(id)?;
        self.store.delete_queue(id)?;
        self.emit_queues();
        Ok(())
    }

    pub async fn start_queue(self: &Arc<Self>, queue_id: &str) -> Result<(), CoreError> {
        let _guard = self.op_lock.lock().await;
        let _queue = self
            .list_queues()?
            .into_iter()
            .find(|q| q.id == queue_id)
            .ok_or_else(|| CoreError::NotFound(format!("Queue {queue_id} not found")))?;

        {
            let mut running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.insert(queue_id.to_string());
            let mut act = self.had_activity.lock().expect("had_activity lock poisoned");
            act.remove(queue_id);
        }

        // Transition paused/failed items in this queue to Queued so advance_queue picks them up
        let all_tasks = self.tasks.list_tasks()?;
        for t in all_tasks {
            if t.queue_id.as_deref() == Some(queue_id)
                && matches!(t.status, TaskStatus::Paused | TaskStatus::Failed)
            {
                let _ = self.tasks.mark_queued(&t.id);
            }
        }

        self.emit_queues();
        self.advance_queue_locked(queue_id).await;
        Ok(())
    }

    pub async fn stop_queue(&self, queue_id: &str) -> Result<(), CoreError> {
        let _guard = self.op_lock.lock().await;
        {
            let mut running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.remove(queue_id);
            let mut act = self.had_activity.lock().expect("had_activity lock poisoned");
            act.remove(queue_id);
        }

        let all_tasks = self.tasks.list_tasks()?;
        for t in all_tasks {
            if t.queue_id.as_deref() == Some(queue_id)
                && matches!(
                    t.status,
                    TaskStatus::Running | TaskStatus::Waiting | TaskStatus::Queued
                )
            {
                let _ = self.tasks.pause_task(&t.id).await;
            }
        }
        self.emit_queues();
        Ok(())
    }

    pub async fn advance_queue(&self, queue_id: &str) {
        let _guard = self.op_lock.lock().await;
        self.advance_queue_locked(queue_id).await;
    }

    async fn advance_queue_locked(&self, queue_id: &str) {
        let is_active = {
            let running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.contains(queue_id)
        };
        if !is_active {
            return;
        }

        let Ok(queues) = self.store.list_queues() else {
            return;
        };
        let Some(queue) = queues.into_iter().find(|q| q.id == queue_id) else {
            return;
        };

        let Ok(mut all_tasks) = self.tasks.list_tasks() else {
            return;
        };
        // Process oldest first inside a queue
        all_tasks.sort_by_key(|t| t.created_at);

        let queue_tasks: Vec<_> = all_tasks
            .into_iter()
            .filter(|t| t.queue_id.as_deref() == Some(queue_id))
            .collect();

        let active_in_queue = queue_tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::Running | TaskStatus::Waiting))
            .count();

        let queued_candidates: Vec<_> = queue_tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .map(|t| t.id.clone())
            .collect();

        let slots = queue.max_concurrent.max(1).saturating_sub(active_in_queue);
        let mut launched = 0usize;
        for tid in queued_candidates.into_iter().take(slots) {
            if self.tasks.start_task(&tid).await.is_ok() {
                launched += 1;
            }
        }

        if active_in_queue > 0 || launched > 0 {
            let mut act = self.had_activity.lock().expect("had_activity lock poisoned");
            act.insert(queue_id.to_string());
            return;
        }

        // Queue drained: stop running and trigger post_action ONLY if this run actually executed >= 1 task
        let ran_work = {
            let mut running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.remove(queue_id);
            let mut act = self.had_activity.lock().expect("had_activity lock poisoned");
            act.remove(queue_id)
        };
        self.emit_queues();

        if ran_work && queue.post_action != PostQueueAction::None {
            let _ = self.events.send(EngineEvent::PostQueueActionTriggered {
                queue_id: queue.id,
                action: queue.post_action,
            });
        }
    }

    async fn advance_all_running(&self) {
        let active_ids: Vec<String> = {
            let running = self
                .running_queues
                .lock()
                .expect("running_queues lock poisoned");
            running.iter().cloned().collect()
        };
        for qid in active_ids {
            self.advance_queue(&qid).await;
        }
    }

    /// Spawns background observer advancing running queues on task lifecycle changes and firing daily HH:MM schedules.
    pub fn spawn_scheduler(
        self: &Arc<Self>,
        mut stop_rx: watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        let svc = Arc::clone(self);
        let mut event_rx = self.events.subscribe();

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(15));
            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    ev = event_rx.recv() => {
                        match ev {
                            Ok(EngineEvent::TaskCompleted { task })
                            | Ok(EngineEvent::TaskFailed { task, .. }) => {
                                if let Some(qid) = task.queue_id {
                                    svc.advance_queue(&qid).await;
                                }
                            }
                            Ok(EngineEvent::TaskUpdated { task }) => {
                                // Advance if a task in a running queue was paused or unassigned
                                if matches!(task.status, TaskStatus::Paused | TaskStatus::Failed) {
                                    svc.advance_all_running().await;
                                }
                            }
                            Ok(EngineEvent::TaskRemoved { .. }) => {
                                svc.advance_all_running().await;
                            }
                            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                            Err(broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    _ = ticker.tick() => {
                        svc.check_schedules().await;
                    }
                }
            }
        })
    }

    async fn check_schedules(self: &Arc<Self>) {
        let now = Local::now();
        let now_hhmm = now.format("%H:%M").to_string();
        let date_hhmm = now.format("%Y-%m-%d %H:%M").to_string();
        let Ok(queues) = self.list_queues() else {
            return;
        };

        for q in queues {
            if !q.schedule_enabled {
                continue;
            }
            if q.start_time_hhmm.as_deref() == Some(now_hhmm.as_str()) && !q.is_running {
                let key = format!("start:{}", q.id);
                if self.should_fire_once(&key, &date_hhmm) {
                    let _ = self.start_queue(&q.id).await;
                }
            }
            if q.stop_time_hhmm.as_deref() == Some(now_hhmm.as_str()) && q.is_running {
                let key = format!("stop:{}", q.id);
                if self.should_fire_once(&key, &date_hhmm) {
                    let _ = self.stop_queue(&q.id).await;
                }
            }
        }
    }

    fn should_fire_once(&self, key: &str, date_hhmm: &str) -> bool {
        let mut map = self
            .last_trigger_minute
            .lock()
            .expect("last_trigger_minute lock poisoned");
        should_fire_once_at(&mut map, key, date_hhmm)
    }

    fn emit_queues(&self) {
        if let Ok(queues) = self.list_queues() {
            let _ = self.events.send(EngineEvent::QueuesUpdated { queues });
        }
    }
}
