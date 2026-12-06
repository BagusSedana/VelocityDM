use sha2::{Digest, Sha256};
use std::sync::Arc;
use tempfile::tempdir;
use velocity_core::error::CoreError;
use velocity_core::file_writer::{
    meta_path_for, resolve_and_reserve_path, sanitize_filename, PositionalFileWriter, ResumeMeta,
};
use velocity_core::models::{ConflictPolicy, SegmentState, SegmentStatus};

#[test]
fn test_sanitize_blocks_path_traversal_and_reserved_names() {
    assert_eq!(
        sanitize_filename("../../Windows/System32/evil.exe"),
        "evil.exe"
    );
    assert_eq!(
        sanitize_filename(r"..\..\..\secret\payload.dll"),
        "payload.dll"
    );
    assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
    assert_eq!(sanitize_filename("nul"), "_nul");
    assert_eq!(sanitize_filename("COM1.log"), "_COM1.log");
    assert_eq!(
        sanitize_filename("bad:name?*<>|file.mp4   ..."),
        "bad_name_____file.mp4"
    );
    assert_eq!(sanitize_filename(""), "download");
    assert_eq!(sanitize_filename("..."), "download");
}

#[test]
fn test_resolve_conflict_auto_rename_and_ask() {
    let dir = tempdir().unwrap();

    let p0 = resolve_and_reserve_path(dir.path(), "archive.zip", ConflictPolicy::AutoRename)
        .unwrap();
    assert_eq!(p0.file_name().unwrap(), "archive.zip");
    assert!(p0.exists());

    let p1 = resolve_and_reserve_path(dir.path(), "archive.zip", ConflictPolicy::AutoRename)
        .unwrap();
    assert_eq!(p1.file_name().unwrap(), "archive (1).zip");
    assert!(p1.exists());

    let p2 = resolve_and_reserve_path(dir.path(), "archive.zip", ConflictPolicy::AutoRename)
        .unwrap();
    assert_eq!(p2.file_name().unwrap(), "archive (2).zip");

    let ask_err =
        resolve_and_reserve_path(dir.path(), "archive.zip", ConflictPolicy::Ask).unwrap_err();
    assert!(matches!(ask_err, CoreError::NameConflict(_)));
}

#[tokio::test]
async fn test_concurrent_positional_writes_zero_merge_sha256() {
    let dir = tempdir().unwrap();
    let total_size: usize = 2 * 1024 * 1024; // 2 MiB
    let source: Vec<u8> = (0..total_size)
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 7)) & 0xFF) as u8)
        .collect();
    let expected_hash = hex::encode(Sha256::digest(&source));

    let target =
        resolve_and_reserve_path(dir.path(), "payload.bin", ConflictPolicy::AutoRename).unwrap();
    let writer =
        Arc::new(PositionalFileWriter::open_existing(&target, Some(total_size as u64)).unwrap());

    let source = Arc::new(source);
    let chunk_size = total_size / 8;
    let mut handles = Vec::new();
    // Write out-of-order across 8 concurrent tasks
    for idx in [5usize, 1, 7, 0, 3, 6, 2, 4] {
        let w = Arc::clone(&writer);
        let s = Arc::clone(&source);
        handles.push(tokio::spawn(async move {
            let start = idx * chunk_size;
            let end = start + chunk_size;
            // Write in 32 KiB slices to simulate network streaming chunks
            for off in (start..end).step_by(32 * 1024) {
                let slice_end = (off + 32 * 1024).min(end);
                w.write_at(off as u64, &s[off..slice_end]).unwrap();
            }
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    writer.sync_all().unwrap();

    let disk_bytes = std::fs::read(&target).unwrap();
    assert_eq!(disk_bytes.len(), total_size);
    assert_eq!(hex::encode(Sha256::digest(&disk_bytes)), expected_hash);
}

#[test]
fn test_resume_meta_atomic_roundtrip() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("video.mp4");
    let meta_path = meta_path_for(&target);

    let meta = ResumeMeta {
        version: 1,
        total_size: 10_000_000,
        etag: Some("\"abc-123\"".to_string()),
        last_modified: Some("Wed, 06 Dec 2026 08:00:00 GMT".to_string()),
        segments: vec![
            SegmentState {
                index: 0,
                start: 0,
                current: 2_500_000,
                end: 4_999_999,
                status: SegmentStatus::Receiving,
                speed_bps: 100_000,
            },
            SegmentState {
                index: 1,
                start: 5_000_000,
                current: 6_000_000,
                end: 9_999_999,
                status: SegmentStatus::Receiving,
                speed_bps: 120_000,
            },
        ],
    };

    meta.save_atomic(&meta_path).unwrap();
    assert!(meta_path.exists());
    assert!(!meta_path.with_extension("vdmmeta.tmp").exists());

    let loaded = ResumeMeta::load(&meta_path).unwrap();
    assert_eq!(loaded, meta);

    ResumeMeta::remove_if_exists(&meta_path);
    assert!(!meta_path.exists());
}

#[test]
fn test_corrupt_meta_file_returns_error_not_panic() {
    let dir = tempdir().unwrap();
    let meta_path = meta_path_for(&dir.path().join("broken.iso"));
    std::fs::write(&meta_path, b"{broken json truncated").unwrap();

    let err = ResumeMeta::load(&meta_path).unwrap_err();
    assert!(matches!(err, CoreError::InvalidMeta(_)));
}
