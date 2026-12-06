use crate::error::CoreError;
use crate::models::{AppSettings, Category, ChecksumAlgorithm, Task, TaskStatus};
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
                pack_id TEXT NOT NULL,
                status TEXT NOT NULL,
                total_size INTEGER,
                downloaded_bytes INTEGER NOT NULL DEFAULT 0,
                supports_range INTEGER NOT NULL DEFAULT 0,
                connections INTEGER NOT NULL DEFAULT 8,
                headers_json TEXT NOT NULL DEFAULT '{}',
                etag TEXT,
                last_modified TEXT,
                error_message TEXT,
                checksums_json TEXT NOT NULL DEFAULT '{}',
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
            CREATE TABLE IF NOT EXISTS recent_folders (
                path TEXT PRIMARY KEY,
                last_used_seq INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );",
        )?;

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
        conn.execute(
            "INSERT INTO tasks (
                id, url, referer_url, filename, output_folder, category_id, pack_id,
                status, total_size, downloaded_bytes, supports_range, connections,
                headers_json, etag, last_modified, error_message, checksums_json,
                description, created_at, updated_at, completed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            params![
                task.id,
                task.url,
                task.referer_url,
                task.filename,
                task.output_folder.to_string_lossy().as_ref(),
                task.category_id,
                task.pack_id,
                task.status.as_str(),
                task.total_size.map(|v| v as i64),
                task.downloaded_bytes as i64,
                i32::from(task.supports_range),
                i32::from(task.connections),
                headers_json,
                task.etag,
                task.last_modified,
                task.error_message,
                checksums_json,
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
        conn.execute(
            "UPDATE tasks SET
                url = ?2,
                referer_url = ?3,
                filename = ?4,
                output_folder = ?5,
                category_id = ?6,
                pack_id = ?7,
                status = ?8,
                total_size = ?9,
                downloaded_bytes = ?10,
                supports_range = ?11,
                connections = ?12,
                headers_json = ?13,
                etag = ?14,
                last_modified = ?15,
                error_message = ?16,
                checksums_json = ?17,
                description = ?18,
                updated_at = ?19,
                completed_at = ?20
             WHERE id = ?1",
            params![
                task.id,
                task.url,
                task.referer_url,
                task.filename,
                task.output_folder.to_string_lossy().as_ref(),
                task.category_id,
                task.pack_id,
                task.status.as_str(),
                task.total_size.map(|v| v as i64),
                task.downloaded_bytes as i64,
                i32::from(task.supports_range),
                i32::from(task.connections),
                headers_json,
                task.etag,
                task.last_modified,
                task.error_message,
                checksums_json,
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
            "SELECT id, url, referer_url, filename, output_folder, category_id, pack_id,
                    status, total_size, downloaded_bytes, supports_range, connections,
                    headers_json, etag, last_modified, error_message, checksums_json,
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
            "SELECT id, url, referer_url, filename, output_folder, category_id, pack_id,
                    status, total_size, downloaded_bytes, supports_range, connections,
                    headers_json, etag, last_modified, error_message, checksums_json,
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

    pub fn add_recent_folder(&self, folder: &Path) -> Result<(), CoreError> {
        let conn = self.conn.lock().expect("state store mutex poisoned");
        let next_seq: i64 = conn
            .query_row(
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
            None => Ok(AppSettings::default()),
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
    let status_str: String = row.get(7)?;
    let total_size: Option<i64> = row.get(8)?;
    let downloaded_bytes: i64 = row.get(9)?;
    let supports_range: i32 = row.get(10)?;
    let connections: i32 = row.get(11)?;
    let headers_json: String = row.get(12)?;
    let checksums_json: String = row.get(16)?;

    let headers: BTreeMap<String, String> = serde_json::from_str(&headers_json).unwrap_or_default();
    let checksums: BTreeMap<ChecksumAlgorithm, String> =
        serde_json::from_str(&checksums_json).unwrap_or_default();

    Ok(Task {
        id: row.get(0)?,
        url: row.get(1)?,
        referer_url: row.get(2)?,
        filename: row.get(3)?,
        output_folder: PathBuf::from(row.get::<_, String>(4)?),
        category_id: row.get(5)?,
        pack_id: row.get(6)?,
        status: TaskStatus::from_db_str(&status_str),
        total_size: total_size.map(|v| v.max(0) as u64),
        downloaded_bytes: downloaded_bytes.max(0) as u64,
        speed_bps: 0,
        eta_seconds: None,
        supports_range: supports_range != 0,
        connections: connections.clamp(1, 32) as u8,
        headers,
        etag: row.get(13)?,
        last_modified: row.get(14)?,
        error_message: row.get(15)?,
        checksums,
        description: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        completed_at: row.get(20)?,
        segments: Vec::new(),
    })
}
