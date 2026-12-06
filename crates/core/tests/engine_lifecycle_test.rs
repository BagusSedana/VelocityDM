mod common;

use common::{sha256_of_pattern, MockServer};
use std::collections::BTreeMap;
use std::time::Duration;
use tempfile::tempdir;
use tokio::time::timeout;
use velocity_core::engine::Engine;
use velocity_core::error::CoreError;
use velocity_core::events::EngineEvent;
use velocity_core::file_writer::meta_path_for;
use velocity_core::models::{AddTaskOptions, ChecksumAlgorithm, TaskStatus};

async fn wait_for_completed(
    rx: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
    task_id: &str,
) -> velocity_core::models::Task {
    timeout(Duration::from_secs(15), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task }) if task.id == task_id => return task,
                Ok(EngineEvent::TaskFailed { task, error }) if task.id == task_id => {
                    panic!("task failed unexpectedly: {error}");
                }
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("timed out waiting for TaskCompleted")
}

#[tokio::test]
async fn test_engine_full_lifecycle_and_checksum() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    let size = 2 * 1024 * 1024;
    let url = server.url(&format!("/file/{size}"));
    let probed = engine.probe_url(&url, BTreeMap::new()).await.unwrap();
    assert_eq!(probed.file_size, Some(size as u64));

    let task = engine
        .add_task(AddTaskOptions {
            url: url.clone(),
            referer_url: None,
            filename: Some("installer.exe".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(8),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: "Test installer".to_string(),
            conflict_policy: None,
            start_immediately: true,
            probed: Some(probed),
        })
        .await
        .unwrap();

    assert_eq!(task.category_id, "programs");

    let completed = wait_for_completed(&mut rx, &task.id).await;
    assert_eq!(completed.status, TaskStatus::Completed);
    assert_eq!(completed.downloaded_bytes, size as u64);

    let sha = engine
        .verify_checksum(&task.id, ChecksumAlgorithm::Sha256)
        .await
        .unwrap();
    assert_eq!(sha, sha256_of_pattern(size, 1));

    let md5 = engine
        .verify_checksum(&task.id, ChecksumAlgorithm::Md5)
        .await
        .unwrap();
    assert_eq!(md5.len(), 32);

    // Removing without delete_files must preserve the downloaded file on disk
    let target = completed.target_path();
    engine.remove_task(&task.id, false).await.unwrap();
    assert!(target.exists());
    assert!(engine.list_tasks().unwrap().is_empty());
}

#[tokio::test]
async fn test_pause_during_active_transfer_stops_all_writes_cleanly() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let size = 4 * 1024 * 1024;
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url(&format!("/slow-first/{size}")),
            referer_url: None,
            filename: Some("slow_video.mp4".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(4),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(180)).await;
    engine.pause_task(&task.id).await.unwrap();

    let paused = engine
        .list_tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.id == task.id)
        .unwrap();
    assert_eq!(paused.status, TaskStatus::Paused);

    let meta_path = meta_path_for(&paused.target_path());
    let snap_meta = std::fs::read(&meta_path).ok();
    let snap_bytes = paused.downloaded_bytes;

    // Wait 300ms and assert ZERO further writes occurred after pause returned
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after_meta = std::fs::read(&meta_path).ok();
    let after_task = engine
        .list_tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.id == task.id)
        .unwrap();

    assert_eq!(snap_meta, after_meta, ".vdmmeta must not change after pause");
    assert_eq!(
        snap_bytes, after_task.downloaded_bytes,
        "downloaded_bytes must not advance after pause"
    );
}

#[tokio::test]
async fn test_engine_restart_restores_tasks_and_resumes_cleanly() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024;

    let task_id = {
        let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
        let task = engine
            .add_task(AddTaskOptions {
                url: server.url(&format!("/slow-first/{size}")),
                referer_url: None,
                filename: Some("resume_after_restart.iso".to_string()),
                output_folder: Some(out_dir.path().to_path_buf()),
                category_id: None,
                queue_id: None,
                media_format: None,
                connections: Some(4),
                headers: BTreeMap::new(),
            speed_limit_bps: None,
                description: String::new(),
                conflict_policy: None,
                start_immediately: true,
                probed: None,
            })
            .await
            .unwrap();

        tokio::time::sleep(Duration::from_millis(180)).await;
        engine.pause_task(&task.id).await.unwrap();
        engine.shutdown().await;
        task.id
    };

    // Reopen brand new Engine instance against same data_dir
    let engine2 = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx2 = engine2.subscribe();
    let tasks = engine2.list_tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, task_id);
    assert_eq!(tasks[0].status, TaskStatus::Paused);

    engine2.start_task(&task_id).await.unwrap();
    let completed = wait_for_completed(&mut rx2, &task_id).await;
    assert_eq!(completed.status, TaskStatus::Completed);

    let sha = engine2
        .verify_checksum(&task_id, ChecksumAlgorithm::Sha256)
        .await
        .unwrap();
    assert_eq!(sha, sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_relink_updates_expired_url_and_resumes_without_losing_progress() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024;

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    let task = engine
        .add_task(AddTaskOptions {
            url: server.url(&format!("/slow-first/{size}")),
            referer_url: Some("https://example.com/dl".to_string()),
            filename: Some("relink.zip".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(4),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(180)).await;
    engine.pause_task(&task.id).await.unwrap();

    // Relinking to a different file size MUST be rejected
    let bad_err = engine
        .relink_task(&task.id, &server.url("/file/1024"), BTreeMap::new())
        .await
        .unwrap_err();
    assert!(matches!(bad_err, CoreError::RelinkMismatch(_)));

    // Relinking to same-size mirror URL MUST succeed and preserve progress
    let new_url = server.url(&format!("/alt/{size}"));
    let relinked = engine
        .relink_task(&task.id, &new_url, BTreeMap::new())
        .await
        .unwrap();
    assert_eq!(relinked.url, new_url);

    engine.start_task(&task.id).await.unwrap();
    let completed = wait_for_completed(&mut rx, &task.id).await;
    let sha = engine
        .verify_checksum(&completed.id, ChecksumAlgorithm::Sha256)
        .await
        .unwrap();
    assert_eq!(sha, sha256_of_pattern(size, 1));
}

#[tokio::test]
async fn test_remove_task_with_delete_files_removes_target_and_meta() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let size = 4 * 1024 * 1024;

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url(&format!("/slow-first/{size}")),
            referer_url: None,
            filename: Some("to_delete.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(4),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(150)).await;
    let target = task.target_path();
    let meta = meta_path_for(&target);

    engine.remove_task(&task.id, true).await.unwrap();
    assert!(!target.exists(), "target file must be deleted");
    assert!(!meta.exists(), ".vdmmeta must be deleted");
    assert!(engine.list_tasks().unwrap().is_empty());
}

#[tokio::test]
async fn test_pause_cancels_slow_probe_immediately_without_writes() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url("/slow-probe/1048576"),
            referer_url: None,
            filename: Some("slow_probe.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(4),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: String::new(),
            conflict_policy: None,
            start_immediately: false,
            probed: Some(velocity_core::models::RemoteFile {
                url: server.url("/slow-probe/1048576"),
                final_url: server.url("/slow-probe/1048576"),
                filename: "slow_probe.bin".to_string(),
                file_size: Some(1_048_576),
                supports_range: true,
                etag: None,
                last_modified: None,
                content_type: None,
            }),
        })
        .await
        .unwrap();

    engine.start_task(&task.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;

    let started_pause = std::time::Instant::now();
    engine.pause_task(&task.id).await.unwrap();
    let pause_elapsed = started_pause.elapsed();

    assert!(
        pause_elapsed < Duration::from_millis(1200),
        "pause during 4s probe must cancel immediately, took {:?}",
        pause_elapsed
    );

    let paused = engine.get_task(&task.id).unwrap().unwrap();
    assert_eq!(paused.status, TaskStatus::Paused);
}

#[tokio::test]
async fn test_concurrent_start_task_does_not_spawn_duplicates_or_exceed_limit() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut settings = engine.get_settings().unwrap();
    settings.max_concurrent_downloads = 1;
    engine.save_settings(settings).await.unwrap();

    let mut ids = Vec::new();
    for i in 0..3 {
        let t = engine
            .add_task(AddTaskOptions {
                url: server.url("/slow-first/2097152"),
                referer_url: None,
                filename: Some(format!("cap_{i}.bin")),
                output_folder: Some(out_dir.path().to_path_buf()),
                category_id: None,
                queue_id: None,
                media_format: None,
                connections: Some(2),
                headers: BTreeMap::new(),
            speed_limit_bps: None,
                description: String::new(),
                conflict_policy: None,
                start_immediately: false,
                probed: None,
            })
            .await
            .unwrap();
        ids.push(t.id);
    }

    // Fire 3 concurrent start_task calls simultaneously
    let (r0, r1, r2) = tokio::join!(
        engine.start_task(&ids[0]),
        engine.start_task(&ids[1]),
        engine.start_task(&ids[2]),
    );
    r0.unwrap();
    r1.unwrap();
    r2.unwrap();

    let running_count = engine
        .list_tasks()
        .unwrap()
        .into_iter()
        .filter(|t| t.status == TaskStatus::Running)
        .count();
    assert_eq!(
        running_count, 1,
        "max_concurrent_downloads=1 must never be exceeded under concurrent start_task calls"
    );

    engine.pause_all().await.unwrap();
}

#[tokio::test]
async fn test_pause_on_non_range_stream_resets_stale_progress() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url("/slow-no-range/2097152"),
            referer_url: None,
            filename: Some("stream_only.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(4),
            headers: BTreeMap::new(),
            speed_limit_bps: None,
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(250)).await;
    engine.pause_task(&task.id).await.unwrap();

    let paused = engine.get_task(&task.id).unwrap().unwrap();
    assert_eq!(paused.status, TaskStatus::Paused);
    assert_eq!(
        paused.downloaded_bytes, 0,
        "non-resumable single stream without .vdmmeta must reset downloaded_bytes to 0 on pause"
    );
    assert!(
        paused.segments.is_empty(),
        "non-resumable stream must clear stale segments on pause"
    );
}
