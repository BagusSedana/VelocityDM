pub mod gdrive_pack;
pub mod hls_pack;
pub mod http_pack;
pub mod ytdlp_pack;

use crate::error::CoreError;
use crate::models::{MediaFormat, RemoteFile, SegmentState};
use crate::speed_limiter::CompositeLimiter;
use async_trait::async_trait;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::watch;

#[derive(Debug, Clone)]
pub struct ProgressReport {
    pub downloaded_bytes: u64,
    pub total_size: Option<u64>,
    pub speed_bps: u64,
    pub eta_seconds: Option<u64>,
    pub supports_range: bool,
    pub segments: Vec<SegmentState>,
}

pub struct DownloadRequest {
    pub url: String,
    pub target_path: PathBuf,
    pub headers: BTreeMap<String, String>,
    pub connections: u8,
    pub media_format: MediaFormat,
    pub speed_limiter: Arc<CompositeLimiter>,
    pub cancel_rx: watch::Receiver<bool>,
    pub on_progress: Arc<dyn Fn(ProgressReport) + Send + Sync>,
}

#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub total_bytes: u64,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub final_path: Option<PathBuf>,
}

#[async_trait]
pub trait DownloadPack: Send + Sync {
    fn id(&self) -> &'static str;
    fn priority(&self) -> u32;
    fn matches(&self, url: &str) -> bool;

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError>;

    async fn run_download(&self, req: DownloadRequest) -> Result<DownloadResult, CoreError>;
}
