use crate::error::CoreError;
use crate::file_writer::sanitize_filename;
use crate::models::RemoteFile;
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult, ProgressReport};
use crate::platform::find_binary;
use crate::speed_limiter::EmaSpeedMeter;
use crate::transport::HttpTransport;
use async_trait::async_trait;
use futures_util::StreamExt;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{watch, Semaphore};
use tokio::task::JoinSet;
use url::Url;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct TempFileGuard(Option<PathBuf>);
impl TempFileGuard {
    fn disarm(&mut self) {
        self.0 = None;
    }
}
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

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
        String::from_utf8(buf)
            .map_err(|e| CoreError::Other(format!("invalid UTF-8 playlist: {e}")))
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

fn parse_quoted_attr(attrs: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_media_playlist_uris(text: &str, base: &Url) -> Result<Vec<String>, CoreError> {
    let mut segments = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-KEY:") {
            let method = attrs
                .split(',')
                .find_map(|p| p.trim().strip_prefix("METHOD="))
                .map(|m| m.trim().to_ascii_uppercase())
                .unwrap_or_default();
            if !method.is_empty() && method != "NONE" {
                return Err(CoreError::Other(format!(
                    "Encrypted HLS stream (#EXT-X-KEY METHOD={method}) is not supported yet"
                )));
            }
            continue;
        }
        if line.starts_with("#EXT-X-BYTERANGE:") {
            return Err(CoreError::Other(
                "HLS #EXT-X-BYTERANGE playlists are not supported yet".to_string(),
            ));
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = parse_quoted_attr(attrs, "URI") {
                let resolved = base
                    .join(&uri)
                    .map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
                segments.push(resolved.to_string());
            }
            continue;
        }
        if line.starts_with('#') {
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

        // Stream each segment to disk in a temporary parts directory instead of buffering GBs in RAM
        let parts_dir = PathBuf::from(format!("{}.hls_parts", req.target_path.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&parts_dir);
        std::fs::create_dir_all(&parts_dir)?;
        let _parts_guard = TempDirGuard(parts_dir.clone());

        let (internal_cancel_tx, internal_cancel_rx) = watch::channel(false);
        let bridge_cancel_tx = internal_cancel_tx.clone();
        let mut ext_cancel_rx = req.cancel_rx.clone();
        let bridge_handle = tokio::spawn(async move {
            loop {
                if *ext_cancel_rx.borrow() {
                    let _ = bridge_cancel_tx.send(true);
                    break;
                }
                if ext_cancel_rx.changed().await.is_err() {
                    break;
                }
            }
        });

        let mut join_set: JoinSet<Result<(), CoreError>> = JoinSet::new();
        for (idx, seg_url) in seg_urls.into_iter().enumerate() {
            let sem = Arc::clone(&sem);
            let transport = Arc::clone(&self.transport);
            let headers = req.headers.clone();
            let limiter = Arc::clone(&req.speed_limiter);
            let mut crx = internal_cancel_rx.clone();
            let dl_counter = Arc::clone(&downloaded_bytes);
            let seg_counter = Arc::clone(&completed_segs);
            let on_progress = Arc::clone(&req.on_progress);
            let meter = Arc::clone(&meter);
            let part_path = parts_dir.join(format!("seg_{idx:06}.part"));

            join_set.spawn(async move {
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

                let mut out_file = tokio::fs::File::create(&part_path).await?;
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
                    if *crx.borrow() {
                        return Err(CoreError::Cancelled);
                    }
                    out_file.write_all(&chunk).await?;
                    dl_counter.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                }
                out_file.flush().await?;

                let done_segs = seg_counter.fetch_add(1, Ordering::SeqCst) + 1;
                let total_dl = dl_counter.load(Ordering::Relaxed);
                let est_total = if done_segs > 0 {
                    Some((total_dl as f64 / done_segs as f64 * total_segs as f64) as u64)
                } else {
                    None
                };
                let (speed_bps, eta_seconds) = meter.lock().await.sample(total_dl, est_total);

                // Emit continuous byte-accurate progress (segments empty so UI renders real bytes)
                (on_progress)(ProgressReport {
                    downloaded_bytes: total_dl,
                    total_size: est_total,
                    speed_bps,
                    eta_seconds,
                    supports_range: false,
                    segments: vec![],
                });

                Ok(())
            });
        }

        let mut first_error: Option<CoreError> = None;
        while let Some(joined) = join_set.join_next().await {
            match joined {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_error.is_none() {
                        first_error = Some(e);
                    }
                    let _ = internal_cancel_tx.send(true);
                    join_set.abort_all();
                }
                Err(je) if !je.is_cancelled() => {
                    if first_error.is_none() {
                        first_error = Some(CoreError::Other(je.to_string()));
                    }
                    let _ = internal_cancel_tx.send(true);
                    join_set.abort_all();
                }
                Err(_) => {}
            }
        }
        bridge_handle.abort();

        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }
        if let Some(err) = first_error {
            return Err(err);
        }

        // Stream-assemble temp segment files sequentially with bounded memory (64 KiB buffer)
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

        let raw_out = if ffmpeg_bin.is_some() {
            req.target_path.with_extension("hls_tmp.ts")
        } else {
            req.target_path.clone()
        };
        let mut raw_guard = TempFileGuard(if ffmpeg_bin.is_some() {
            Some(raw_out.clone())
        } else {
            None
        });

        let parts_dir_asm = parts_dir.clone();
        let raw_out_asm = raw_out.clone();
        let asm_cancel_rx = req.cancel_rx.clone();
        let mut final_bytes = tokio::task::spawn_blocking(move || -> Result<u64, CoreError> {
            let mut out = BufWriter::with_capacity(64 * 1024, File::create(&raw_out_asm)?);
            let mut total_written = 0u64;
            for idx in 0..total_segs {
                if *asm_cancel_rx.borrow() {
                    return Err(CoreError::Cancelled);
                }
                let p = parts_dir_asm.join(format!("seg_{idx:06}.part"));
                let mut src = BufReader::with_capacity(64 * 1024, File::open(&p)?);
                total_written += std::io::copy(&mut src, &mut out)?;
            }
            out.flush()?;
            out.get_ref().sync_all()?;
            Ok(total_written)
        })
        .await
        .map_err(|e| CoreError::Other(e.to_string()))??;

        if let Some(ffmpeg) = ffmpeg_bin {
            let mut cmd = Command::new(ffmpeg);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.args(["-y", "-i"])
                .arg(&raw_out)
                .args(["-c", "copy"])
                .arg(&req.target_path)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);

            let mut child = cmd.spawn()?;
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
            if !status.success() {
                return Err(CoreError::Other(format!(
                    "ffmpeg remux failed with status {status}"
                )));
            }
            final_bytes = std::fs::metadata(&req.target_path)?.len();
        } else {
            raw_guard.disarm();
        }

        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_bytes,
            total_size: Some(final_bytes),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: final_bytes,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: None,
        })
    }
}
