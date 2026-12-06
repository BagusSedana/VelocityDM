mod common;

use common::MockServer;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::Duration;
use tempfile::tempdir;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use velocity_core::engine::Engine;
use velocity_core::events::EngineEvent;
use velocity_core::models::AddTaskOptions;
use velocity_core::packs::ytdlp_pack::{parse_ytdlp_percent, YtDlpPack};
use velocity_core::packs::DownloadPack;
use velocity_core::services::bridge_service::BrowserBridgeService;

#[tokio::test]
async fn test_browser_bridge_enforces_origin_and_pairing_auth_then_creates_task() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let pairing_code = engine.get_settings().unwrap().pairing_code;

    let bridge = BrowserBridgeService::start(std::sync::Arc::clone(&engine), &[0])
        .await
        .unwrap();
    let port = bridge.port();
    let ws_url = format!("ws://127.0.0.1:{port}");

    // 1. Malicious website Origin MUST be rejected at WebSocket handshake
    let mut bad_req = ws_url.clone().into_client_request().unwrap();
    bad_req
        .headers_mut()
        .insert("Origin", "https://evil-site.example".parse().unwrap());
    assert!(
        connect_async(bad_req).await.is_err(),
        "bridge must reject web page origins"
    );

    // 2. Valid chrome-extension:// Origin connects cleanly
    let mut ext_req = ws_url.into_client_request().unwrap();
    ext_req
        .headers_mut()
        .insert("Origin", "chrome-extension://abcdef123456".parse().unwrap());
    let (mut ws, _) = connect_async(ext_req).await.unwrap();

    // Send hello without token -> authenticated: false
    ws.send(Message::Text(
        json!({"type":"hello","protocolVersion":1,"extensionVersion":"0.1.0","token":null})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let ack: Value = serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(ack["type"], "helloAck");
    assert_eq!(ack["authenticated"], false);

    // Unauthenticated createTask MUST be rejected
    ws.send(Message::Text(
        json!({"type":"createTask","url":server.url("/file/1024"),"headers":{},"source":"download"})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let err_msg: Value = serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(err_msg["type"], "error");
    assert_eq!(err_msg["code"], "unauthorized");

    // Pair with valid pairing code -> receive persistent token
    ws.send(Message::Text(
        json!({"type":"pairRequest","code":pairing_code})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let pair_res: Value = serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(pair_res["type"], "pairResult");
    assert_eq!(pair_res["ok"], true);
    assert!(pair_res["token"].as_str().unwrap().len() >= 16);

    // Now createTask succeeds and creates a real Task in Engine!
    ws.send(Message::Text(
        json!({
            "type":"createTask",
            "url":server.url("/file/65536"),
            "filename":"from_browser.bin",
            "headers":{"Referer":"https://example.com"},
            "source":"download"
        })
        .to_string()
        .into(),
    ))
    .await
    .unwrap();
    let created: Value = serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(created["type"], "createTaskResult");
    assert_eq!(created["ok"], true);
    assert!(created["taskId"].as_str().is_some());

    bridge.stop();
}

#[tokio::test]
async fn test_hls_pack_downloads_and_assembles_m3u8_stream_byte_exact() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    let url = server.url("/hls/master.m3u8");
    let task = engine
        .add_task(AddTaskOptions {
            url,
            referer_url: None,
            filename: Some("lecture_stream.ts".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            connections: Some(4),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    assert_eq!(task.pack_id, "hls");

    let completed = timeout(Duration::from_secs(15), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == task.id => return t,
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == task.id => {
                    panic!("HLS task failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("HLS task must complete");

    let disk_bytes = std::fs::read(completed.target_path()).unwrap();
    let mut expected = Vec::new();
    for seg_idx in 0..4u8 {
        expected.extend_from_slice(&common::generate_pattern(64 * 1024, seg_idx + 10));
    }
    assert_eq!(disk_bytes.len(), expected.len());
    assert_eq!(
        hex::encode(Sha256::digest(&disk_bytes)),
        hex::encode(Sha256::digest(&expected))
    );
}

#[test]
fn test_ytdlp_pack_url_matching_and_progress_parser() {
    let pack = YtDlpPack::new(None);
    assert_eq!(pack.id(), "ytdlp");
    assert_eq!(pack.priority(), 30);

    assert!(pack.matches("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
    assert!(pack.matches("https://youtu.be/dQw4w9WgXcQ"));
    assert!(pack.matches("https://www.bilibili.com/video/BV1xx411c7mD"));
    assert!(pack.matches("https://vimeo.com/123456789"));
    assert!(!pack.matches("https://cdn.example.com/archive.zip"));
    assert!(!pack.matches("ftp://youtube.com/watch?v=1"));

    assert_eq!(
        parse_ytdlp_percent("[download]  42.5% of   15.20MiB at    3.41MiB/s ETA 00:03"),
        Some(42.5)
    );
    assert_eq!(parse_ytdlp_percent("[download] 100% of 10.00MiB in 00:02"), Some(100.0));
    assert_eq!(parse_ytdlp_percent("[info] Extracting URL: https://youtu.be/abc"), None);
}
