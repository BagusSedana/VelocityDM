use crate::error::CoreError;
use crate::models::{
    AppSettings, Category, ChecksumAlgorithm, DownloadQueue, MediaFormat, PostQueueAction,
    SecurityReport, Task, TaskStatus,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct StateStore {
    conn: Mutex<Connection>,
}

impl StateStore {
    pub fn open(db_path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                url TEXT NOT NULL,
                referer_url TEXT,
                filename TEXT NOT NULL,
                output_folder TEXT NOT NULL,
                category_id TEXT NOT NULL,
                queue_id TEXT,
                pack_id TEXT NOT NULL,
                media_format TEXT NOT NULL DEFAULT 'auto',
                status TEXT NOT NULL,
                total_size INTEGER,
                downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                speed_limit_bps INTEGER NOT NULL DEFAULT 0,
                supports_range INTEGER NOT NULL DEFAULT 0,
                connections INTEGER NOT NULL DEFAULT 8,
                headers_json TEXT NOT NULL DEFAULT '{}',
                etag TEXT,
                last_modified TEXT,
                error_message TEXT,
                checksums_json TEXT NOT NULL DEFAULT '{}',
                security_json TEXT,
                description TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                completed_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS categories (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                extensions_json TEXT NOT NULL,
                folder_template TEXT NOT NULL,
                is_builtin INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS queues (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                max_concurrent INTEGER NOT NULL DEFAULT 2,
                schedule_enabled INTEGER NOT NULL DEFAULT 0,
                start_time_hhmm TEXT,
                stop_time_hhmm TEXT,
                post_action TEXT NOT NULL DEFAULT 'none',
                is_builtin INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS recent_folders (
                path TEXT PRIMARY KEY,
                last_used_seq INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );",
        )?;

        // Idempotent column migrations for Phase 1 databases using PRAGMA table_info
        let existing_cols = {
            let mut stmt = conn.prepare("PRAGMA table_info(tasks)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let mut cols = std::collections::HashSet::new();
            for col in rows {
                cols.insert(col?);
            }
            cols
        };
        if !existing_cols.contains("queue_id") {
            conn.execute("ALTER TABLE tasks ADD COLUMN queue_id TEXT", [])?;
        }
        if !existing_cols.contains("speed_limit_bps") {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN speed_limit_bps INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !existing_cols.contains("media_format") {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN media_format TEXT NOT NULL DEFAULT 'auto'",
                [],
            )?;
        }
        if !existing_cols.contains("security_json") {
            conn.execute("ALTER TABLE tasks ADD COLUMN security_json TEXT", [])?;
        }

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn journal_mode(&self) -> Result<String, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let mode: String = conn.query_row("PRAGMA journal_mode;", [], |row| row.get(0))?;
        Ok(mode)
    }

    pub fn insert_task(&self, task: &Task) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let headers_json = serde_json::to_string(&task.headers)?;
        let checksums_json = serde_json::to_string(&task.checksums)?;
        let security_json = task
            .security_report
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "INSERT INTO tasks (
                id, url, referer_url, filename, output_folder, category_id, queue_id, pack_id,
                media_format, status, total_size, downloaded_bytes, speed_limit_bps, supports_range, connections,
                headers_json, etag, last_modified, error_message, checksums_json, security_json,
                description, created_at, updated_at, completed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
            params![
                task.id,
                task.url,
                task.referer_url,
                task.filename,
                task.output_folder.to_string_lossy().as_ref(),
                task.category_id,
                task.queue_id,
                task.pack_id,
                task.media_format.as_str(),
                task.status.as_str(),
                task.total_size.map(|v| v as i64),
                task.downloaded_bytes as i64,
                task.speed_limit_bps as i64,
                i32::from(task.supports_range),
                i32::from(task.connections),
                headers_json,
                task.etag,
                task.last_modified,
                task.error_message,
                checksums_json,
                security_json,
                task.description,
                task.created_at,
                task.updated_at,
                task.completed_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_task(&self, task: &Task) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let headers_json = serde_json::to_string(&task.headers)?;
        let checksums_json = serde_json::to_string(&task.checksums)?;
        let security_json = task
            .security_report
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "UPDATE tasks SET
                url = ?2,
                referer_url = ?3,
                filename = ?4,
                output_folder = ?5,
                category_id = ?6,
                queue_id = ?7,
                pack_id = ?8,
                media_format = ?9,
                status = ?10,
                total_size = ?11,
                downloaded_bytes = ?12,
                speed_limit_bps = ?13,
                supports_range = ?14,
                connections = ?15,
                headers_json = ?16,
                etag = ?17,
                last_modified = ?18,
                error_message = ?19,
                checksums_json = ?20,
                security_json = ?21,
                description = ?22,
                updated_at = ?23,
                completed_at = ?24
             WHERE id = ?1",
            params![
                task.id,
                task.url,
                task.referer_url,
                task.filename,
                task.output_folder.to_string_lossy().as_ref(),
                task.category_id,
                task.queue_id,
                task.pack_id,
                task.media_format.as_str(),
                task.status.as_str(),
                task.total_size.map(|v| v as i64),
                task.downloaded_bytes as i64,
                task.speed_limit_bps as i64,
                i32::from(task.supports_range),
                i32::from(task.connections),
                headers_json,
                task.etag,
                task.last_modified,
                task.error_message,
                checksums_json,
                security_json,
                task.description,
                task.updated_at,
                task.completed_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        conn.query_row(
            "SELECT id, url, referer_url, filename, output_folder, category_id, queue_id, pack_id,
                    media_format, status, total_size, downloaded_bytes, speed_limit_bps, supports_range, connections,
                    headers_json, etag, last_modified, error_message, checksums_json, security_json,
                    description, created_at, updated_at, completed_at
             FROM tasks WHERE id = ?1",
            params![id],
            row_to_task,
        )
        .optional()
        .map_err(CoreError::from)
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, url, referer_url, filename, output_folder, category_id, queue_id, pack_id,
                    media_format, status, total_size, downloaded_bytes, speed_limit_bps, supports_range, connections,
                    headers_json, etag, last_modified, error_message, checksums_json, security_json,
                    description, created_at, updated_at, completed_at
             FROM tasks ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_task)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_task(&self, id: &str) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        conn.execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_categories(&self) -> Result<Vec<Category>, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name, extensions_json, folder_template, is_builtin
             FROM categories ORDER BY is_builtin DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let ext_json: String = row.get(2)?;
            let extensions: Vec<String> = serde_json::from_str(&ext_json).unwrap_or_default();
            Ok(Category {
                id: row.get(0)?,
                name: row.get(1)?,
                extensions,
                folder_template: row.get(3)?,
                is_builtin: row.get::<_, i32>(4)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_category(&self, category: &Category) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let ext_json = serde_json::to_string(&category.extensions)?;
        conn.execute(
            "INSERT INTO categories (id, name, extensions_json, folder_template, is_builtin)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                extensions_json = excluded.extensions_json,
                folder_template = excluded.folder_template,
                is_builtin = excluded.is_builtin",
            params![
                category.id,
                category.name,
                ext_json,
                category.folder_template,
                i32::from(category.is_builtin),
            ],
        )?;
        Ok(())
    }

    pub fn delete_category(&self, id: &str) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        conn.execute(
            "DELETE FROM categories WHERE id = ?1 AND is_builtin = 0",
            params![id],
        )?;
        Ok(())
    }

    pub fn list_queues(&self) -> Result<Vec<DownloadQueue>, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name, max_concurrent, schedule_enabled, start_time_hhmm, stop_time_hhmm, post_action, is_builtin
             FROM queues ORDER BY is_builtin DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let post_str: String = row.get(6)?;
            Ok(DownloadQueue {
                id: row.get(0)?,
                name: row.get(1)?,
                max_concurrent: row.get::<_, i64>(2)?.max(1) as usize,
                schedule_enabled: row.get::<_, i32>(3)? != 0,
                start_time_hhmm: row.get(4)?,
                stop_time_hhmm: row.get(5)?,
                post_action: PostQueueAction::from_db_str(&post_str),
                is_running: false,
                is_builtin: row.get::<_, i32>(7)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_queue(&self, queue: &DownloadQueue) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        conn.execute(
            "INSERT INTO queues (
                id, name, max_concurrent, schedule_enabled, start_time_hhmm, stop_time_hhmm, post_action, is_builtin
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                max_concurrent = excluded.max_concurrent,
                schedule_enabled = excluded.schedule_enabled,
                start_time_hhmm = excluded.start_time_hhmm,
                stop_time_hhmm = excluded.stop_time_hhmm,
                post_action = excluded.post_action",
            params![
                queue.id,
                queue.name,
                queue.max_concurrent.max(1) as i64,
                i32::from(queue.schedule_enabled),
                queue.start_time_hhmm,
                queue.stop_time_hhmm,
                queue.post_action.as_str(),
                i32::from(queue.is_builtin),
            ],
        )?;
        Ok(())
    }

    pub fn delete_queue(&self, id: &str) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        conn.execute(
            "UPDATE tasks SET queue_id = NULL WHERE queue_id = ?1",
            params![id],
        )?;
        conn.execute(
            "DELETE FROM queues WHERE id = ?1 AND is_builtin = 0",
            params![id],
        )?;
        Ok(())
    }

    pub fn add_recent_folder(&self, folder: &Path) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let next_seq: i64 = conn.query_row(
            "SELECT COALESCE(MAX(last_used_seq), 0) + 1 FROM recent_folders",
            [],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO recent_folders (path, last_used_seq) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET last_used_seq = excluded.last_used_seq",
            params![folder.to_string_lossy().as_ref(), next_seq],
        )?;
        Ok(())
    }

    pub fn list_recent_folders(&self, limit: usize) -> Result<Vec<PathBuf>, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT path FROM recent_folders ORDER BY last_used_seq DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let p: String = row.get(0)?;
            Ok(PathBuf::from(p))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_settings(&self) -> Result<AppSettings, CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => {
                // Persist generated pairing code & bridge token immediately so they stay stable across restarts
                let defaults = AppSettings::default();
                drop(conn);
                let _ = self.save_settings(&defaults);
                Ok(defaults)
            }
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO settings (key, value_json) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }
}

fn row_to_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let media_fmt_str: String = row.get(8)?;
    let status_str: String = row.get(9)?;
    let total_size: Option<i64> = row.get(10)?;
    let downloaded_bytes: i64 = row.get(11)?;
    let speed_limit_bps: i64 = row.get(12)?;
    let supports_range: i32 = row.get(13)?;
    let connections: i32 = row.get(14)?;
    let headers_json: String = row.get(15)?;
    let checksums_json: String = row.get(19)?;
    let security_json: Option<String> = row.get(20)?;

    let headers: BTreeMap<String, String> = serde_json::from_str(&headers_json).unwrap_or_default();
    let checksums: BTreeMap<ChecksumAlgorithm, String> =
        serde_json::from_str(&checksums_json).unwrap_or_default();
    let security_report: Option<SecurityReport> = security_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    Ok(Task {
        id: row.get(0)?,
        url: row.get(1)?,
        referer_url: row.get(2)?,
        filename: row.get(3)?,
        output_folder: PathBuf::from(row.get::<_, String>(4)?),
        category_id: row.get(5)?,
        queue_id: row.get(6)?,
        pack_id: row.get(7)?,
        media_format: MediaFormat::from_db_str(&media_fmt_str),
        status: TaskStatus::from_db_str(&status_str),
        total_size: total_size.map(|v| v.max(0) as u64),
        downloaded_bytes: downloaded_bytes.max(0) as u64,
        speed_bps: 0,
        speed_limit_bps: speed_limit_bps.max(0) as u64,
        eta_seconds: None,
        supports_range: supports_range != 0,
        connections: connections.clamp(1, 32) as u8,
        headers,
        etag: row.get(16)?,
        last_modified: row.get(17)?,
        error_message: row.get(18)?,
        checksums,
        security_report,
        description: row.get(21)?,
        created_at: row.get(22)?,
        updated_at: row.get(23)?,
        completed_at: row.get(24)?,
        segments: Vec::new(),
    })
}
