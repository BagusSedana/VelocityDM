mod common;

use common::MockServer;
use std::collections::BTreeMap;
use std::time::Duration;
use tempfile::tempdir;
use tokio::time::timeout;
use velocity_core::engine::Engine;
use velocity_core::events::EngineEvent;
use velocity_core::models::{AddTaskOptions, AppSettings, MediaFormat, SecurityStatus};
use velocity_core::packs::gdrive_pack::{extract_gdrive_file_id, parse_gdrive_confirm_url};
use velocity_core::packs::http_pack::{
    extract_html_embedded_media_url, looks_like_html_gate_page,
};
use velocity_core::packs::ytdlp_pack::{
    derive_provisional_media_filename, escape_ytdlp_output_template,
    parse_instagram_graphql_dump, sanitize_media_title, YtDlpPack,
};
use velocity_core::packs::DownloadPack;
use velocity_core::security::{
    detect_magic_bytes, has_suspicious_filename, is_extension_spoofed, needs_deep_av_scan,
    scan_downloaded_file, MagicKind,
};

#[test]
fn test_security_shield_detects_magic_byte_spoofing_and_filename_tricks() {
    // Disguised Windows PE executable claiming to be .mp4
    let fake_mp4 = b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00";
    let magic = detect_magic_bytes(fake_mp4);
    assert_eq!(magic, MagicKind::WindowsPe);
    assert!(is_extension_spoofed("holiday_video.mp4", &magic));
    assert!(needs_deep_av_scan("holiday_video.mp4", &magic, true, false));

    // Disguised macOS Mach-O executable claiming to be .mp3
    let fake_mp3 = b"\xCF\xFA\xED\xFE\x07\x00\x00\x01";
    let mach_magic = detect_magic_bytes(fake_mp3);
    assert_eq!(mach_magic, MagicKind::MacOsMachO);
    assert!(is_extension_spoofed("chill_lofi.mp3", &mach_magic));

    // Genuine MP4 video skips heavy OS AV scan (fast path!)
    let real_mp4 = b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00";
    let mp4_magic = detect_magic_bytes(real_mp4);
    assert_eq!(mp4_magic, MagicKind::Mp4Media);
    assert!(!is_extension_spoofed("clip.mp4", &mp4_magic));
    assert!(!needs_deep_av_scan("clip.mp4", &mp4_magic, false, false));

    // Genuine MP3 audio skips heavy OS AV scan (fast path!)
    let real_mp3 = b"ID3\x03\x00\x00\x00\x00\x00\x21";
    let mp3_magic = detect_magic_bytes(real_mp3);
    assert_eq!(mp3_magic, MagicKind::Mp3Audio);
    assert!(!is_extension_spoofed("track.mp3", &mp3_magic));
    assert!(!needs_deep_av_scan("track.mp3", &mp3_magic, false, false));

    // Double-extension (including AutoRename " (1)" suffix) & Unicode RTLO filename tricks
    assert!(has_suspicious_filename("movie.mp4.exe"));
    assert!(has_suspicious_filename("movie.mp4 (1).exe"));
    assert!(has_suspicious_filename("invoice.pdf.scr"));
    assert!(has_suspicious_filename("song\u{202E}3pm.exe"));
    assert!(!has_suspicious_filename("archive.tar.gz"));
    assert!(!has_suspicious_filename("lecture.01.mp4"));

    // sanitize_filename must strip RTLO override characters before saving to disk
    let cleaned = velocity_core::file_writer::sanitize_filename("song\u{202E}3pm.exe");
    assert!(!cleaned.contains('\u{202E}'));
}

#[tokio::test]
async fn test_security_scan_flags_spoofed_mp4_immediately_and_fast_passes_real_mp3() {
    let dir = tempdir().unwrap();

    // Disable external network lookup & deep AV for deterministic unit timing
    let mut settings = AppSettings::default();
    settings.security_scan_enabled = true;
    settings.security_hash_lookup_enabled = false;
    settings.security_deep_av_for_executables = false;

    let fake_path = dir.path().join("vacation.mp4");
    std::fs::write(&fake_path, b"MZ\x90\x00\x03\x00\x00\x00This program cannot be run").unwrap();
    let bad_report = scan_downloaded_file(&fake_path, "vacation.mp4", "https://evil.example/v.mp4", &settings).await;
    assert_eq!(bad_report.status, SecurityStatus::Malicious);
    assert!(bad_report.spoofing_detected);
    assert!(bad_report.sha256.is_some());

    // Unverified executable without AV/reputation MUST be Warning, never falsely Clean
    let exe_path = dir.path().join("installer.exe");
    std::fs::write(&exe_path, b"MZ\x90\x00\x03\x00\x00\x00installer-bytes").unwrap();
    let unverified_exe = scan_downloaded_file(&exe_path, "installer.exe", "https://cdn.example/installer.exe", &settings).await;
    assert_eq!(unverified_exe.status, SecurityStatus::Warning);

    // HTML webpage accidentally saved as .mp4 MUST be Warning, never falsely Clean
    let html_mp4_path = dir.path().join("broken_wrapper.mp4");
    std::fs::write(&html_mp4_path, b"<!DOCTYPE html><html><title>Are you a human?</title></html>").unwrap();
    let html_report = scan_downloaded_file(&html_mp4_path, "broken_wrapper.mp4", "https://host.example/broken.mp4", &settings).await;
    assert_eq!(html_report.status, SecurityStatus::Warning);
    assert_eq!(html_report.magic_type.as_deref(), Some("HTML Webpage"));

    let good_path = dir.path().join("podcast.mp3");
    std::fs::write(&good_path, b"ID3\x03\x00\x00\x00\x00\x00\x10sample-mp3-audio-frames").unwrap();
    let ok_report = scan_downloaded_file(&good_path, "podcast.mp3", "https://cdn.example/p.mp3", &settings).await;
    assert_eq!(ok_report.status, SecurityStatus::Clean);
    assert!(!ok_report.spoofing_detected);
    assert!(!ok_report.av_scanned, "clean MP3 fast-path must skip heavy OS AV scan");
    assert_eq!(ok_report.magic_type.as_deref(), Some("MP3 Audio"));
}

#[test]
fn test_google_drive_and_universal_media_pack_matching() {
    assert_eq!(
        extract_gdrive_file_id("https://drive.google.com/file/d/1AbC_dEf-12345/view?usp=sharing"),
        Some("1AbC_dEf-12345".to_string())
    );
    assert_eq!(
        extract_gdrive_file_id("https://drive.google.com/open?id=XYZ_987"),
        Some("XYZ_987".to_string())
    );
    assert_eq!(
        extract_gdrive_file_id("https://docs.google.com/uc?id=DOC_555&export=download"),
        Some("DOC_555".to_string())
    );
    assert_eq!(
        extract_gdrive_file_id("https://drive.usercontent.google.com/download?id=ZZZ123&export=download"),
        Some("ZZZ123".to_string())
    );
    assert_eq!(extract_gdrive_file_id("https://drive.google.com/drive/folders/123"), None);
    assert_eq!(extract_gdrive_file_id("https://example.com/file/d/123"), None);

    let html = r#"<form id="download-form" action="https://drive.usercontent.google.com/download"><input type="hidden" name="confirm" value="t"><input type="hidden" name="uuid" value="abc-999"></form>"#;
    assert_eq!(
        parse_gdrive_confirm_url("FILE1", html).as_deref(),
        Some("https://drive.usercontent.google.com/download?id=FILE1&export=download&confirm=t&uuid=abc-999")
    );

    let ytdlp = YtDlpPack::new(None);
    assert!(ytdlp.matches("https://music.youtube.com/watch?v=abc123"));
    assert!(ytdlp.matches("https://soundcloud.com/artist/track"));
    assert!(ytdlp.matches("https://myband.bandcamp.com/track/demo"));
    assert!(ytdlp.matches("https://old.reddit.com/r/videos/comments/abc/demo"));
    assert!(ytdlp.matches("https://vt.tiktok.com/ZS8abc123/"));
    assert!(ytdlp.matches("https://x.com/user/status/123456"));

    // Media titles containing '/' (e.g. "OFFICIAL M/V") must NEVER be truncated at '/'
    assert_eq!(
        sanitize_media_title("LE SSERAFIM (르세라핌) 'ANTIFRAGILE' OFFICIAL M/V", "webm"),
        "LE SSERAFIM (르세라핌) 'ANTIFRAGILE' OFFICIAL M-V.webm"
    );
    assert_eq!(
        sanitize_media_title("AC/DC - Back In Black (100% Live)", "mp3"),
        "AC-DC - Back In Black (100% Live).mp3"
    );
    assert_eq!(
        escape_ytdlp_output_template(std::path::Path::new("C:\\Downloads\\100% Pure.mp3")),
        "C:\\Downloads\\100%% Pure.mp3"
    );

    // Spotify regional URL canonicalization for public oEmbed title search helper
    assert_eq!(
        velocity_core::platform::canonicalize_spotify_url(
            "https://open.spotify.com/intl-id/track/3hEfpBHxgieRLz4t3kLNEg?si=400b12ce51f047b1"
        )
        .unwrap(),
        "https://open.spotify.com/track/3hEfpBHxgieRLz4t3kLNEg"
    );
    assert!(velocity_core::platform::canonicalize_spotify_url("https://evil.example/track/123").is_err());

    // HTML video player wrapper extraction (e.g. cdn.vifey.de Plyr wrapper with multiline <source> and #t=0.1)
    let vifey_html = r#"<!DOCTYPE html><html><body><video id="p" playsinline>
        <source
            src="https://cdn2.slicedrive.com/rujPCMi41.mp4#t=0.1"
            type="video/mp4"
        >
    </video></body></html>"#;
    assert_eq!(
        extract_html_embedded_media_url("https://cdn.vifey.de/rujPCMi41.mp4", vifey_html).as_deref(),
        Some("https://cdn2.slicedrive.com/rujPCMi41.mp4")
    );
    assert_eq!(
        extract_html_embedded_media_url(
            "https://example.com/watch/1",
            r#"<html><video src="/cdn/clip.webm#t=2"></video></html>"#
        )
        .as_deref(),
        Some("https://example.com/cdn/clip.webm")
    );
    assert!(looks_like_html_gate_page(
        "<html><head><title>workupload - Are you a human?</title></head></html>"
    ));
    assert!(!looks_like_html_gate_page(vifey_html));
}

#[tokio::test]
async fn test_http_pack_unwraps_html_video_wrapper_and_rejects_human_verification_gate() {
    use axum::{http::header, routing::get, Router};
    use tokio::net::TcpListener;

    let video_bytes: Vec<u8> = {
        let mut v = b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00".to_vec();
        v.extend_from_slice(&common::generate_pattern(16 * 1024, 77));
        v
    };
    let expected_video = video_bytes.clone();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let real_video_url = format!("{base}/real/video.mp4");
    let wrapper_html = format!(
        "<!DOCTYPE html><html><body><video><source src=\"{real_video_url}#t=0.1\" type=\"video/mp4\"></video></body></html>"
    );

    let app = Router::new()
        .route(
            "/wrapper/clip.mp4",
            get(move || {
                let body = wrapper_html.clone();
                async move { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], body) }
            }),
        )
        .route(
            "/real/video.mp4",
            get(move || {
                let body = video_bytes.clone();
                async move { ([(header::CONTENT_TYPE, "video/mp4")], body) }
            }),
        )
        .route(
            "/download/gate123",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html><head><title>workupload - Are you a human?</title></head><body>Verify</body></html>",
                )
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut settings = engine.get_settings().unwrap();
    settings.security_hash_lookup_enabled = false;
    settings.security_deep_av_for_executables = false;
    engine.save_settings(settings).await.unwrap();

    // 1. HTML player wrapper URL automatically unwraps and downloads the real MP4 video bytes!
    let mut rx = engine.subscribe();
    let task = engine
        .add_task(AddTaskOptions {
            url: format!("{base}/wrapper/clip.mp4"),
            referer_url: None,
            filename: None,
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

    let done = timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == task.id => return t,
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == task.id => {
                    panic!("wrapper video download failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("wrapped video must complete");

    let on_disk = std::fs::read(done.target_path()).unwrap();
    assert_eq!(on_disk, expected_video);

    // 2. CAPTCHA / human-verification HTML gate fails with actionable Browser Extension hint!
    let gate_task = engine
        .add_task(AddTaskOptions {
            url: format!("{base}/download/gate123"),
            referer_url: None,
            filename: None,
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

    let gate_err = timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == gate_task.id => {
                    return error;
                }
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == gate_task.id => {
                    panic!("CAPTCHA HTML gate page must NOT complete as a valid file");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("CAPTCHA gate task must fail cleanly");
    assert!(
        gate_err.to_ascii_lowercase().contains("browser extension"),
        "expected helpful browser extension guidance, got: {gate_err}"
    );
}

#[tokio::test]
async fn test_engine_rejects_spotify_drm_honestly_and_auto_scans_completed_download() {
    let server = MockServer::start().await;
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();
    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();

    // Turn off remote hash lookup during local integration test so it completes in milliseconds offline
    let mut settings = engine.get_settings().unwrap();
    settings.security_hash_lookup_enabled = false;
    settings.security_deep_av_for_executables = false;
    engine.save_settings(settings).await.unwrap();

    // Spotify DRM links must return a clear, honest error
    let spotify_err = engine
        .probe_url("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT", BTreeMap::new())
        .await
        .unwrap_err();
    assert!(
        spotify_err.to_string().to_ascii_lowercase().contains("drm"),
        "expected honest DRM explanation for Spotify, got: {spotify_err}"
    );

    // Real completed download automatically runs Security Shield & populates security_report + sha256!
    let mut rx = engine.subscribe();
    let task = engine
        .add_task(AddTaskOptions {
            url: server.url("/file/65536"),
            referer_url: None,
            filename: Some("safe_clip.mp4".to_string()),
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: Some(MediaFormat::Auto),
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

    let scanned = timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskUpdated { task: t }) if t.id == task.id => {
                    if let Some(ref rep) = t.security_report {
                        if rep.status == SecurityStatus::Clean {
                            return t;
                        }
                    }
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("completed task must automatically receive Clean security_report");

    assert!(scanned.security_report.unwrap().sha256.is_some());
}

#[test]
fn test_instagram_graphql_parser_and_instant_provisional_filenames() {
    assert_eq!(
        derive_provisional_media_filename("https://www.instagram.com/p/DgMi_0OPHBj/", MediaFormat::Auto),
        "instagram_DgMi_0OPHBj.mp4"
    );
    assert_eq!(
        derive_provisional_media_filename("https://youtu.be/pyf8cbqyfPs?si=abc", MediaFormat::AudioMp3),
        "youtube_pyf8cbqyfPs.mp3"
    );

    // 1. Single photo feed post (XIGPolarisImageMedia)
    let single_photo_json: serde_json::Value = serde_json::json!({
        "data": {
            "xig_polaris_media": {
                "__typename": "XIGPolarisImageMedia",
                "code": "DgPOX5TPEVE",
                "if_not_gated_logged_out": {
                    "code": "DgPOX5TPEVE",
                    "user": { "username": "blackowl.scbd" },
                    "image_versions2": {
                        "candidates": [
                            { "url": "https://instagram.example.cdn/full_res_1088.jpg" },
                            { "url": "https://instagram.example.cdn/thumb_320.jpg" }
                        ]
                    }
                }
            }
        }
    });
    let photo_post = parse_instagram_graphql_dump(&single_photo_json).expect("must parse IG photo feed");
    assert_eq!(photo_post.username, "blackowl.scbd");
    assert_eq!(photo_post.code, "DgPOX5TPEVE");
    assert_eq!(photo_post.items.len(), 1);
    assert!(!photo_post.items[0].is_video);
    assert_eq!(photo_post.items[0].ext, "jpg");
    assert_eq!(photo_post.items[0].url, "https://instagram.example.cdn/full_res_1088.jpg");

    // 2. Multi-slide mixed video + photo carousel feed post
    let carousel_json: serde_json::Value = serde_json::json!({
        "data": {
            "xig_polaris_media": {
                "__typename": "XIGPolarisCarouselMedia",
                "if_not_gated_logged_out": {
                    "code": "Dgm5ZQjkwRl",
                    "user": { "username": "blackowl.jkt" },
                    "carousel_media": [
                        {
                            "video_versions": [{ "url": "https://instagram.example.cdn/slide1.mp4" }],
                            "image_versions2": { "candidates": [{ "url": "https://instagram.example.cdn/cover1.jpg" }] }
                        },
                        {
                            "image_versions2": { "candidates": [{ "url": "https://instagram.example.cdn/slide2.jpg" }] }
                        }
                    ]
                }
            }
        }
    });
    let carousel_post = parse_instagram_graphql_dump(&carousel_json).expect("must parse IG carousel");
    assert_eq!(carousel_post.items.len(), 2);
    assert!(carousel_post.items[0].is_video);
    assert_eq!(carousel_post.items[0].ext, "mp4");
    assert!(!carousel_post.items[1].is_video);
    assert_eq!(carousel_post.items[1].ext, "jpg");
}

#[tokio::test]
#[ignore = "Live network verification against real Instagram video, photo feed, and carousel posts"]
async fn live_instagram_video_and_feed_e2e_verification() {
    let data_dir = tempdir().unwrap();
    let out_dir = tempdir().unwrap();

    // Copy installed yt-dlp.exe & ffmpeg.exe into isolated test data_dir/bin if present in AppData
    if let Ok(appdata) = std::env::var("APPDATA") {
        let src_bin = std::path::PathBuf::from(appdata)
            .join("com.velocitydm.desktop")
            .join("bin");
        let dst_bin = data_dir.path().join("bin");
        std::fs::create_dir_all(&dst_bin).unwrap();
        for name in ["yt-dlp.exe", "ffmpeg.exe", "yt-dlp", "ffmpeg"] {
            let s = src_bin.join(name);
            if s.is_file() {
                let _ = std::fs::copy(&s, dst_bin.join(name));
            }
        }
    }

    let engine = Engine::open(data_dir.path().to_path_buf()).unwrap();
    let mut rx = engine.subscribe();

    // 1. Test Instagram Video Post (https://www.instagram.com/p/DgMi_0OPHBj/) + instant add_task (< 100ms!)
    let t0 = std::time::Instant::now();
    let vid_task = engine
        .add_task(AddTaskOptions {
            url: "https://www.instagram.com/p/DgMi_0OPHBj/".to_string(),
            referer_url: None,
            filename: None,
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: Some(MediaFormat::Auto),
            connections: Some(8),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();
    let add_vid_ms = t0.elapsed().as_millis();
    println!("IG VIDEO add_task latency: {add_vid_ms} ms (provisional: {})", vid_task.filename);
    assert!(add_vid_ms < 200, "add_task must be instant (<200ms), took {add_vid_ms}ms");

    let vid_done = timeout(Duration::from_secs(90), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskUpdated { task: t }) if t.id == vid_task.id => {
                    if let Some(ref rep) = t.security_report {
                        if rep.status == SecurityStatus::Clean {
                            return t;
                        }
                    }
                }
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == vid_task.id => {
                    panic!("IG video download failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("IG video download + Security Shield must complete");

    let vid_bytes = std::fs::read(vid_done.target_path()).unwrap();
    println!(
        "IG VIDEO completed: {} ({} bytes, magic={:?})",
        vid_done.filename,
        vid_bytes.len(),
        detect_magic_bytes(&vid_bytes[..vid_bytes.len().min(64)])
    );
    assert!(vid_bytes.len() > 100_000);
    assert_eq!(detect_magic_bytes(&vid_bytes[..64]), MagicKind::Mp4Media);

    // 2. Test Instagram Single Photo Feed Post (https://www.instagram.com/p/DgPOX5TPEVE/)
    let t1 = std::time::Instant::now();
    let feed_task = engine
        .add_task(AddTaskOptions {
            url: "https://www.instagram.com/p/DgPOX5TPEVE/".to_string(),
            referer_url: None,
            filename: None,
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: Some(MediaFormat::Auto),
            connections: Some(8),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();
    let add_feed_ms = t1.elapsed().as_millis();
    println!("IG PHOTO FEED add_task latency: {add_feed_ms} ms (provisional: {})", feed_task.filename);
    assert!(add_feed_ms < 200, "add_task must be instant (<200ms), took {add_feed_ms}ms");

    let feed_done = timeout(Duration::from_secs(90), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskUpdated { task: t }) if t.id == feed_task.id => {
                    if let Some(ref rep) = t.security_report {
                        if rep.status == SecurityStatus::Clean {
                            return t;
                        }
                    }
                }
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == feed_task.id => {
                    panic!("IG photo feed download failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("IG photo feed download + Security Shield must complete");

    let img_bytes = std::fs::read(feed_done.target_path()).unwrap();
    println!(
        "IG PHOTO FEED completed: {} ({} bytes, magic={:?})",
        feed_done.filename,
        img_bytes.len(),
        detect_magic_bytes(&img_bytes[..img_bytes.len().min(64)])
    );
    assert!(feed_done.filename.ends_with(".jpg"));
    assert!(img_bytes.len() > 20_000);
    assert_eq!(detect_magic_bytes(&img_bytes[..64]), MagicKind::JpegImage);

    // 3. Test Instagram Multi-Slide Carousel Feed Post (https://www.instagram.com/p/Dgm5ZQjkwRl/)
    let car_task = engine
        .add_task(AddTaskOptions {
            url: "https://www.instagram.com/p/Dgm5ZQjkwRl/".to_string(),
            referer_url: None,
            filename: None,
            output_folder: Some(out_dir.path().to_path_buf()),
            category_id: None,
            queue_id: None,
            media_format: Some(MediaFormat::Auto),
            connections: Some(8),
            speed_limit_bps: None,
            headers: BTreeMap::new(),
            description: String::new(),
            conflict_policy: None,
            start_immediately: true,
            probed: None,
        })
        .await
        .unwrap();

    let car_done = timeout(Duration::from_secs(120), async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::TaskCompleted { task: t }) if t.id == car_task.id => return t,
                Ok(EngineEvent::TaskFailed { task: t, error }) if t.id == car_task.id => {
                    panic!("IG carousel feed download failed: {error}");
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => panic!("event bus closed: {e}"),
            }
        }
    })
    .await
    .expect("IG carousel feed download must complete");

    let saved_files: Vec<String> = std::fs::read_dir(out_dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file() && e.metadata().map(|m| m.len() > 0).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    println!("IG CAROUSEL completed ({} total bytes). Files in folder: {:?}", car_done.downloaded_bytes, saved_files);
    let carousel_slides = saved_files.iter().filter(|f| f.contains("Dgm5ZQjkwRl")).count();
    assert!(carousel_slides >= 4, "expected all 4 carousel slides on disk, got {carousel_slides}: {saved_files:?}");
}
