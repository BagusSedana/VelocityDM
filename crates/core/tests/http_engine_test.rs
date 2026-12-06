mod common;

use common::{sha256_of_pattern, MockServer};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::tempdir;
use tokio::sync::watch;
use velocity_core::error::CoreError;
use velocity_core::file_writer::{meta_path_for, resolve_and_reserve_path, ResumeMeta};
use velocity_core::models::ConflictPolicy;
use velocity_core::packs::http_pack::HttpPack;
use velocity_core::packs::{DownloadPack, DownloadRequest, ProgressReport};
use velocity_core::speed_limiter::{CompositeLimiter, TokenBucketLimiter};
use velocity_core::transport::{HttpTransport, ReqwestTransport};

fn unlimited() -> Arc<CompositeLimiter> {
    Arc::new(CompositeLimiter::new(
        Arc::new(TokenBucketLimiter::new(0)),
        Arc::new(TokenBucketLimiter::new(0)),
    ))
}

fn sha256_file(path: &std::path::Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    hex::encode(Sha256::digest(&bytes))
}

#[tokio::test]
async fn test_probe_extracts_rfc5987_utf8_filename_and_range_support() {
    let server = MockServer::start().await;
    let transport = ReqwestTransport::new().unwrap();
    let remote = transport
        .probe(&server.url("/disposition"), &BTreeMap::new())
        .await
        .unwrap();

    assert_eq!(remote.filename, "laporan akhir 2026.pdf");
    assert_eq!(remote.file_size, Some(1024));
    assert!(remote.supports_range);
}

#[tokio::test]
async fn test_multi_segment_zero_merge_sha256() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024; // 4 MiB
    let target =
        resolve_and_reserve_path(dir.path(), "payload.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/file/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 8,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx,
        on_progress: Arc::new(|_p: ProgressReport| {}),
    };

    let result = pack.run_download(req).await.unwrap();
    assert_eq!(result.total_bytes, size as u64);
    assert!(!meta_path_for(&target).exists(), ".vdmmeta must be deleted on completion");
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_dynamic_work_stealing_beats_slow_worker() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024; // 4 MiB
    let target =
        resolve_and_reserve_path(dir.path(), "steal.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_cancel_tx, cancel_rx) = watch::channel(false);

    let max_segments = Arc::new(AtomicUsize::new(0));
    let max_segments_cb = Arc::clone(&max_segments);

    let req = DownloadRequest {
        url: server.url(&format!("/slow-first/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx,
        on_progress: Arc::new(move |p: ProgressReport| {
            max_segments_cb.fetch_max(p.segments.len(), Ordering::SeqCst);
        }),
    };

    let result = pack.run_download(req).await.unwrap();
    assert_eq!(result.total_bytes, size as u64);
    assert!(
        max_segments.load(Ordering::SeqCst) > 4,
        "expected dynamic work-stealing to split slow segment (> 4 total segments), saw {}",
        max_segments.load(Ordering::SeqCst)
    );
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_pause_and_resume_preserves_progress_and_sha256() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024;
    let target =
        resolve_and_reserve_path(dir.path(), "resumable.bin", ConflictPolicy::AutoRename).unwrap();
    let meta_path = meta_path_for(&target);

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);

    // Phase 1: start download on slow-first and cancel once >= 512 KiB downloaded
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let cancel_tx_cb = cancel_tx.clone();
    let req1 = DownloadRequest {
        url: server.url(&format!("/slow-first/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx,
        on_progress: Arc::new(move |p: ProgressReport| {
            if p.downloaded_bytes >= 512 * 1024 {
                let _ = cancel_tx_cb.send(true);
            }
        }),
    };

    let err = pack.run_download(req1).await.unwrap_err();
    assert!(matches!(err, CoreError::Cancelled));
    assert!(meta_path.exists(), ".vdmmeta must exist after pause");

    let saved_meta = ResumeMeta::load(&meta_path).unwrap();
    let saved_downloaded: u64 = saved_meta
        .segments
        .iter()
        .map(|s| s.downloaded_bytes())
        .sum();
    assert!(saved_downloaded > 0, "must have saved non-zero progress");

    // Phase 2: resume cleanly from .vdmmeta
    let (_cancel_tx2, cancel_rx2) = watch::channel(false);
    let first_seen = Arc::new(Mutex::new(None::<u64>));
    let first_seen_cb = Arc::clone(&first_seen);
    let req2 = DownloadRequest {
        url: server.url(&format!("/slow-first/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: cancel_rx2,
        on_progress: Arc::new(move |p: ProgressReport| {
            let mut guard = first_seen_cb.lock().unwrap();
            if guard.is_none() {
                *guard = Some(p.downloaded_bytes);
            }
        }),
    };

    let result = pack.run_download(req2).await.unwrap();
    assert_eq!(result.total_bytes, size as u64);
    assert!(
        first_seen.lock().unwrap().unwrap_or(0) >= saved_downloaded,
        "resumed download must keep previously downloaded bytes"
    );
    assert!(!meta_path.exists());
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_fallback_when_server_ignores_range_header() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 2 * 1024 * 1024;
    let target =
        resolve_and_reserve_path(dir.path(), "norange.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/no-range/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 8,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await.unwrap();
    assert_eq!(res.total_bytes, size as u64);
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_unknown_content_length_stream() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 512 * 1024;
    let target =
        resolve_and_reserve_path(dir.path(), "chunked.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/chunked/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 8,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await.unwrap();
    assert_eq!(res.total_bytes, size as u64);
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_tiny_and_empty_files_complete_cleanly() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);

    for size in [0usize, 1024usize] {
        let target = resolve_and_reserve_path(
            dir.path(),
            &format!("tiny_{size}.bin"),
            ConflictPolicy::AutoRename,
        )
        .unwrap();
        let (_tx, rx) = watch::channel(false);
        let req = DownloadRequest {
            url: server.url(&format!("/file/{size}")),
            target_path: target.clone(),
            headers: BTreeMap::new(),
            connections: 8,
            media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
            cancel_rx: rx,
            on_progress: Arc::new(|_| {}),
        };
        let res = pack.run_download(req).await.unwrap();
        assert_eq!(res.total_bytes, size as u64);
        assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
    }
}

#[tokio::test]
async fn test_resume_detects_remote_etag_or_size_change() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 2 * 1024 * 1024;
    let target =
        resolve_and_reserve_path(dir.path(), "mutable.bin", ConflictPolicy::AutoRename).unwrap();
    let meta_path = meta_path_for(&target);

    // Seed a partial v1 download & .vdmmeta
    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    {
        let writer = velocity_core::file_writer::PositionalFileWriter::open_existing(
            &target,
            Some(size as u64),
        )
        .unwrap();
        let v1_prefix = common::generate_pattern(512 * 1024, 1);
        writer.write_at(0, &v1_prefix).unwrap();
        writer.sync_all().unwrap();

        let meta = ResumeMeta {
            version: ResumeMeta::CURRENT_VERSION,
            total_size: size as u64,
            etag: Some(format!("\"v1-{size}\"")),
            last_modified: None,
            segments: vec![velocity_core::models::SegmentState {
                index: 0,
                start: 0,
                current: 512 * 1024,
                end: (size - 1) as u64,
                status: velocity_core::models::SegmentStatus::Idle,
                speed_bps: 0,
            }],
        };
        meta.save_atomic(&meta_path).unwrap();
    }

    // Server now serves v2 with new ETag and different bytes!
    server.bump_etag();

    let (_tx, rx) = watch::channel(false);
    let req = DownloadRequest {
        url: server.url(&format!("/mutable/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await.unwrap();
    assert_eq!(res.total_bytes, size as u64);
    assert_eq!(
        sha256_file(&target),
        sha256_of_pattern(size, 2),
        "must detect ETag mismatch and cleanly download fresh v2 bytes without hybrid corruption"
    );
}

#[tokio::test]
async fn test_permanent_403_fails_fast_and_preserves_meta() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let target =
        resolve_and_reserve_path(dir.path(), "expired.bin", ConflictPolicy::AutoRename).unwrap();
    let meta_path = meta_path_for(&target);

    // Pretend there was prior resume metadata before link expired
    let meta = ResumeMeta {
        version: ResumeMeta::CURRENT_VERSION,
        total_size: 1_000_000,
        etag: Some("\"old\"".to_string()),
        last_modified: None,
        segments: vec![velocity_core::models::SegmentState {
            index: 0,
            start: 0,
            current: 250_000,
            end: 999_999,
            status: velocity_core::models::SegmentStatus::Idle,
            speed_bps: 0,
        }],
    };
    meta.save_atomic(&meta_path).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let start = std::time::Instant::now();
    let req = DownloadRequest {
        url: server.url("/status/403"),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let err = pack.run_download(req).await.unwrap_err();
    assert!(matches!(err, CoreError::PermanentHttp(403)));
    assert!(
        start.elapsed().as_secs() < 3,
        "403 must fail fast without exponential retry loop"
    );
    assert!(
        meta_path.exists(),
        ".vdmmeta must be preserved on 403 so user can Refresh Download Address (Relink)"
    );
}

#[tokio::test]
async fn test_probe_falls_back_to_get_when_head_returns_403() {
    let server = MockServer::start().await;
    let transport = ReqwestTransport::new().unwrap();
    let size = 1_048_576usize;

    let remote = transport
        .probe(&server.url(&format!("/get-only/{size}")), &BTreeMap::new())
        .await
        .expect("presigned GET-only URL returning 403 on HEAD must fall back to GET Range 0-0");

    assert_eq!(remote.file_size, Some(size as u64));
    assert!(remote.supports_range);
}

#[tokio::test]
async fn test_range_capped_206_responses_complete_without_exhausting_retries() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 2 * 1024 * 1024; // 2 MiB -> 16 capped 128 KiB responses
    let target =
        resolve_and_reserve_path(dir.path(), "capped.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/capped-range/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 2,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await.unwrap();
    assert_eq!(res.total_bytes, size as u64);
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_mid_download_etag_change_is_detected_not_corrupted() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 2 * 1024 * 1024;
    let target =
        resolve_and_reserve_path(dir.path(), "flipped.bin", ConflictPolicy::AutoRename).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/flip-etag/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await;
    assert!(
        res.is_err(),
        "mid-download ETag mismatch must fail instead of silently producing a corrupted hybrid file"
    );
}

#[tokio::test]
async fn test_out_of_bounds_resume_meta_resets_cleanly() {
    let server = MockServer::start().await;
    let dir = tempdir().unwrap();
    let size = 1_048_576usize;
    let target =
        resolve_and_reserve_path(dir.path(), "badbounds.bin", ConflictPolicy::AutoRename).unwrap();
    let meta_path = meta_path_for(&target);

    // Seed an out-of-bounds segment (end >= total_size)
    let bad_meta = ResumeMeta {
        version: ResumeMeta::CURRENT_VERSION,
        total_size: size as u64,
        etag: Some(format!("\"v1-{size}\"")),
        last_modified: None,
        segments: vec![velocity_core::models::SegmentState {
            index: 0,
            start: 0,
            current: 0,
            end: (size + 5000) as u64,
            status: velocity_core::models::SegmentStatus::Idle,
            speed_bps: 0,
        }],
    };
    bad_meta.save_atomic(&meta_path).unwrap();

    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let pack = HttpPack::new(transport);
    let (_tx, rx) = watch::channel(false);

    let req = DownloadRequest {
        url: server.url(&format!("/file/{size}")),
        target_path: target.clone(),
        headers: BTreeMap::new(),
        connections: 4,
        media_format: velocity_core::models::MediaFormat::Auto,
        speed_limiter: unlimited(),
        cancel_rx: rx,
        on_progress: Arc::new(|_| {}),
    };

    let res = pack.run_download(req).await.unwrap();
    assert_eq!(res.total_bytes, size as u64);
    assert_eq!(sha256_file(&target), sha256_of_pattern(size, 1));
}
