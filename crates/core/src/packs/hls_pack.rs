use crate::error::CoreError;
use crate::file_writer::sanitize_filename;
use crate::models::{RemoteFile, SegmentState, SegmentStatus};
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult, ProgressReport};
use crate::platform::find_binary;
use crate::speed_limiter::EmaSpeedMeter;
use crate::transport::HttpTransport;
use async_trait::async_trait;
use futures_util::StreamExt;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::Semaphore;
use url::Url;

pub struct HlsPack {
    transport: Arc<dyn HttpTransport>,
    app_data_dir: Option<PathBuf>,
}

impl HlsPack {
    pub fn new(transport: Arc<dyn HttpTransport>, app_data_dir: Option<PathBuf>) -> Self {
        Self {
            transport,
            app_data_dir,
        }
    }

    async fn fetch_text(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<String, CoreError> {
        let mut resp = self.transport.open_stream(url, headers, None).await?;
        let mut buf = Vec::new();
        while let Some(chunk) = resp.stream.next().await {
            let b = chunk?;
            buf.extend_from_slice(&b);
            if buf.len() > 8 * 1024 * 1024 {
                return Err(CoreError::Other("HLS playlist exceeds 8 MiB limit".into()));
            }
        }
        String::from_utf8(buf).map_err(|e| CoreError::Other(format!("invalid UTF-8 playlist: {e}")))
    }

    async fn resolve_media_segments(
        &self,
        playlist_url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, CoreError> {
        let text = self.fetch_text(playlist_url, headers).await?;
        let base = Url::parse(playlist_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;

        // Check if master playlist (#EXT-X-STREAM-INF) -> pick highest bandwidth variant
        if text.contains("#EXT-X-STREAM-INF") {
            let mut best: Option<(u64, String)> = None;
            let lines: Vec<&str> = text.lines().map(str::trim).collect();
            for i in 0..lines.len() {
                if let Some(attrs) = lines[i].strip_prefix("#EXT-X-STREAM-INF:") {
                    let bw = parse_bandwidth(attrs).unwrap_or(0);
                    if let Some(uri) = lines
                        .iter()
                        .skip(i + 1)
                        .find(|l| !l.is_empty() && !l.starts_with('#'))
                    {
                        if best.as_ref().map(|(b, _)| bw >= *b).unwrap_or(true) {
                            let resolved = base
                                .join(uri)
                                .map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
                            best = Some((bw, resolved.to_string()));
                        }
                    }
                }
            }
            if let Some((_, variant_url)) = best {
                let media_text = self.fetch_text(&variant_url, headers).await?;
                let media_base =
                    Url::parse(&variant_url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
                return parse_media_playlist_uris(&media_text, &media_base);
            }
        }

        parse_media_playlist_uris(&text, &base)
    }
}

fn parse_bandwidth(attrs: &str) -> Option<u64> {
    for part in attrs.split(',') {
        if let Some(val) = part.trim().strip_prefix("BANDWIDTH=") {
            return val.trim().parse::<u64>().ok();
        }
    }
    None
}

fn parse_media_playlist_uris(text: &str, base: &Url) -> Result<Vec<String>, CoreError> {
    let mut segments = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let resolved = base
            .join(line)
            .map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        segments.push(resolved.to_string());
    }
    if segments.is_empty() {
        return Err(CoreError::Other(
            "HLS playlist contains no downloadable media segments".to_string(),
        ));
    }
    Ok(segments)
}

#[async_trait]
impl DownloadPack for HlsPack {
    fn id(&self) -> &'static str {
        "hls"
    }

    fn priority(&self) -> u32 {
        20
    }

    fn matches(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url.trim()) else {
            return false;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return false;
        }
        parsed.path().to_ascii_lowercase().ends_with(".m3u8")
    }

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let _segments = self.resolve_media_segments(url, headers).await?;
        let parsed = Url::parse(url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let raw_stem = parsed
            .path_segments()
            .and_then(|s| s.rev().find(|p| !p.is_empty()))
            .unwrap_or("stream.m3u8");
        let stem = raw_stem
            .strip_suffix(".m3u8")
            .or_else(|| raw_stem.strip_suffix(".M3U8"))
            .unwrap_or(raw_stem);
        let ext = if find_binary("ffmpeg", self.app_data_dir.as_deref()).is_some() {
            "mp4"
        } else {
            "ts"
        };
        Ok(RemoteFile {
            url: url.to_string(),
            final_url: url.to_string(),
            filename: sanitize_filename(&format!("{stem}.{ext}")),
            file_size: None,
            supports_range: false,
            etag: None,
            last_modified: None,
            content_type: Some("video/mp2t".to_string()),
        })
    }

    async fn run_download(&self, req: DownloadRequest) -> Result<DownloadResult, CoreError> {
        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }

        let mut cancel_rx = req.cancel_rx.clone();
        let seg_urls = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(CoreError::Cancelled),
            res = self.resolve_media_segments(&req.url, &req.headers) => res?,
        };

        let total_segs = seg_urls.len();
        let concurrency = (req.connections as usize).clamp(1, 16);
        let sem = Arc::new(Semaphore::new(concurrency));
        let downloaded_bytes = Arc::new(AtomicU64::new(0));
        let completed_segs = Arc::new(AtomicU64::new(0));
        let meter = Arc::new(tokio::sync::Mutex::new(EmaSpeedMeter::new(0)));

        let mut handles = Vec::with_capacity(total_segs);
        for (idx, seg_url) in seg_urls.into_iter().enumerate() {
            let sem = Arc::clone(&sem);
            let transport = Arc::clone(&self.transport);
            let headers = req.headers.clone();
            let limiter = Arc::clone(&req.speed_limiter);
            let mut crx = req.cancel_rx.clone();
            let dl_counter = Arc::clone(&downloaded_bytes);
            let seg_counter = Arc::clone(&completed_segs);
            let on_progress = Arc::clone(&req.on_progress);
            let meter = Arc::clone(&meter);

            handles.push(tokio::spawn(async move {
                let _permit = tokio::select! {
                    biased;
                    _ = crx.changed() => return Err(CoreError::Cancelled),
                    p = sem.acquire_owned() => p.map_err(|_| CoreError::Cancelled)?,
                };
                if *crx.borrow() {
                    return Err(CoreError::Cancelled);
                }

                let mut resp = tokio::select! {
                    biased;
                    _ = crx.changed() => return Err(CoreError::Cancelled),
                    r = transport.open_stream(&seg_url, &headers, None) => r?,
                };

                let mut data = Vec::new();
                loop {
                    let next = tokio::select! {
                        biased;
                        _ = crx.changed() => {
                            if *crx.borrow() {
                                return Err(CoreError::Cancelled);
                            }
                            continue;
                        }
                        item = resp.stream.next() => item,
                    };
                    let Some(chunk_res) = next else { break };
                    let chunk = chunk_res?;
                    tokio::select! {
                        biased;
                        _ = crx.changed() => return Err(CoreError::Cancelled),
                        _ = limiter.acquire(chunk.len()) => {}
                    }
                    data.extend_from_slice(&chunk);
                    dl_counter.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }

                let done_segs = seg_counter.fetch_add(1, Ordering::SeqCst) + 1;
                let total_dl = dl_counter.load(Ordering::Relaxed);
                let (speed_bps, _) = meter.lock().await.sample(total_dl, None);

                let est_total = if done_segs > 0 {
                    Some((total_dl as f64 / done_segs as f64 * total_segs as f64) as u64)
                } else {
                    None
                };

                (on_progress)(ProgressReport {
                    downloaded_bytes: total_dl,
                    total_size: est_total,
                    speed_bps,
                    eta_seconds: None,
                    supports_range: false,
                    segments: vec![SegmentState {
                        index: 0,
                        start: 0,
                        current: done_segs,
                        end: (total_segs as u64).saturating_sub(1),
                        status: SegmentStatus::Receiving,
                        speed_bps,
                    }],
                });

                Ok::<(usize, Vec<u8>), CoreError>((idx, data))
            }));
        }

        let mut parts: Vec<Option<Vec<u8>>> = vec![None; total_segs];
        for h in handles {
            let (idx, bytes) = h
                .await
                .map_err(|e| CoreError::Other(e.to_string()))??;
            parts[idx] = Some(bytes);
        }

        // Write assembled segments sequentially
        let wants_mp4 = req
            .target_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("mp4"))
            .unwrap_or(false);
        let ffmpeg_bin = if wants_mp4 {
            find_binary("ffmpeg", self.app_data_dir.as_deref())
        } else {
            None
        };

        let target_path = req.target_path.clone();
        let final_bytes = tokio::task::spawn_blocking(move || -> Result<u64, CoreError> {
            let raw_out = if ffmpeg_bin.is_some() {
                target_path.with_extension("hls_tmp.ts")
            } else {
                target_path.clone()
            };

            let mut total_written = 0u64;
            {
                let mut f = File::create(&raw_out)?;
                for part in parts.into_iter().flatten() {
                    f.write_all(&part)?;
                    total_written += part.len() as u64;
                }
                f.sync_all()?;
            }

            if let Some(ffmpeg) = ffmpeg_bin {
                let status = std::process::Command::new(ffmpeg)
                    .args(["-y", "-i"])
                    .arg(&raw_out)
                    .args(["-c", "copy"])
                    .arg(&target_path)
                    .status()?;
                let _ = std::fs::remove_file(&raw_out);
                if !status.success() {
                    return Err(CoreError::Other("ffmpeg remux failed".to_string()));
                }
                total_written = std::fs::metadata(&target_path)?.len();
            }

            Ok(total_written)
        })
        .await
        .map_err(|e| CoreError::Other(e.to_string()))??;

        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_bytes,
            total_size: Some(final_bytes),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![SegmentState {
                index: 0,
                start: 0,
                current: final_bytes,
                end: final_bytes.saturating_sub(1),
                status: SegmentStatus::Finished,
                speed_bps: 0,
            }],
        });

        Ok(DownloadResult {
            total_bytes: final_bytes,
            supports_range: false,
            etag: None,
            last_modified: None,
        })
    }
}
