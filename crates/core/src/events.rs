use crate::models::{
    Category, DownloadQueue, PostQueueAction, SegmentState, Task, TaskId, TaskStatus,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    #[serde(rename_all = "camelCase")]
    TaskAdded { task: Task },

    #[serde(rename_all = "camelCase")]
    TaskUpdated { task: Task },

    #[serde(rename_all = "camelCase")]
    TaskProgress {
        task_id: TaskId,
        status: TaskStatus,
        downloaded_bytes: u64,
        total_size: Option<u64>,
        speed_bps: u64,
        eta_seconds: Option<u64>,
        segments: Vec<SegmentState>,
    },

    #[serde(rename_all = "camelCase")]
    TaskCompleted { task: Task },

    #[serde(rename_all = "camelCase")]
    TaskFailed { task: Task, error: String },

    #[serde(rename_all = "camelCase")]
    TaskRemoved { task_id: TaskId },

    #[serde(rename_all = "camelCase")]
    CategoriesUpdated { categories: Vec<Category> },

    #[serde(rename_all = "camelCase")]
    QueuesUpdated { queues: Vec<DownloadQueue> },

    #[serde(rename_all = "camelCase")]
    BridgeStatusChanged {
        listening_port: Option<u16>,
        connected_clients: usize,
    },

    #[serde(rename_all = "camelCase")]
    PostQueueActionTriggered {
        queue_id: String,
        action: PostQueueAction,
    },
}
