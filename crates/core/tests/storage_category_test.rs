use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::tempdir;
use velocity_core::models::{
    AppSettings, Category, ChecksumAlgorithm, ConflictPolicy, Task, TaskStatus,
};
use velocity_core::services::category_service::CategoryService;
use velocity_core::storage::StateStore;

#[test]
fn test_sqlite_wal_mode_and_task_roundtrip() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("state.db");

    let mut headers = BTreeMap::new();
    headers.insert("Referer".to_string(), "https://example.com/page".to_string());
    headers.insert("Cookie".to_string(), "session=abc123".to_string());

    let mut checksums = BTreeMap::new();
    checksums.insert(ChecksumAlgorithm::Sha256, "deadbeef".to_string());

    let task = Task {
        id: "tsk_001".to_string(),
        url: "https://cdn.example.com/ubuntu.iso".to_string(),
        referer_url: Some("https://example.com/page".to_string()),
        filename: "ubuntu.iso".to_string(),
        output_folder: PathBuf::from(r"D:\Downloads\Programs"),
        category_id: "programs".to_string(),
        queue_id: None,
        pack_id: "http".to_string(),
        media_format: velocity_core::models::MediaFormat::Auto,
        status: TaskStatus::Paused,
        total_size: Some(5_700_000_000),
        downloaded_bytes: 1_234_567,
        speed_bps: 0,
        speed_limit_bps: 0,
        eta_seconds: None,
        supports_range: true,
        connections: 16,
        headers: headers.clone(),
        etag: Some("\"etag-v1\"".to_string()),
        last_modified: Some("Wed, 06 Dec 2026 08:00:00 GMT".to_string()),
        error_message: None,
        checksums: checksums.clone(),
        security_report: None,
        description: "Ubuntu Desktop ISO".to_string(),
        created_at: 1_765_000_000,
        updated_at: 1_765_000_123,
        completed_at: None,
        segments: vec![],
    };

    {
        let store = StateStore::open(&db_path).unwrap();
        assert_eq!(store.journal_mode().unwrap().to_lowercase(), "wal");
        store.insert_task(&task).unwrap();
    }

    // Reopen fresh from disk to prove durability
    let reopened = StateStore::open(&db_path).unwrap();
    let loaded = reopened.get_task("tsk_001").unwrap().expect("task must persist");
    assert_eq!(loaded.id, task.id);
    assert_eq!(loaded.url, task.url);
    assert_eq!(loaded.referer_url, task.referer_url);
    assert_eq!(loaded.filename, task.filename);
    assert_eq!(loaded.output_folder, task.output_folder);
    assert_eq!(loaded.category_id, task.category_id);
    assert_eq!(loaded.status, TaskStatus::Paused);
    assert_eq!(loaded.total_size, Some(5_700_000_000));
    assert_eq!(loaded.downloaded_bytes, 1_234_567);
    assert_eq!(loaded.supports_range, true);
    assert_eq!(loaded.connections, 16);
    assert_eq!(loaded.headers, headers);
    assert_eq!(loaded.checksums, checksums);
    assert_eq!(loaded.description, "Ubuntu Desktop ISO");

    let settings = AppSettings {
        default_folder: PathBuf::from(r"D:\Downloads"),
        default_connections: 12,
        max_concurrent_downloads: 4,
        conflict_policy: ConflictPolicy::AutoRename,
        speed_limit_bps: 5_000_000,
        theme: "dark".to_string(),
        ..AppSettings::default()
    };
    reopened.save_settings(&settings).unwrap();
    let loaded_settings = reopened.get_settings().unwrap();
    assert_eq!(loaded_settings, settings);
}

#[test]
fn test_builtin_categories_match_extensions_case_insensitively() {
    let dir = tempdir().unwrap();
    let store = Arc::new(StateStore::open(&dir.path().join("state.db")).unwrap());
    let cats = CategoryService::new(store).unwrap();

    assert_eq!(cats.match_category_for_filename("ARCHIVE.TAR.GZ").id, "compressed");
    assert_eq!(cats.match_category_for_filename("backup.7Z").id, "compressed");
    assert_eq!(cats.match_category_for_filename("Movie.MKV").id, "video");
    assert_eq!(cats.match_category_for_filename("Setup.MSI").id, "programs");
    assert_eq!(cats.match_category_for_filename("ubuntu-24.04.ISO").id, "programs");
    assert_eq!(cats.match_category_for_filename("Song.FLAC").id, "music");
    assert_eq!(cats.match_category_for_filename("Report.PDF").id, "documents");
    assert_eq!(cats.match_category_for_filename("README").id, "general");
}

#[test]
fn test_category_folder_template_resolution() {
    let dir = tempdir().unwrap();
    let store = Arc::new(StateStore::open(&dir.path().join("state.db")).unwrap());
    let cats = CategoryService::new(store).unwrap();

    let default_dir = PathBuf::from(r"C:\Users\Test\Downloads");
    let video = cats.match_category_for_filename("clip.mp4");
    assert_eq!(
        cats.resolve_output_folder(&video, &default_dir),
        default_dir.join("Video")
    );

    let custom = Category {
        id: "games".to_string(),
        name: "Games".to_string(),
        extensions: vec!["pak".to_string()],
        folder_template: r"D:\Games\Downloads".to_string(),
        is_builtin: false,
    };
    cats.upsert_category(&custom).unwrap();
    let matched = cats.match_category_for_filename("patch.PAK");
    assert_eq!(matched.id, "games");
    assert_eq!(
        cats.resolve_output_folder(&matched, &default_dir),
        PathBuf::from(r"D:\Games\Downloads")
    );
}

#[test]
fn test_recent_folders_dedup_and_order() {
    let dir = tempdir().unwrap();
    let store = StateStore::open(&dir.path().join("state.db")).unwrap();

    let a = PathBuf::from(r"D:\Downloads\A");
    let b = PathBuf::from(r"D:\Downloads\B");
    let c = PathBuf::from(r"D:\Downloads\C");

    store.add_recent_folder(&a).unwrap();
    store.add_recent_folder(&b).unwrap();
    store.add_recent_folder(&c).unwrap();
    store.add_recent_folder(&a).unwrap();

    let recent = store.list_recent_folders(10).unwrap();
    assert_eq!(recent, vec![a, c, b]);
}
