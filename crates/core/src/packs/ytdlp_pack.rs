use crate::error::CoreError;
use crate::file_writer::sanitize_filename;
use crate::models::{RemoteFile, SegmentState, SegmentStatus};
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult, ProgressReport};
use crate::platform::find_binary;
use async_trait::async_trait;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use url::Url;

const MEDIA_SITE_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "youtu.be",
    "bilibili.com",
    "www.bilibili.com",
    "b23.tv",
    "vimeo.com",
    "tiktok.com",
    "www.tiktok.com",
    "twitch.tv",
    "www.twitch.tv",
];

pub struct YtDlpPack {
    app_data_dir: Option<PathBuf>,
}

impl YtDlpPack {
    pub fn new(app_data_dir: Option<PathBuf>) -> Self {
        Self { app_data_dir }
    }

    fn resolve_ytdlp(&self) -> Result<PathBuf, CoreError> {
        find_binary("yt-dlp", self.app_data_dir.as_deref()).ok_or_else(|| {
            CoreError::Other(
                "yt-dlp binary not found. Install yt-dlp on PATH or place yt-dlp.exe in VelocityDM's bin folder."
                    .to_string(),
            )
        })
    }
}

#[async_trait]
impl DownloadPack for YtDlpPack {
    fn id(&self) -> &'static str {
        "ytdlp"
    }

    fn priority(&self) -> u32 {
        30
    }

    fn matches(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url.trim()) else {
            return false;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return false;
        }
        let Some(host) = parsed.host_str() else {
            return false;
        };
        MEDIA_SITE_HOSTS
            .iter()
            .any(|h| host.eq_ignore_ascii_case(h))
    }

    async fn probe(
        &self,
        url: &str,
        _headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let bin = self.resolve_ytdlp()?;
        let out = Command::new(bin)
            .args(["--dump-single-json", "--no-playlist", "--no-warnings", url])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(CoreError::Other(format!("yt-dlp probe failed: {err}")));
        }

        let json: Value = serde_json::from_slice(&out.stdout)?;
        let title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("video");
        let ext = json.get("ext").and_then(|v| v.as_str()).unwrap_or("mp4");
        let size = json
            .get("filesize")
            .or_else(|| json.get("filesize_approx"))
            .and_then(|v| v.as_u64());

        Ok(RemoteFile {
            url: url.to_string(),
            final_url: url.to_string(),
            filename: sanitize_filename(&format!("{title}.{ext}")),
            file_size: size,
            supports_range: false,
            etag: None,
            last_modified: None,
            content_type: Some("video/mp4".to_string()),
        })
    }

    async fn run_download(&self, req: DownloadRequest) -> Result<DownloadResult, CoreError> {
        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }

        let bin = self.resolve_ytdlp()?;
        let mut cmd = Command::new(bin);
        cmd.args(["--newline", "--no-playlist", "--no-warnings", "-o"])
            .arg(&req.target_path)
            .arg(&req.url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| CoreError::Other("failed to capture yt-dlp stdout".into()))?;
        let mut lines = BufReader::new(stdout).lines();
        let mut cancel_rx = req.cancel_rx.clone();

        loop {
            let line_opt = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        let _ = child.kill().await;
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
                l = lines.next_line() => l?,
            };
            let Some(line) = line_opt else { break };
            if let Some(pct) = parse_ytdlp_percent(&line) {
                let current = (pct * 10.0) as u64;
                (req.on_progress)(ProgressReport {
                    downloaded_bytes: current,
                    total_size: Some(1000),
                    speed_bps: 0,
                    eta_seconds: None,
                    supports_range: false,
                    segments: vec![SegmentState {
                        index: 0,
                        start: 0,
                        current,
                        end: 999,
                        status: SegmentStatus::Receiving,
                        speed_bps: 0,
                    }],
                });
            }
        }

        let status = child.wait().await?;
        if !status.success() {
            return Err(CoreError::Other(format!(
                "yt-dlp exited with status {status}"
            )));
        }

        let final_size = std::fs::metadata(&req.target_path)
            .map(|m| m.len())
            .unwrap_or(0);
        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_size,
            total_size: Some(final_size),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![SegmentState {
                index: 0,
                start: 0,
                current: final_size,
                end: final_size.saturating_sub(1),
                status: SegmentStatus::Finished,
                speed_bps: 0,
            }],
        });

        Ok(DownloadResult {
            total_bytes: final_size,
            supports_range: false,
            etag: None,
            last_modified: None,
        })
    }
}

pub fn parse_ytdlp_percent(line: &str) -> Option<f64> {
    if !line.contains("[download]") {
        return None;
    }
    let pct_idx = line.find('%')?;
    let before = line[..pct_idx].trim();
    let num_str = before.split_whitespace().last()?;
    num_str.parse::<f64>().ok()
}
