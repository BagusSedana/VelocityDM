use crate::error::CoreError;
use crate::file_writer::sanitize_filename;
use crate::models::{MediaFormat, RemoteFile};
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

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MEDIA_SITE_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "bilibili.com",
    "www.bilibili.com",
    "b23.tv",
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "vimeo.com",
    "www.vimeo.com",
    "tiktok.com",
    "www.tiktok.com",
    "vm.tiktok.com",
    "twitch.tv",
    "www.twitch.tv",
    "clips.twitch.tv",
    "dailymotion.com",
    "www.dailymotion.com",
    "dai.ly",
    "facebook.com",
    "www.facebook.com",
    "fb.watch",
    "instagram.com",
    "www.instagram.com",
    "x.com",
    "www.x.com",
    "twitter.com",
    "www.twitter.com",
    "reddit.com",
    "www.reddit.com",
    "v.redd.it",
    "rumble.com",
    "www.rumble.com",
    "bandcamp.com",
    "mixcloud.com",
    "www.mixcloud.com",
    "ted.com",
    "www.ted.com",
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
                "yt-dlp is not installed yet. Open Options -> Media & mirrors and click 'Install yt-dlp' (1-click setup)."
                    .to_string(),
            )
        })
    }
}

fn append_safe_headers(cmd: &mut Command, headers: &BTreeMap<String, String>) {
    for (k, v) in headers {
        let key = k.trim();
        let val = v.trim();
        if key.is_empty()
            || val.is_empty()
            || key.contains(['\r', '\n', ':'])
            || val.contains(['\r', '\n'])
        {
            continue;
        }
        cmd.arg("--add-header").arg(format!("{key}:{val}"));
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
        let lower_host = host.to_ascii_lowercase();
        MEDIA_SITE_HOSTS.iter().any(|h| {
            lower_host == *h || lower_host.ends_with(&format!(".{h}"))
        })
    }

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let bin = self.resolve_ytdlp()?;
        let mut cmd = Command::new(bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args(["--dump-single-json", "--no-playlist", "--no-warnings"]);
        append_safe_headers(&mut cmd, headers);
        cmd.arg("--")
            .arg(url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let out = cmd.output().await?;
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
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        cmd.args([
            "--newline",
            "--no-playlist",
            "--no-warnings",
            "--force-overwrites",
            "--print",
            "after_move:VDM_FINAL:%(filepath)s",
            "--progress-template",
            "download:VDM_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress._percent_str)s",
        ]);

        let ffmpeg_bin = find_binary("ffmpeg", self.app_data_dir.as_deref());
        if matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a)
            && ffmpeg_bin.is_none()
        {
            return Err(CoreError::Other(
                "MP3/M4A audio extraction requires ffmpeg. Install ffmpeg (Windows: 'winget install Gyan.FFmpeg', macOS: 'brew install ffmpeg') or place ffmpeg in VelocityDM's bin folder."
                    .to_string(),
            ));
        }

        if let Some(ffmpeg) = ffmpeg_bin {
            if let Some(dir) = ffmpeg.parent() {
                cmd.arg("--ffmpeg-location").arg(dir);
            }
        }

        match req.media_format {
            MediaFormat::AudioMp3 => {
                cmd.args([
                    "-x",
                    "--audio-format",
                    "mp3",
                    "--audio-quality",
                    "0",
                    "--embed-metadata",
                ]);
            }
            MediaFormat::AudioM4a => {
                cmd.args([
                    "-x",
                    "--audio-format",
                    "m4a",
                    "--audio-quality",
                    "0",
                    "--embed-metadata",
                ]);
            }
            MediaFormat::Video1080p => {
                cmd.args([
                    "-f",
                    "bestvideo[height<=1080]+bestaudio/best[height<=1080]/best",
                    "--merge-output-format",
                    "mp4",
                ]);
            }
            MediaFormat::Video720p => {
                cmd.args([
                    "-f",
                    "bestvideo[height<=720]+bestaudio/best[height<=720]/best",
                    "--merge-output-format",
                    "mp4",
                ]);
            }
            MediaFormat::VideoBest => {
                cmd.args([
                    "-f",
                    "bestvideo+bestaudio/best",
                    "--merge-output-format",
                    "mp4",
                ]);
            }
            MediaFormat::Auto => {
                if let Some(ext) = req
                    .target_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                {
                    if matches!(ext.as_str(), "mp4" | "mkv" | "webm") {
                        cmd.args(["--merge-output-format", &ext]);
                    }
                }
            }
        }

        let rate_limit = req.speed_limiter.effective_limit_bps();
        if rate_limit > 0 {
            cmd.args(["--limit-rate", &rate_limit.to_string()]);
        }

        append_safe_headers(&mut cmd, &req.headers);

        cmd.arg("-o")
            .arg(&req.target_path)
            .arg("--")
            .arg(&req.url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| CoreError::Other("failed to capture yt-dlp stdout".into()))?;
        let stderr = child.stderr.take();
        let stderr_handle = tokio::spawn(async move {
            let mut buf = String::new();
            if let Some(se) = stderr {
                let mut reader = BufReader::new(se).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if buf.len() < 4096 {
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(&line);
                    }
                }
            }
            buf
        });

        let mut reader = BufReader::new(stdout);
        let mut line_buf = Vec::new();
        let mut cancel_rx = req.cancel_rx.clone();
        let mut reported_final_path: Option<PathBuf> = None;

        loop {
            line_buf.clear();
            let bytes_read = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
                res = reader.read_until(b'\n', &mut line_buf) => res?,
            };
            if bytes_read == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&line_buf);
            let trimmed = line.trim();

            if let Some(path_str) = trimmed.strip_prefix("VDM_FINAL:") {
                let p = path_str.trim();
                if !p.is_empty() {
                    reported_final_path = Some(PathBuf::from(p));
                }
                continue;
            }

            if let Some(report) = parse_structured_progress(trimmed) {
                (req.on_progress)(report);
            } else if parse_ytdlp_percent(trimmed).is_some() {
                // Unknown byte size in fallback percentage output: never fabricate fake byte counts
                (req.on_progress)(ProgressReport {
                    downloaded_bytes: 0,
                    total_size: None,
                    speed_bps: 0,
                    eta_seconds: None,
                    supports_range: false,
                    segments: vec![],
                });
            }
        }

        let status = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(CoreError::Cancelled);
                }
                child.wait().await?
            }
            st = child.wait() => st?,
        };
        let stderr_text = stderr_handle.await.unwrap_or_default();

        if !status.success() {
            let detail = if stderr_text.trim().is_empty() {
                format!("yt-dlp exited with status {status}")
            } else {
                format!("yt-dlp exited with status {status}: {}", stderr_text.trim())
            };
            return Err(CoreError::Other(detail));
        }

        // Resolve the actual produced media file (handles container merges like .mp4 -> .mkv/.webm)
        let actual_path = reported_final_path
            .filter(|p| p.is_file() && std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) > 0)
            .unwrap_or_else(|| req.target_path.clone());

        let final_size = std::fs::metadata(&actual_path)
            .map(|m| m.len())
            .unwrap_or(0);
        if final_size == 0 {
            return Err(CoreError::Other(
                "yt-dlp finished without producing a non-empty media file".to_string(),
            ));
        }

        // Remove the unused 0-byte placeholder if yt-dlp wrote a merged file under another extension
        let resolved_final_path = if actual_path != req.target_path {
            if let Ok(md) = std::fs::metadata(&req.target_path) {
                if md.len() == 0 {
                    let _ = std::fs::remove_file(&req.target_path);
                }
            }
            Some(actual_path)
        } else {
            None
        };

        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_size,
            total_size: Some(final_size),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: final_size,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: resolved_final_path,
        })
    }
}

fn parse_opt_u64(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NA") || trimmed.eq_ignore_ascii_case("None") {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as u64)
}

fn parse_structured_progress(line: &str) -> Option<ProgressReport> {
    let body = line.strip_prefix("VDM_PROG|")?;
    let parts: Vec<&str> = body.split('|').collect();
    if parts.len() < 5 {
        return None;
    }
    let downloaded_bytes = parse_opt_u64(parts[0]).unwrap_or(0);
    let total_size = parse_opt_u64(parts[1]).or_else(|| parse_opt_u64(parts[2]));
    let speed_bps = parse_opt_u64(parts[3]).unwrap_or(0);
    let eta_seconds = parse_opt_u64(parts[4]);

    Some(ProgressReport {
        downloaded_bytes,
        total_size,
        speed_bps,
        eta_seconds,
        supports_range: false,
        segments: vec![],
    })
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
