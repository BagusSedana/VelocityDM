use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PostQueueAction {
    #[default]
    None,
    ExitApp,
    Sleep,
    Hibernate,
    Shutdown,
}

impl PostQueueAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            PostQueueAction::None => "none",
            PostQueueAction::ExitApp => "exitApp",
            PostQueueAction::Sleep => "sleep",
            PostQueueAction::Hibernate => "hibernate",
            PostQueueAction::Shutdown => "shutdown",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "exitApp" => PostQueueAction::ExitApp,
            "sleep" => PostQueueAction::Sleep,
            "hibernate" => PostQueueAction::Hibernate,
            "shutdown" => PostQueueAction::Shutdown,
            _ => PostQueueAction::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MediaFormat {
    #[default]
    Auto,
    VideoBest,
    Video1080p,
    Video720p,
    AudioMp3,
    AudioM4a,
}

impl MediaFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            MediaFormat::Auto => "auto",
            MediaFormat::VideoBest => "videoBest",
            MediaFormat::Video1080p => "video1080p",
            MediaFormat::Video720p => "video720p",
            MediaFormat::AudioMp3 => "audioMp3",
            MediaFormat::AudioM4a => "audioM4a",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "videoBest" => MediaFormat::VideoBest,
            "video1080p" => MediaFormat::Video1080p,
            "video720p" => MediaFormat::Video720p,
            "audioMp3" => MediaFormat::AudioMp3,
            "audioM4a" => MediaFormat::AudioM4a,
            _ => MediaFormat::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SecurityStatus {
    #[default]
    Pending,
    Scanning,
    Clean,
    Warning,
    Malicious,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityReport {
    pub status: SecurityStatus,
    pub sha256: Option<String>,
    pub magic_type: Option<String>,
    pub spoofing_detected: bool,
    pub suspicious_filename: bool,
    pub reputation_checked: bool,
    pub reputation_source: Option<String>,
    pub reputation_hits: u32,
    pub av_scanned: bool,
    pub av_engine: Option<String>,
    pub summary: String,
    pub scan_duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolchainStatus {
    pub ytdlp_path: Option<String>,
    pub ffmpeg_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadQueue {
    pub id: String,
    pub name: String,
    pub max_concurrent: usize,
    pub schedule_enabled: bool,
    pub start_time_hhmm: Option<String>,
    pub stop_time_hhmm: Option<String>,
    pub post_action: PostQueueAction,
    #[serde(default)]
    pub is_running: bool,
    pub is_builtin: bool,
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
    #[serde(default)]
    pub queue_id: Option<String>,
    pub pack_id: String,
    #[serde(default)]
    pub media_format: MediaFormat,
    pub status: TaskStatus,
    pub total_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    #[serde(default)]
    pub speed_limit_bps: u64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub connections: u8,
    pub headers: BTreeMap<String, String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub error_message: Option<String>,
    pub checksums: BTreeMap<ChecksumAlgorithm, String>,
    #[serde(default)]
    pub security_report: Option<SecurityReport>,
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
    pub queue_id: Option<String>,
    #[serde(default)]
    pub media_format: Option<MediaFormat>,
    #[serde(default)]
    pub connections: Option<u8>,
    #[serde(default)]
    pub speed_limit_bps: Option<u64>,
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

fn default_pairing_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes = *Uuid::new_v4().as_bytes();
    let chars: String = bytes[..8]
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!("VDM-{}-{}", &chars[..4], &chars[4..8])
}

fn default_bridge_token() -> String {
    format!("vdm_{}", Uuid::new_v4().simple())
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
    #[serde(default)]
    pub clipboard_monitor_enabled: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray_on_close: bool,
    #[serde(default)]
    pub github_mirror_prefix: String,
    #[serde(default = "default_true")]
    pub browser_bridge_enabled: bool,
    #[serde(default = "default_pairing_code")]
    pub pairing_code: String,
    #[serde(default = "default_bridge_token")]
    pub bridge_token: String,
    #[serde(default = "default_true")]
    pub security_scan_enabled: bool,
    #[serde(default = "default_true")]
    pub security_hash_lookup_enabled: bool,
    #[serde(default = "default_true")]
    pub security_deep_av_for_executables: bool,
    #[serde(default)]
    pub virustotal_api_key: String,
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
            theme: "dark".to_string(),
            clipboard_monitor_enabled: false,
            minimize_to_tray_on_close: true,
            github_mirror_prefix: String::new(),
            browser_bridge_enabled: true,
            pairing_code: default_pairing_code(),
            bridge_token: default_bridge_token(),
            security_scan_enabled: true,
            security_hash_lookup_enabled: true,
            security_deep_av_for_executables: true,
            virustotal_api_key: String::new(),
        }
    }
}
