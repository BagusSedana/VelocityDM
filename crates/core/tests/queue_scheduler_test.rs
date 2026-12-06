mod common;

use common::{sha256_of_pattern, MockServer};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use tempfile::tempdir;
use tokio::time::timeout;
use velocity_core::engine::Engine;
use velocity_core::events::EngineEvent;
use velocity_core::models::{
    AddTaskOptions, ChecksumAlgorithm, DownloadQueue, PostQueueAction, TaskStatus,
};
use velocity_core::platform::rewrite_mirror_url;

#[tokio::test]
async fn test_queue_executes_tasks_respecting_max_concurrent_and_triggers_post_action() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    // Create a custom queue with max_concurrent = 1 and PostQueueAction::ExitApp
    let queue = DownloadQueue {
        id: "night".to_string(),
        name: "Night Queue".to_string(),
        max_concurrent: 1,
        schedule_enabled: false,
        start_time_hhmm: Some("02:00".to_string()),
        stop_time_hhmm: Some("06:00".to_string()),
        post_action: PostQueueAction::ExitApp,
        is_running: false,
        is_builtin: false,
    };
    engine.upsert_queue(queue).unwrap();

    let size = 1024 * 1024;
    let mut task_ids = Vec::new();
    for i in 0..2 {
        let t = engine
            .add_task(AddTaskOptions {
                url: server.url(&format!("/file/{size}")),
                referer_url: None,
                filename: Some(format!("qfile_{i}.bin")),
                output_folder: Some(out_dir.path().to_path_buf()),
                category_id: None,
                queue_id: Some("night".to_string()),
                media_format: None,
                connections: Some(4),
                speed_limit_bps: None,
                headers: BTreeMap::new(),
                description: String::new(),
                conflict_policy: None,
                start_immediately: false,
                probed: None,
            })
            .await
            .unwrap();
        task_ids.push(t.id);
    }

    engine.start_queue("night").await.unwrap();

    let mut completed_count = 0usize;
    let mut triggered_action: Option<PostQueueAction> = None;

    timeout(Duration::from_secs(15), async {
        while completed_count < 2 || triggered_action.is_none() {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task }) if task_ids.contains(&task.id) => {
                    completed_count += 1;
                }
                Ok(EngineEvent::PostQueueActionTriggered { queue_id, action })
                    if queue_id == "night" =>
                {
                    triggered_action = Some(action);
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("queue must finish both tasks and trigger post-queue action");

    assert_eq!(completed_count, 2);
    assert_eq!(triggered_action, Some(PostQueueAction::ExitApp));
    for id in &task_ids {
        let sha = engine
            .verify_checksum(id, ChecksumAlgorithm::Sha256)
            .await
            .unwrap();
        assert_eq!(sha, sha256_of_pattern(size, 1));
    }
}

#[tokio::test]
async fn test_live_per_task_speed_limiter_throttles_transfer() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    // 512 KiB file capped at 256 KiB/s -> must take at least ~0.8s (vs <20ms unthrottled)
    let size = 512 * 1024;
    let started = Instant::now();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url(&format!("/file/{size}")),
            referer_url: None,
            filename: Some("throttled.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(2),
            speed_limit_bps: Some(256 * 1024),
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == task.id => break,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("throttled task must complete");

    assert!(
        started.elapsed() >= Duration::from_millis(650),
        "256 KiB/s limiter on 512 KiB file completed too fast: {:?}",
        started.elapsed()
    );
    assert_eq!(
        engine
            .verify_checksum(&task.id, ChecksumAlgorithm::Sha256)
            .await
            .unwrap(),
        sha256_of_pattern(size, 1)
    );
}

#[test]
fn test_mirror_url_rewrite_and_quoted_content_disposition() {
    assert_eq!(
        rewrite_mirror_url("https://github.com/org/repo/releases/download/v1/app.zip", "https://gh-proxy.com/"),
        "https://gh-proxy.com/https://github.com/org/repo/releases/download/v1/app.zip"
    );
    assert_eq!(
        rewrite_mirror_url("https://example.com/file.zip", "https://gh-proxy.com/"),
        "https://example.com/file.zip"
    );
    assert_eq!(
        velocity_core::transport::extract_filename(
            Some("attachment; filename=\"report; v2.pdf\""),
            "https://example.com/dl"
        ),
        "report; v2.pdf"
    );
}

#[tokio::test]
async fn test_verify_checksum_rejects_incomplete_task() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url("/file/1024"),
            referer_url: None,
            filename: Some("incomplete.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(1),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: false,
            probed: None,
        })
        .await
        .unwrap();

    assert_eq!(task.status, TaskStatus::Paused);
    assert!(
        engine
            .verify_checksum(&task.id, ChecksumAlgorithm::Sha256)
            .await
            .is_err(),
        "checksum must reject non-completed tasks"
    );
}

#[tokio::test]
async fn test_empty_queue_start_does_not_trigger_post_action() {
    let data_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    engine
        .upsert_queue(DownloadQueue {
            id: "empty_power".to_string(),
            name: "Empty Power Queue".to_string(),
            max_concurrent: 1,
            schedule_enabled: false,
            start_time_hhmm: None,
            stop_time_hhmm: None,
            post_action: PostQueueAction::Shutdown,
            is_running: false,
            is_builtin: false,
        })
        .unwrap();

    engine.start_queue("empty_power").await.unwrap();

    // Must NOT emit PostQueueActionTriggered for a queue that ran 0 tasks!
    let got_power = timeout(Duration::from_millis(300), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::PostQueueActionTriggered { queue_id, .. })
                    if queue_id == "empty_power" =>
                {
                    return true;
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return false,
            }
        }
    })
    .await
    .unwrap_or(false);

    assert!(
        !got_power,
        "starting an empty queue must NEVER trigger OS Shutdown/Sleep/ExitApp"
    );
}

#[test]
fn test_daily_scheduler_fires_once_per_day_minute_and_again_next_day() {
    use std::collections::HashMap;
    use velocity_core::services::queue_service::should_fire_once_at;

    let mut seen: HashMap<String, String> = HashMap::new();
    assert!(should_fire_once_at(&mut seen, "start:main", "2026-12-06 02:00"));
    assert!(
        !should_fire_once_at(&mut seen, "start:main", "2026-12-06 02:00"),
        "must not re-fire in the same minute of the same day"
    );
    assert!(
        should_fire_once_at(&mut seen, "start:main", "2026-12-07 02:00"),
        "must fire again at 02:00 on Day 2"
    );
}

#[tokio::test]
async fn test_delete_queue_clears_task_queue_id_and_pause_all_respects_waiting() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();

    // Limit global concurrency to 1 so second task enters Waiting
    let mut settings = engine.get_settings().unwrap();
    settings.max_concurrent_downloads = 1;
    engine.save_settings(settings).await.unwrap();

    engine
        .upsert_queue(DownloadQueue {
            id: "temp_q".to_string(),
            name: "Temp Queue".to_string(),
            max_concurrent: 1,
            schedule_enabled: false,
            start_time_hhmm: None,
            stop_time_hhmm: None,
            post_action: PostQueueAction::None,
            is_running: false,
            is_builtin: false,
        })
        .unwrap();

    let t1 = engine
        .add_task(AddTaskOptions {
            url: server.url("/slow-no-range/524288"),
            referer_url: None,
            filename: Some("t1.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: Some("temp_q".to_string()),
            media_format: None,
            connections: Some(1),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    let t2 = engine
        .add_task(AddTaskOptions {
            url: server.url("/slow-no-range/524288"),
            referer_url: None,
            filename: Some("t2.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: Some("temp_q".to_string()),
            media_format: None,
            connections: Some(1),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    assert_eq!(engine.get_task(&t2.id).unwrap().unwrap().status, TaskStatus::Waiting);

    // pause_all must pause BOTH without spuriously starting t2
    engine.pause_all().await.unwrap();
    assert_eq!(engine.get_task(&t1.id).unwrap().unwrap().status, TaskStatus::Paused);
    assert_eq!(engine.get_task(&t2.id).unwrap().unwrap().status, TaskStatus::Paused);

    // delete_queue must clear queue_id on assigned tasks
    engine.delete_queue("temp_q").await.unwrap();
    assert_eq!(engine.get_task(&t1.id).unwrap().unwrap().queue_id, None);
    assert_eq!(engine.get_task(&t2.id).unwrap().unwrap().queue_id, None);
}

#[tokio::test]
async fn test_pausing_active_queued_task_advances_next_task_in_queue() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    engine
        .upsert_queue(DownloadQueue {
            id: "adv_q".to_string(),
            name: "Advance Queue".to_string(),
            max_concurrent: 1,
            schedule_enabled: false,
            start_time_hhmm: None,
            stop_time_hhmm: None,
            post_action: PostQueueAction::None,
            is_running: false,
            is_builtin: false,
        })
        .unwrap();

    let t1 = engine
        .add_task(AddTaskOptions {
            url: server.url("/slow-no-range/524288"),
            referer_url: None,
            filename: Some("slow1.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: Some("adv_q".to_string()),
            media_format: None,
            connections: Some(1),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: false,
            probed: None,
        })
        .await
        .unwrap();

    let t2 = engine
        .add_task(AddTaskOptions {
            url: server.url("/file/65536"),
            referer_url: None,
            filename: Some("fast2.bin".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: Some("adv_q".to_string()),
            media_format: None,
            connections: Some(2),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: false,
            probed: None,
        })
        .await
        .unwrap();

    engine.start_queue("adv_q").await.unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    // Pause active t1 -> queue scheduler must advance and complete t2!
    engine.pause_task(&t1.id).await.unwrap();

    timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task }) if task.id == t2.id => break,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("pausing first queued task must advance and finish second queued task");
}
