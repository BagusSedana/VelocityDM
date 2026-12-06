use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type TaskId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Waiting,
    Queued,
    Running,
    Paused,
    Completed,
    Failed,
}

impl TaskStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskStatus::Waiting => "waiting",
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Paused => "paused",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed => "failed",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "waiting" => TaskStatus::Waiting,
            "queued" => TaskStatus::Queued,
            "running" => TaskStatus::Running,
            "paused" => TaskStatus::Paused,
            "completed" => TaskStatus::Completed,
            "failed" => TaskStatus::Failed,
            _ => TaskStatus::Paused,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SegmentStatus {
    Idle,
    Connecting,
    Receiving,
    Finished,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentState {
    pub index: usize,
    pub start: u64,
    pub current: u64,
    pub end: u64,
    pub status: SegmentStatus,
    pub speed_bps: u64,
}

impl SegmentState {
    pub fn downloaded_bytes(&self) -> u64 {
        self.current.saturating_sub(self.start)
    }

    pub fn total_bytes(&self) -> u64 {
        if self.end < self.start {
            0
        } else {
            self.end - self.start + 1
        }
    }

    pub fn remaining_bytes(&self) -> u64 {
        if self.current > self.end {
            0
        } else {
            self.end - self.current + 1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictPolicy {
    Ask,
    AutoRename,
    OverwriteToTrash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChecksumAlgorithm {
    Sha256,
    Md5,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub url: String,
    pub final_url: String,
    pub filename: String,
    pub file_size: Option<u64>,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub folder_template: String,
    pub is_builtin: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: TaskId,
    pub url: String,
    pub referer_url: Option<String>,
    pub filename: String,
    pub output_folder: PathBuf,
    pub category_id: String,
    pub pack_id: String,
    pub status: TaskStatus,
    pub total_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub connections: u8,
    pub headers: BTreeMap<String, String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub error_message: Option<String>,
    pub checksums: BTreeMap<ChecksumAlgorithm, String>,
    pub description: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
    #[serde(default)]
    pub segments: Vec<SegmentState>,
}

impl Task {
    pub fn target_path(&self) -> PathBuf {
        self.output_folder.join(&self.filename)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTaskOptions {
    pub url: String,
    #[serde(default)]
    pub referer_url: Option<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub output_folder: Option<PathBuf>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub connections: Option<u8>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub conflict_policy: Option<ConflictPolicy>,
    #[serde(default = "default_true")]
    pub start_immediately: bool,
    #[serde(default)]
    pub probed: Option<RemoteFile>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub default_folder: PathBuf,
    pub default_connections: u8,
    pub max_concurrent_downloads: usize,
    pub conflict_policy: ConflictPolicy,
    pub speed_limit_bps: u64,
    pub theme: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_folder = dirs::download_dir().unwrap_or_else(|| PathBuf::from("Downloads"));
        Self {
            default_folder,
            default_connections: 8,
            max_concurrent_downloads: 3,
            conflict_policy: ConflictPolicy::AutoRename,
            speed_limit_bps: 0,
            theme: "system".to_string(),
        }
    }
}
