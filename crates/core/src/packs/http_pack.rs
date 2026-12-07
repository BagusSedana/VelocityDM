use crate::error::CoreError;
use crate::file_writer::{meta_path_for, PositionalFileWriter, ResumeMeta};
use crate::models::{RemoteFile, SegmentState, SegmentStatus};
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult, ProgressReport};
use crate::speed_limiter::EmaSpeedMeter;
use crate::transport::{is_permanent_http_status, validate_content_range, HttpTransport};
use async_trait::async_trait;
use futures_util::StreamExt;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tokio::time::sleep;
use url::Url;

pub const MIN_SPLIT_BYTES: u64 = 512 * 1024; // 512 KiB
const MAX_HTML_SNIFF_BYTES: usize = 256 * 1024; // 256 KiB

const DIRECT_MEDIA_EXTS: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "m4v", "avi", "flv", "mp3", "m4a", "ogg", "wav", "flac", "aac",
    "opus",
];

const NON_HTML_BINARY_EXTS: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "m4v", "avi", "flv", "ts", "mp3", "m4a", "ogg", "wav", "flac",
    "aac", "opus", "zip", "rar", "7z", "tar", "gz", "xz", "zst", "exe", "msi", "iso", "dmg", "pkg",
    "apk", "deb", "rpm", "bin", "pdf", "doc", "docx",
];

fn is_html_content_type(ct: Option<&str>) -> bool {
    let Some(raw) = ct else {
        return false;
    };
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("text/html") || lower.starts_with("application/xhtml+xml")
}

fn url_has_html_ext(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let lower = parsed.path().to_ascii_lowercase();
    lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xhtml")
}

fn url_expects_non_html_file(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let last = parsed
        .path_segments()
        .and_then(|s| s.filter(|p| !p.is_empty()).last())
        .unwrap_or("");
    let Some(ext) = last.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) else {
        return false;
    };
    NON_HTML_BINARY_EXTS.contains(&ext.as_str())
}

fn extract_tag_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = attr_name.to_ascii_lowercase();
    let mut pos = 0;

    while let Some(rel) = lower[pos..].find(&needle) {
        let start = pos + rel;
        let before_ok = start == 0
            || bytes[start - 1].is_ascii_whitespace()
            || bytes[start - 1] == b'<';
        let after_idx = start + needle.len();
        pos = after_idx;
        if !before_ok {
            continue;
        }
        // Skip optional whitespace before '='
        let mut cur = after_idx;
        while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
            cur += 1;
        }
        if cur >= bytes.len() || bytes[cur] != b'=' {
            continue;
        }
        cur += 1;
        while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
            cur += 1;
        }
        if cur >= bytes.len() {
            return None;
        }
        let quote = bytes[cur];
        if quote == b'"' || quote == b'\'' {
            let val_start = cur + 1;
            let rest = &tag[val_start..];
            let end = rest.find(quote as char)?;
            return Some(rest[..end].trim().to_string());
        } else {
            let rest = &tag[cur..];
            let end = rest
                .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                .unwrap_or(rest.len());
            return Some(rest[..end].trim().to_string());
        }
    }
    None
}

fn normalize_candidate_media_url(page_url: &str, raw_src: &str) -> Option<String> {
    let decoded = raw_src
        .trim()
        .replace("&amp;", "&")
        .replace("&#x2F;", "/");
    if decoded.is_empty() {
        return None;
    }
    let lower = decoded.to_ascii_lowercase();
    if lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("javascript:")
    {
        return None;
    }
    let base = Url::parse(page_url).ok()?;
    let mut resolved = base.join(&decoded).ok()?;
    if !matches!(resolved.scheme(), "http" | "https") {
        return None;
    }
    // Strip media playback fragments like `#t=0.1`
    resolved.set_fragment(None);
    let final_str = resolved.to_string();
    if final_str == page_url {
        return None;
    }
    // Do not try to download an HLS playlist as a raw binary via HttpPack
    if resolved.path().to_ascii_lowercase().ends_with(".m3u8") {
        return None;
    }
    Some(final_str)
}

fn url_has_direct_media_ext(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let last = parsed
        .path_segments()
        .and_then(|s| s.filter(|p| !p.is_empty()).last())
        .unwrap_or("");
    let Some(ext) = last.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) else {
        return false;
    };
    DIRECT_MEDIA_EXTS.contains(&ext.as_str())
}

/// Extracts a direct `<source>`, `<video>`, `<audio>`, or `og:video` media URL embedded inside
/// an HTML player wrapper page (e.g. `cdn.vifey.de`, Plyr/HTML5 wrappers).
pub fn extract_html_embedded_media_url(page_url: &str, html: &str) -> Option<String> {
    let mut best_source: Option<String> = None;
    let mut best_video: Option<String> = None;
    let mut best_meta: Option<String> = None;

    let mut rest = html;
    while let Some(open) = rest.find('<') {
        rest = &rest[open..];
        let Some(close) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=close];
        rest = &rest[close + 1..];

        let tag_lower = tag.to_ascii_lowercase();
        if tag_lower.starts_with("<source")
            && tag_lower
                .as_bytes()
                .get(7)
                .map(|b| b.is_ascii_whitespace() || *b == b'>')
                .unwrap_or(false)
        {
            if let Some(src) = extract_tag_attr(tag, "src") {
                if let Some(resolved) = normalize_candidate_media_url(page_url, &src) {
                    let mime = extract_tag_attr(tag, "type")
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if mime.starts_with("video/")
                        || mime.starts_with("audio/")
                        || url_has_direct_media_ext(&resolved)
                    {
                        best_source = Some(resolved);
                        break;
                    }
                }
            }
        } else if (tag_lower.starts_with("<video") || tag_lower.starts_with("<audio"))
            && tag_lower
                .as_bytes()
                .get(6)
                .map(|b| b.is_ascii_whitespace() || *b == b'>')
                .unwrap_or(false)
        {
            if best_video.is_none() {
                if let Some(src) = extract_tag_attr(tag, "src") {
                    if let Some(resolved) = normalize_candidate_media_url(page_url, &src) {
                        best_video = Some(resolved);
                    }
                }
            }
        } else if tag_lower.starts_with("<meta")
            && tag_lower
                .as_bytes()
                .get(5)
                .map(|b| b.is_ascii_whitespace())
                .unwrap_or(false)
        {
            if best_meta.is_none() {
                let prop = extract_tag_attr(tag, "property")
                    .or_else(|| extract_tag_attr(tag, "name"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(
                    prop.as_str(),
                    "og:video" | "og:video:secure_url" | "og:video:url"
                ) {
                    if let Some(content) = extract_tag_attr(tag, "content") {
                        if let Some(resolved) = normalize_candidate_media_url(page_url, &content) {
                            if url_has_direct_media_ext(&resolved) {
                                best_meta = Some(resolved);
                            }
                        }
                    }
                }
            }
        }
    }

    best_source.or(best_video).or(best_meta)
}

/// Detects HTML anti-bot / human-verification / challenge landing pages (e.g. workupload CAPTCHA,
/// Cloudflare Turnstile) so VelocityDM does not silently save a 4 KB HTML error page as a finished download.
pub fn looks_like_html_gate_page(html: &str) -> bool {
    let sample = &html[..html.len().min(16 * 1024)];
    let lower = sample.to_ascii_lowercase();
    lower.contains("are you a human")
        || lower.contains("checking your browser")
        || lower.contains("just a moment...")
        || lower.contains("cf-turnstile")
        || lower.contains("challenges.cloudflare.com")
        || lower.contains("g-recaptcha")
        || lower.contains("h-captcha")
        || lower.contains("enable javascript and cookies to continue")
        || lower.contains("ddos-guard")
}
const META_FLUSH_INTERVAL: Duration = Duration::from_millis(1500);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);
const MAX_TRANSIENT_RETRIES: usize = 4;

fn status_to_u8(s: SegmentStatus) -> u8 {
    match s {
        SegmentStatus::Idle => 0,
        SegmentStatus::Connecting => 1,
        SegmentStatus::Receiving => 2,
        SegmentStatus::Finished => 3,
        SegmentStatus::Failed => 4,
    }
}

fn u8_to_status(v: u8) -> SegmentStatus {
    match v {
        0 => SegmentStatus::Idle,
        1 => SegmentStatus::Connecting,
        2 => SegmentStatus::Receiving,
        3 => SegmentStatus::Finished,
        _ => SegmentStatus::Failed,
    }
}

struct SegmentBounds {
    committed: u64,
    reserved: u64,
    end: u64,
}

struct LiveSegment {
    index: usize,
    start: u64,
    bounds: Mutex<SegmentBounds>,
    status: AtomicU8,
    speed_bps: AtomicU64,
}

impl LiveSegment {
    fn new(index: usize, start: u64, current: u64, end: u64, status: SegmentStatus) -> Self {
        Self {
            index,
            start,
            bounds: Mutex::new(SegmentBounds {
                committed: current,
                reserved: current,
                end,
            }),
            status: AtomicU8::new(status_to_u8(status)),
            speed_bps: AtomicU64::new(0),
        }
    }

    fn set_status(&self, status: SegmentStatus) {
        self.status.store(status_to_u8(status), Ordering::Release);
    }

    fn status(&self) -> SegmentStatus {
        u8_to_status(self.status.load(Ordering::Acquire))
    }

    fn snapshot(&self) -> SegmentState {
        let b = self.bounds.lock().expect("segment bounds lock poisoned");
        SegmentState {
            index: self.index,
            start: self.start,
            current: b.committed,
            end: b.end,
            status: self.status(),
            speed_bps: self.speed_bps.load(Ordering::Relaxed),
        }
    }

    /// Reserves a disjoint slice strictly within `[reserved ..= end]`.
    /// Because `try_steal` only splits bytes strictly above `reserved`, no two
    /// workers can ever write to overlapping byte offsets.
    fn reserve_write(&self, max_len: usize) -> Option<(u64, usize)> {
        let mut b = self.bounds.lock().expect("segment bounds lock poisoned");
        if b.reserved > b.end {
            return None;
        }
        let avail = (b.end - b.reserved + 1).min(max_len as u64) as usize;
        if avail == 0 {
            return None;
        }
        let offset = b.reserved;
        b.reserved += avail as u64;
        Some((offset, avail))
    }

    fn commit_write(&self, written: usize) {
        let mut b = self.bounds.lock().expect("segment bounds lock poisoned");
        b.committed += written as u64;
    }

    fn rollback_uncommitted(&self) {
        let mut b = self.bounds.lock().expect("segment bounds lock poisoned");
        b.reserved = b.committed;
    }

    fn remaining_unreserved(&self) -> (u64, u64) {
        let b = self.bounds.lock().expect("segment bounds lock poisoned");
        if b.reserved > b.end {
            (0, b.end)
        } else {
            (b.end - b.reserved + 1, b.end)
        }
    }

    fn is_done(&self) -> bool {
        let b = self.bounds.lock().expect("segment bounds lock poisoned");
        b.committed > b.end
    }
}

struct SegmentCoordinator {
    segments: Mutex<Vec<Arc<LiveSegment>>>,
    fallback_single: AtomicBool,
}

impl SegmentCoordinator {
    fn new(initial: Vec<SegmentState>) -> Self {
        let live: Vec<Arc<LiveSegment>> = initial
            .into_iter()
            .map(|s| {
                let status = if s.current > s.end {
                    SegmentStatus::Finished
                } else {
                    SegmentStatus::Idle
                };
                Arc::new(LiveSegment::new(s.index, s.start, s.current, s.end, status))
            })
            .collect();
        Self {
            segments: Mutex::new(live),
            fallback_single: AtomicBool::new(false),
        }
    }

    fn claim_next_or_steal(&self) -> Option<Arc<LiveSegment>> {
        let mut list = self.segments.lock().expect("coordinator mutex poisoned");

        // 1. Prefer any Idle segment that still has remaining bytes
        for seg in list.iter() {
            if seg.status() == SegmentStatus::Idle && !seg.is_done() {
                seg.set_status(SegmentStatus::Connecting);
                return Some(Arc::clone(seg));
            }
        }

        // 2. Dynamic work-stealing: find active segment with largest unreserved remainder
        let mut best_idx: Option<usize> = None;
        let mut best_rem: u64 = 0;

        for (i, seg) in list.iter().enumerate() {
            if matches!(
                seg.status(),
                SegmentStatus::Connecting | SegmentStatus::Receiving
            ) {
                let (rem, _) = seg.remaining_unreserved();
                if rem >= MIN_SPLIT_BYTES && rem > best_rem {
                    best_rem = rem;
                    best_idx = Some(i);
                }
            }
        }

        let target_idx = best_idx?;
        let target = Arc::clone(&list[target_idx]);

        let stolen = {
            let mut b = target.bounds.lock().expect("segment bounds lock poisoned");
            if b.reserved > b.end {
                return None;
            }
            let rem = b.end - b.reserved + 1;
            if rem < MIN_SPLIT_BYTES {
                return None;
            }
            let half = rem / 2;
            let new_end = b.reserved + half - 1;
            let old_end = b.end;
            let stolen_start = new_end + 1;
            if stolen_start > old_end {
                return None;
            }
            b.end = new_end;
            (stolen_start, old_end)
        };

        let next_index = list.len();
        let new_seg = Arc::new(LiveSegment::new(
            next_index,
            stolen.0,
            stolen.0,
            stolen.1,
            SegmentStatus::Connecting,
        ));
        list.push(Arc::clone(&new_seg));
        Some(new_seg)
    }

    fn snapshot(&self) -> Vec<SegmentState> {
        let list = self.segments.lock().expect("coordinator mutex poisoned");
        list.iter().map(|s| s.snapshot()).collect()
    }

    fn total_downloaded(&self) -> u64 {
        let list = self.segments.lock().expect("coordinator mutex poisoned");
        list.iter()
            .map(|s| {
                let b = s.bounds.lock().expect("segment bounds lock poisoned");
                b.committed.saturating_sub(s.start)
            })
            .sum()
    }

    fn all_done(&self) -> bool {
        let list = self.segments.lock().expect("coordinator mutex poisoned");
        !list.is_empty() && list.iter().all(|s| s.is_done())
    }
}

pub struct HttpPack {
    transport: Arc<dyn HttpTransport>,
}

impl HttpPack {
    pub fn new(transport: Arc<dyn HttpTransport>) -> Self {
        Self { transport }
    }

    fn build_initial_segments(total_size: u64, requested_connections: u8) -> Vec<SegmentState> {
        if total_size == 0 {
            return Vec::new();
        }
        let max_by_size = (total_size / MIN_SPLIT_BYTES).max(1) as usize;
        let count = (requested_connections as usize)
            .clamp(1, 32)
            .min(max_by_size)
            .max(1);

        let chunk = total_size / count as u64;
        let mut segments = Vec::with_capacity(count);
        for i in 0..count {
            let start = i as u64 * chunk;
            let end = if i == count - 1 {
                total_size - 1
            } else {
                start + chunk - 1
            };
            segments.push(SegmentState {
                index: i,
                start,
                current: start,
                end,
                status: SegmentStatus::Idle,
                speed_bps: 0,
            });
        }
        segments
    }

    async fn run_single_stream(
        &self,
        req: &DownloadRequest,
        remote: &RemoteFile,
        headers: &BTreeMap<String, String>,
        writer: Arc<PositionalFileWriter>,
    ) -> Result<DownloadResult, CoreError> {
        writer.reset_to_size(remote.file_size)?;
        let meta_path = meta_path_for(&req.target_path);
        ResumeMeta::remove_if_exists(&meta_path);

        let mut cancel_rx = req.cancel_rx.clone();
        let mut resp = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(CoreError::Cancelled);
                }
                return Err(CoreError::Cancelled);
            }
            res = self.transport.open_stream(&remote.final_url, headers, None) => res?,
        };

        let total_size = resp.content_length.or(remote.file_size);
        let mut downloaded: u64 = 0;
        let mut meter = EmaSpeedMeter::new(0);
        let mut last_emit = Instant::now();

        loop {
            let next_chunk = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
                chunk = resp.stream.next() => chunk,
            };

            let Some(chunk_res) = next_chunk else {
                break;
            };
            let chunk = chunk_res?;

            tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return Err(CoreError::Cancelled);
                    }
                }
                _ = req.speed_limiter.acquire(chunk.len()) => {}
            }
            if *cancel_rx.borrow() {
                return Err(CoreError::Cancelled);
            }

            let w = Arc::clone(&writer);
            let off = downloaded;
            let len = chunk.len();
            tokio::task::spawn_blocking(move || w.write_at(off, &chunk))
                .await
                .map_err(|e| CoreError::Other(e.to_string()))??;

            downloaded += len as u64;

            if last_emit.elapsed() >= PROGRESS_INTERVAL {
                let (speed_bps, eta_seconds) = meter.sample(downloaded, total_size);
                let end = total_size
                    .map(|t| t.saturating_sub(1))
                    .unwrap_or_else(|| downloaded.saturating_sub(1));
                (req.on_progress)(ProgressReport {
                    downloaded_bytes: downloaded,
                    total_size,
                    speed_bps,
                    eta_seconds,
                    supports_range: false,
                    segments: vec![SegmentState {
                        index: 0,
                        start: 0,
                        current: downloaded,
                        end,
                        status: SegmentStatus::Receiving,
                        speed_bps,
                    }],
                });
                last_emit = Instant::now();
            }
        }

        writer.sync_all()?;
        let final_total = downloaded;
        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_total,
            total_size: Some(final_total),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: if final_total == 0 {
                vec![]
            } else {
                vec![SegmentState {
                    index: 0,
                    start: 0,
                    current: final_total,
                    end: final_total.saturating_sub(1),
                    status: SegmentStatus::Finished,
                    speed_bps: 0,
                }]
            },
        });

        Ok(DownloadResult {
            total_bytes: final_total,
            supports_range: false,
            etag: resp.etag.or_else(|| remote.etag.clone()),
            last_modified: resp.last_modified.or_else(|| remote.last_modified.clone()),
            final_path: None,
        })
    }
    async fn resolve_effective_remote(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
        reject_html_gate: bool,
    ) -> Result<(RemoteFile, BTreeMap<String, String>), CoreError> {
        let remote = self.transport.probe(url, headers).await?;

        if is_html_content_type(remote.content_type.as_deref())
            && !url_has_html_ext(&remote.final_url)
            && remote.file_size.unwrap_or(0) <= 2 * 1024 * 1024
        {
            if let Ok(mut stream_resp) =
                self.transport.open_stream(&remote.final_url, headers, None).await
            {
                let mut html_bytes = Vec::new();
                while let Some(chunk_res) = stream_resp.stream.next().await {
                    let Ok(chunk) = chunk_res else {
                        break;
                    };
                    let remain = MAX_HTML_SNIFF_BYTES.saturating_sub(html_bytes.len());
                    if remain == 0 {
                        break;
                    }
                    html_bytes.extend_from_slice(&chunk[..chunk.len().min(remain)]);
                    if html_bytes.len() >= MAX_HTML_SNIFF_BYTES {
                        break;
                    }
                }
                let html = String::from_utf8_lossy(&html_bytes);

                if let Some(media_url) =
                    extract_html_embedded_media_url(&remote.final_url, &html)
                {
                    let mut merged_headers = headers.clone();
                    let has_referer = merged_headers
                        .keys()
                        .any(|k| k.eq_ignore_ascii_case("referer"));
                    if !has_referer {
                        merged_headers.insert("Referer".to_string(), remote.final_url.clone());
                    }
                    if let Ok(media_remote) =
                        self.transport.probe(&media_url, &merged_headers).await
                    {
                        if !is_html_content_type(media_remote.content_type.as_deref()) {
                            return Ok((media_remote, merged_headers));
                        }
                    }
                }

                if reject_html_gate
                    && (looks_like_html_gate_page(&html)
                        || url_expects_non_html_file(&remote.final_url))
                {
                    return Err(CoreError::Other(
                        "Server returned an HTML webpage or human verification page instead of the actual file. Open this link in Chrome/Edge with the VelocityDM Browser Extension paired, finish any verification on the site, and click Download — VelocityDM will capture the real file automatically."
                            .to_string(),
                    ));
                }
            }
        }

        Ok((remote, headers.clone()))
    }
}

#[async_trait]
impl DownloadPack for HttpPack {
    fn id(&self) -> &'static str {
        "http"
    }

    fn priority(&self) -> u32 {
        10
    }

    fn matches(&self, url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    }

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let (remote, _) = self.resolve_effective_remote(url, headers, false).await?;
        Ok(remote)
    }

    async fn run_download(&self, req: DownloadRequest) -> Result<DownloadResult, CoreError> {
        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }

        let mut probe_cancel = req.cancel_rx.clone();
        let (remote, effective_headers) = tokio::select! {
            biased;
            _ = probe_cancel.changed() => {
                if *probe_cancel.borrow() {
                    return Err(CoreError::Cancelled);
                }
                return Err(CoreError::Cancelled);
            }
            res = self.resolve_effective_remote(&req.url, &req.headers, true) => res?,
        };

        let writer = Arc::new(PositionalFileWriter::open_existing(
            &req.target_path,
            remote.file_size.filter(|&s| s > 0),
        )?);

        // If server does not support Range, size is unknown, or reported size is 0
        // (some dynamic/chunked servers report Content-Length: 0 on HEAD), stream cleanly via GET.
        let Some(total_size) = remote
            .file_size
            .filter(|&sz| sz > 0 && remote.supports_range)
        else {
            return self
                .run_single_stream(&req, &remote, &effective_headers, writer)
                .await;
        };

        let meta_path: PathBuf = meta_path_for(&req.target_path);

        // Validate existing .vdmmeta against remote file size & ETag/Last-Modified
        let initial_segments = match load_valid_resume_segments(&meta_path, total_size, &remote) {
            Some(segs) => segs,
            None => {
                // Stale, corrupt, or absent meta -> start clean
                ResumeMeta::remove_if_exists(&meta_path);
                writer.reset_to_size(Some(total_size))?;
                Self::build_initial_segments(total_size, req.connections)
            }
        };

        let coordinator = Arc::new(SegmentCoordinator::new(initial_segments));
        let worker_count = (req.connections as usize)
            .clamp(1, 32)
            .min(((total_size / MIN_SPLIT_BYTES).max(1)) as usize)
            .max(1);

        let (internal_cancel_tx, internal_cancel_rx) = watch::channel(false);

        // Bridge external cancel_rx into internal_cancel_tx
        let mut ext_cancel = req.cancel_rx.clone();
        let int_cancel_bridge = internal_cancel_tx.clone();
        let bridge_handle = tokio::spawn(async move {
            loop {
                if *ext_cancel.borrow() {
                    let _ = int_cancel_bridge.send(true);
                    break;
                }
                if ext_cancel.changed().await.is_err() {
                    break;
                }
            }
        });

        // Supervisor task: throttled progress reporting (150 ms) + atomic .vdmmeta flush (1500 ms)
        let sup_coord = Arc::clone(&coordinator);
        let sup_on_progress = Arc::clone(&req.on_progress);
        let sup_meta_path = meta_path.clone();
        let sup_etag = remote.etag.clone();
        let sup_lm = remote.last_modified.clone();
        let mut sup_cancel = internal_cancel_rx.clone();

        let sup_handle = tokio::spawn(async move {
            let mut meter = EmaSpeedMeter::new(sup_coord.total_downloaded());
            let mut last_flush = Instant::now();
            let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);

            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        let downloaded = sup_coord.total_downloaded();
                        let (speed_bps, eta_seconds) = meter.sample(downloaded, Some(total_size));
                        let segments = sup_coord.snapshot();
                        (sup_on_progress)(ProgressReport {
                            downloaded_bytes: downloaded,
                            total_size: Some(total_size),
                            speed_bps,
                            eta_seconds,
                            supports_range: true,
                            segments: segments.clone(),
                        });

                        if last_flush.elapsed() >= META_FLUSH_INTERVAL {
                            let meta = ResumeMeta {
                                version: ResumeMeta::CURRENT_VERSION,
                                total_size,
                                etag: sup_etag.clone(),
                                last_modified: sup_lm.clone(),
                                segments,
                            };
                            let _ = meta.save_atomic(&sup_meta_path);
                            last_flush = Instant::now();
                        }
                    }
                    _ = sup_cancel.changed() => {
                        if *sup_cancel.borrow() {
                            break;
                        }
                    }
                }
            }
        });

        // Spawn N concurrent workers with dynamic work-stealing
        let mut worker_handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let transport = Arc::clone(&self.transport);
            let coord = Arc::clone(&coordinator);
            let writer = Arc::clone(&writer);
            let limiter = Arc::clone(&req.speed_limiter);
            let url = remote.final_url.clone();
            let headers = effective_headers.clone();
            let cancel_tx = internal_cancel_tx.clone();
            let cancel_rx = internal_cancel_rx.clone();
            let expected_etag = remote.etag.clone();
            let expected_lm = remote.last_modified.clone();

            worker_handles.push(tokio::spawn(async move {
                run_worker_loop(
                    transport,
                    coord,
                    writer,
                    limiter,
                    url,
                    headers,
                    total_size,
                    expected_etag,
                    expected_lm,
                    cancel_tx,
                    cancel_rx,
                )
                .await
            }));
        }

        let mut first_error: Option<CoreError> = None;
        for handle in worker_handles {
            match handle.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_error.is_none() || matches!(e, CoreError::PermanentHttp(_)) {
                        first_error = Some(e);
                    }
                }
                Err(join_err) => {
                    if first_error.is_none() {
                        first_error = Some(CoreError::Other(join_err.to_string()));
                    }
                }
            }
        }

        let _ = internal_cancel_tx.send(true);
        let _ = sup_handle.await;
        bridge_handle.abort();

        // Check if server rejected Range mid-flight and triggered single-stream fallback
        if coordinator.fallback_single.load(Ordering::SeqCst) && !*req.cancel_rx.borrow() {
            return self
                .run_single_stream(&req, &remote, &effective_headers, writer)
                .await;
        }

        // Flush final metadata state on cancel/error so resume is exact
        let final_segments = coordinator.snapshot();
        if *req.cancel_rx.borrow() {
            let meta = ResumeMeta {
                version: ResumeMeta::CURRENT_VERSION,
                total_size,
                etag: remote.etag.clone(),
                last_modified: remote.last_modified.clone(),
                segments: final_segments,
            };
            let _ = meta.save_atomic(&meta_path);
            let _ = writer.sync_all();
            return Err(CoreError::Cancelled);
        }

        if let Some(err) = first_error {
            let meta = ResumeMeta {
                version: ResumeMeta::CURRENT_VERSION,
                total_size,
                etag: remote.etag.clone(),
                last_modified: remote.last_modified.clone(),
                segments: final_segments,
            };
            let _ = meta.save_atomic(&meta_path);
            let _ = writer.sync_all();
            return Err(err);
        }

        if !coordinator.all_done() {
            return Err(CoreError::Other(
                "download workers exited before all segments completed".to_string(),
            ));
        }

        writer.sync_all()?;
        ResumeMeta::remove_if_exists(&meta_path);

        (req.on_progress)(ProgressReport {
            downloaded_bytes: total_size,
            total_size: Some(total_size),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: true,
            segments: coordinator.snapshot(),
        });

        Ok(DownloadResult {
            total_bytes: total_size,
            supports_range: true,
            etag: remote.etag,
            last_modified: remote.last_modified,
            final_path: None,
        })
    }
}

fn load_valid_resume_segments(
    meta_path: &std::path::Path,
    total_size: u64,
    remote: &RemoteFile,
) -> Option<Vec<SegmentState>> {
    if !meta_path.exists() {
        return None;
    }
    let meta = ResumeMeta::load(meta_path).ok()?;
    if meta.total_size != total_size || meta.segments.is_empty() {
        return None;
    }
    // Reject mismatched or asymmetric ETag/Last-Modified validators
    if remote.etag.is_some() || meta.etag.is_some() {
        if remote.etag != meta.etag {
            return None;
        }
    } else if (remote.last_modified.is_some() || meta.last_modified.is_some())
        && remote.last_modified != meta.last_modified
    {
        return None;
    }
    // Validate segment bounds are strictly within [0, total_size)
    for seg in &meta.segments {
        if seg.start > seg.end
            || seg.end >= total_size
            || seg.current < seg.start
            || seg.current > seg.end.saturating_add(1)
        {
            return None;
        }
    }
    Some(meta.segments)
}

async fn sleep_or_cancel(dur: Duration, cancel_rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        biased;
        _ = cancel_rx.changed() => *cancel_rx.borrow(),
        _ = sleep(dur) => *cancel_rx.borrow(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_worker_loop(
    transport: Arc<dyn HttpTransport>,
    coord: Arc<SegmentCoordinator>,
    writer: Arc<PositionalFileWriter>,
    limiter: Arc<crate::speed_limiter::CompositeLimiter>,
    url: String,
    headers: BTreeMap<String, String>,
    total_size: u64,
    expected_etag: Option<String>,
    expected_last_modified: Option<String>,
    cancel_tx: watch::Sender<bool>,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<(), CoreError> {
    while let Some(seg) = coord.claim_next_or_steal() {
        let mut retries = 0usize;

        loop {
            if *cancel_rx.borrow() {
                seg.rollback_uncommitted();
                seg.set_status(SegmentStatus::Idle);
                seg.speed_bps.store(0, Ordering::Relaxed);
                return Err(CoreError::Cancelled);
            }

            let (req_start, req_end) = {
                let b = seg.bounds.lock().expect("segment bounds lock poisoned");
                if b.committed > b.end {
                    seg.set_status(SegmentStatus::Finished);
                    seg.speed_bps.store(0, Ordering::Relaxed);
                    break;
                }
                (b.committed, b.end)
            };

            seg.set_status(SegmentStatus::Connecting);
            let stream_res = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        seg.rollback_uncommitted();
                        seg.set_status(SegmentStatus::Idle);
                        seg.speed_bps.store(0, Ordering::Relaxed);
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
                res = transport.open_stream(&url, &headers, Some((req_start, req_end))) => res,
            };

            let mut resp = match stream_res {
                Ok(r) => r,
                Err(CoreError::PermanentHttp(code)) => {
                    seg.set_status(SegmentStatus::Failed);
                    seg.speed_bps.store(0, Ordering::Relaxed);
                    let _ = cancel_tx.send(true);
                    return Err(CoreError::PermanentHttp(code));
                }
                Err(e) => {
                    retries += 1;
                    if retries > MAX_TRANSIENT_RETRIES {
                        seg.set_status(SegmentStatus::Failed);
                        seg.speed_bps.store(0, Ordering::Relaxed);
                        let _ = cancel_tx.send(true);
                        return Err(e);
                    }
                    if sleep_or_cancel(
                        Duration::from_millis(250 * (1u64 << (retries - 1))),
                        &mut cancel_rx,
                    )
                    .await
                    {
                        seg.rollback_uncommitted();
                        seg.set_status(SegmentStatus::Idle);
                        seg.speed_bps.store(0, Ordering::Relaxed);
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
            };

            // Guard against servers that ignore Range and return 200 OK or invalid Content-Range
            if resp.status == 200 {
                coord.fallback_single.store(true, Ordering::SeqCst);
                let _ = cancel_tx.send(true);
                return Ok(());
            }
            if resp.status != 206 {
                if is_permanent_http_status(resp.status) {
                    seg.set_status(SegmentStatus::Failed);
                    let _ = cancel_tx.send(true);
                    return Err(CoreError::PermanentHttp(resp.status));
                }
                retries += 1;
                if retries > MAX_TRANSIENT_RETRIES {
                    seg.set_status(SegmentStatus::Failed);
                    let _ = cancel_tx.send(true);
                    return Err(CoreError::Http(format!("unexpected HTTP {}", resp.status)));
                }
                if sleep_or_cancel(
                    Duration::from_millis(250 * (1u64 << (retries - 1))),
                    &mut cancel_rx,
                )
                .await
                {
                    seg.rollback_uncommitted();
                    seg.set_status(SegmentStatus::Idle);
                    seg.speed_bps.store(0, Ordering::Relaxed);
                    return Err(CoreError::Cancelled);
                }
                continue;
            }
            if let Some(cr) = resp.content_range.as_deref() {
                if !validate_content_range(cr, req_start, req_end, Some(total_size)) {
                    coord.fallback_single.store(true, Ordering::SeqCst);
                    let _ = cancel_tx.send(true);
                    return Ok(());
                }
            }

            // Detect mid-download remote file modification via ETag / Last-Modified
            let etag_changed = match (&expected_etag, &resp.etag) {
                (Some(exp), Some(actual)) => exp != actual,
                _ => false,
            };
            let lm_changed = expected_etag.is_none()
                && match (&expected_last_modified, &resp.last_modified) {
                    (Some(exp), Some(actual)) => exp != actual,
                    _ => false,
                };
            if etag_changed || lm_changed {
                seg.set_status(SegmentStatus::Failed);
                seg.speed_bps.store(0, Ordering::Relaxed);
                let _ = cancel_tx.send(true);
                return Err(CoreError::Other(
                    "Remote file changed mid-download (ETag/Last-Modified mismatch)".to_string(),
                ));
            }

            seg.set_status(SegmentStatus::Receiving);
            let mut seg_meter = EmaSpeedMeter::new(req_start);
            let mut stream_failed: Option<CoreError> = None;
            let mut wrote_any_bytes = false;

            loop {
                if seg.is_done() {
                    break;
                }
                let next_chunk = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            seg.rollback_uncommitted();
                            seg.set_status(SegmentStatus::Idle);
                            seg.speed_bps.store(0, Ordering::Relaxed);
                            return Err(CoreError::Cancelled);
                        }
                        continue;
                    }
                    item = resp.stream.next() => item,
                };

                let Some(chunk_res) = next_chunk else {
                    break;
                };

                let chunk = match chunk_res {
                    Ok(c) => c,
                    Err(e) => {
                        stream_failed = Some(e);
                        break;
                    }
                };

                let Some((offset, to_write)) = seg.reserve_write(chunk.len()) else {
                    // Segment end was shrunk by a work-stealer and we have already reached our new end!
                    break;
                };

                let cancelled_while_limiting = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => *cancel_rx.borrow(),
                    _ = limiter.acquire(to_write) => *cancel_rx.borrow(),
                };
                if cancelled_while_limiting || *cancel_rx.borrow() {
                    seg.rollback_uncommitted();
                    seg.set_status(SegmentStatus::Idle);
                    seg.speed_bps.store(0, Ordering::Relaxed);
                    return Err(CoreError::Cancelled);
                }

                let w = Arc::clone(&writer);
                let slice = chunk.slice(0..to_write);
                let write_res = tokio::task::spawn_blocking(move || w.write_at(offset, &slice))
                    .await
                    .map_err(|e| CoreError::Other(e.to_string()))?;

                if let Err(io_err) = write_res {
                    seg.rollback_uncommitted();
                    seg.set_status(SegmentStatus::Failed);
                    seg.speed_bps.store(0, Ordering::Relaxed);
                    let _ = cancel_tx.send(true);
                    return Err(io_err);
                }

                seg.commit_write(to_write);
                wrote_any_bytes = true;
                let (spd, _) = seg_meter.sample(offset + to_write as u64, None);
                seg.speed_bps.store(spd, Ordering::Relaxed);

                if to_write < chunk.len() || seg.is_done() {
                    break;
                }
            }

            if seg.is_done() {
                seg.set_status(SegmentStatus::Finished);
                seg.speed_bps.store(0, Ordering::Relaxed);
                break;
            }

            seg.rollback_uncommitted();

            // Clean stream EOF after making forward progress (e.g. CDN range-capped 206):
            // continue seamlessly from new committed offset without burning retries.
            if stream_failed.is_none() && wrote_any_bytes {
                retries = 0;
                continue;
            }

            // Stream ended prematurely with no progress or errored: backoff and retry
            retries += 1;
            if retries > MAX_TRANSIENT_RETRIES {
                seg.set_status(SegmentStatus::Failed);
                seg.speed_bps.store(0, Ordering::Relaxed);
                let _ = cancel_tx.send(true);
                return Err(stream_failed.unwrap_or_else(|| {
                    CoreError::Http("stream closed before segment finished".to_string())
                }));
            }
            if sleep_or_cancel(
                Duration::from_millis(250 * (1u64 << (retries - 1))),
                &mut cancel_rx,
            )
            .await
            {
                seg.set_status(SegmentStatus::Idle);
                seg.speed_bps.store(0, Ordering::Relaxed);
                return Err(CoreError::Cancelled);
            }
        }
    }

    Ok(())
}
