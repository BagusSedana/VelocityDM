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
            media_format: None,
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

#[tokio::test]
async fn test_ytdlp_pack_resolves_merged_mkv_filepath_and_removes_zero_byte_placeholder() {
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let bin_dir = data_dir.path().join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();

    // Create a mock yt-dlp script inside {data_dir}/bin/ that outputs a merged .mkv file
    // even when -o requested .mp4, verifying C1 (0-byte placeholder cleanup + final filename update)
    #[cfg(windows)]
    {
        let script = r#"@echo off
setlocal enabledelayedexpansion
set "MODE=download"
set "OUT="
:parse
if "%~1"=="" goto done
if "%~1"=="--dump-single-json" set "MODE=probe"
if "%~1"=="-o" (
    set "OUT=%~2"
    shift
)
shift
goto parse
:done
if "%MODE%"=="probe" (
    echo {"title":"DemoClip","ext":"mp4","filesize":4096}
    exit /b 0
)
set "FINAL=%OUT:.mp4=.mkv%"
echo VDM_PROG^|2048^|4096^|4096^|1024^|2^|50.0%%
powershell -NoProfile -Command "[IO.File]::WriteAllBytes('%FINAL%', (1..4096 | ForEach-Object { [byte]($_ %% 251) }))"
echo VDM_FINAL:%FINAL%
exit /b 0
"#;
        std::fs::write(bin_dir.join("yt-dlp.cmd"), script).unwrap();
    }

    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = r#"#!/bin/sh
MODE="download"
OUT=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dump-single-json) MODE="probe" ;;
    -o) shift; OUT="$1" ;;
  esac
  shift
done
if [ "$MODE" = "probe" ]; then
  echo '{"title":"DemoClip","ext":"mp4","filesize":4096}'
  exit 0
fi
FINAL="${OUT%.mp4}.mkv"
echo "VDM_PROG|2048|4096|4096|1024|2|50.0%"
dd if=/dev/zero of="$FINAL" bs=4096 count=1 2>/dev/null
echo "VDM_FINAL:$FINAL"
exit 0
"#;
        let bin_path = bin_dir.join("yt-dlp");
        std::fs::write(&bin_path, script).unwrap();
        std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    let task = engine
        .add_task(AddTaskOptions {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            referer_url: None,
            filename: Some("DemoClip.mp4".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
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

    assert_eq!(task.pack_id, "ytdlp");

    let completed = timeout(Duration::from_secs(15), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == task.id => return t,
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == task.id => {
                    panic!("yt-dlp mock task failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("yt-dlp mock task must complete");

    assert_eq!(completed.filename, "DemoClip.mkv");
    assert_eq!(completed.total_size, Some(4096));
    assert_eq!(completed.downloaded_bytes, 4096);
    assert!(completed.target_path().exists());
    assert_eq!(std::fs::metadata(completed.target_path()).unwrap().len(), 4096);
    assert!(
        !out_dir.path().join("DemoClip.mp4").exists(),
        "0-byte placeholder must be removed when yt-dlp outputs a different container path"
    );
}

#[tokio::test]
async fn test_hls_pack_rejects_encrypted_playlist_and_cleans_up_on_cancel() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    // 1. Encrypted HLS (#EXT-X-KEY) must fail fast with an explicit error, NOT complete with ciphertext
    let enc_task = engine
        .add_task(AddTaskOptions {
            url: server.url("/hls/encrypted.m3u8"),
            referer_url: None,
            filename: Some("enc.ts".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(2),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    let err_msg = timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == enc_task.id => {
                    return error;
                }
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == enc_task.id => {
                    panic!("encrypted HLS stream must NOT succeed with unplayable ciphertext");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("encrypted HLS task must fail fast");
    assert!(
        err_msg.to_ascii_lowercase().contains("encrypt"),
        "expected encryption error message, got: {err_msg}"
    );

    // 2. Cancelling a slow HLS stream must stop cleanly and remove temp segment dir
    let slow_task = engine
        .add_task(AddTaskOptions {
            url: server.url("/hls/slow.m3u8"),
            referer_url: None,
            filename: Some("slow_hls.ts".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: None,
            connections: Some(2),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;
    engine.pause_task(&slow_task.id).await.unwrap();

    let parts_dir = out_dir.path().join("slow_hls.ts.hls_parts");
    assert!(
        !parts_dir.exists(),
        "HLS temp parts directory must be cleaned up on pause/cancel"
    );
}

#[tokio::test]
async fn test_bridge_pairing_lockout_reauth_and_live_settings_toggle() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();

    let settings = engine.get_settings().unwrap();
    // Pairing code must have >= 8 entropy characters (VDM-XXXX-XXXX)
    assert!(
        settings.pairing_code.len() >= 13,
        "pairing code must have higher entropy than 4 hex chars, got {}",
        settings.pairing_code
    );

    let bridge = BrowserBridgeService::start(std::sync::Arc::clone(&engine), &[0])
        .await
        .unwrap();
    let ws_url = format!("ws://127.0.0.1:{}", bridge.port());

    let mut req = ws_url.clone().into_client_request().unwrap();
    req.headers_mut()
        .insert("Origin", "chrome-extension://testext".parse().unwrap());
    let (mut ws, _) = connect_async(req).await.unwrap();

    // 5 bad attempts trigger lockout
    for i in 0..5 {
        ws.send(Message::Text(
            json!({"type":"pairRequest","code":format!("WRONG-{i}")})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        let res: Value =
            serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
        assert_eq!(res["ok"], false);
    }

    // 6th attempt even with the REAL pairing code must be locked out!
    ws.send(Message::Text(
        json!({"type":"pairRequest","code":settings.pairing_code})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let locked: Value =
        serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(locked["ok"], false);
    assert!(
        locked["error"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("too many"),
        "expected lockout error, got: {locked}"
    );

    // Token re-auth via Hello still works cleanly and SubscribeTasks returns snapshot
    ws.send(Message::Text(
        json!({
            "type":"hello",
            "protocolVersion":1,
            "extensionVersion":"0.1.0",
            "token":settings.bridge_token
        })
        .to_string()
        .into(),
    ))
    .await
    .unwrap();
    let ack: Value =
        serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(ack["authenticated"], true);

    ws.send(Message::Text(json!({"type":"subscribeTasks"}).to_string().into()))
        .await
        .unwrap();
    let snap: Value =
        serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(snap["type"], "taskSnapshot");

    // RelinkCapture without active target returns error instead of silent drop
    ws.send(Message::Text(
        json!({"type":"relinkCapture","url":server.url("/file/1024"),"headers":{}})
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let relink_err: Value =
        serde_json::from_str(&ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(relink_err["type"], "error");

    bridge.stop();
    drop(ws);
    tokio::time::sleep(Duration::from_millis(80)).await;
    // After stop(), disconnecting client MUST NOT overwrite bridge status back to Some(port)
    assert_eq!(engine.get_bridge_status().0, None);

    // Live toggle browser_bridge_enabled via Engine::save_settings
    engine.start_background_services().await;
    assert!(engine.get_bridge_status().0.is_some());

    let mut off = engine.get_settings().unwrap();
    off.browser_bridge_enabled = false;
    engine.save_settings(off).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(engine.get_bridge_status().0, None);

    let mut on = engine.get_settings().unwrap();
    on.browser_bridge_enabled = true;
    engine.save_settings(on).await.unwrap();
    assert!(engine.get_bridge_status().0.is_some());

    engine.shutdown().await;
}
