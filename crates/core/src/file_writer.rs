use crate::error::CoreError;
use crate::models::{ConflictPolicy, SegmentState};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const RESERVED_WINDOWS_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub fn sanitize_filename(raw: &str) -> String {
    // Strip any directory traversal components (both POSIX and Windows separators)
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();

    let mut cleaned: String = base
        .chars()
        .filter(|c| {
            // Strip Unicode BiDi / RTLO spoofing characters so they can never be written to disk
            !matches!(
                c,
                '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
            )
        })
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                || (c as u32) < 0x20
            {
                '_'
            } else {
                c
            }
        })
        .collect();

    cleaned = cleaned.trim_end_matches([' ', '.']).trim().to_string();

    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return "download".to_string();
    }

    // Cap overly long filenames (and overly long extensions) BEFORE reserved-name check
    if cleaned.chars().count() > 200 {
        let path = Path::new(&cleaned);
        let raw_ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let ext = if raw_ext.is_empty() || raw_ext.chars().count() > 24 {
            String::new()
        } else {
            format!(".{raw_ext}")
        };
        let max_stem = 200usize.saturating_sub(ext.chars().count()).max(1);
        let stem: String = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("download")
            .chars()
            .take(max_stem)
            .collect();
        cleaned = format!("{stem}{ext}");
    }

    // Prefix reserved Windows device names (e.g. CON, CON.txt, nul)
    let stem_upper = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if RESERVED_WINDOWS_NAMES.contains(&stem_upper.as_str()) {
        cleaned.insert(0, '_');
    }

    cleaned
}

fn split_stem_ext(filename: &str) -> (&str, Option<&str>) {
    match filename.rfind('.') {
        Some(idx) if idx > 0 => (&filename[..idx], Some(&filename[idx + 1..])),
        _ => (filename, None),
    }
}

pub fn resolve_and_reserve_path(
    folder: &Path,
    raw_filename: &str,
    policy: ConflictPolicy,
) -> Result<PathBuf, CoreError> {
    std::fs::create_dir_all(folder)?;
    let safe = sanitize_filename(raw_filename);
    let primary = folder.join(&safe);

    match OpenOptions::new().write(true).create_new(true).open(&primary) {
        Ok(_) => return Ok(primary),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(CoreError::Io(e)),
    }

    match policy {
        ConflictPolicy::Ask => Err(CoreError::NameConflict(
            primary.to_string_lossy().into_owned(),
        )),
        ConflictPolicy::OverwriteToTrash => {
            if trash::delete(&primary).is_ok() || std::fs::remove_file(&primary).is_ok() {
                if OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&primary)
                    .is_ok()
                {
                    return Ok(primary);
                }
            }
            // Fall back to auto-rename if target cannot be removed
            reserve_with_counter(folder, &safe)
        }
        ConflictPolicy::AutoRename => reserve_with_counter(folder, &safe),
    }
}

fn reserve_with_counter(folder: &Path, safe: &str) -> Result<PathBuf, CoreError> {
    let (stem, ext) = split_stem_ext(safe);
    for n in 1..=9999u32 {
        let candidate_name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = folder.join(&candidate_name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(CoreError::Io(e)),
        }
    }
    Err(CoreError::NameConflict(format!(
        "Could not allocate unique filename for {safe}"
    )))
}

pub fn meta_path_for(target: &Path) -> PathBuf {
    let mut os: OsString = target.as_os_str().to_os_string();
    os.push(".vdmmeta");
    PathBuf::from(os)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeMeta {
    pub version: u32,
    pub total_size: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub segments: Vec<SegmentState>,
}

impl ResumeMeta {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        let mut tmp_os: OsString = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        let tmp_path = PathBuf::from(tmp_os);

        let data = serde_json::to_vec_pretty(self)?;
        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&data)?;
            file.sync_all()?;
        }

        // Retry atomic rename briefly on transient Windows AV locks before unlinking target
        for attempt in 0..3 {
            match std::fs::rename(&tmp_path, path) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 2 => {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                Err(err) => {
                    if path.exists() {
                        let _ = std::fs::remove_file(path);
                        std::fs::rename(&tmp_path, path)?;
                        return Ok(());
                    }
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(CoreError::Io(err));
                }
            }
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, CoreError> {
        let raw = std::fs::read(path)
            .map_err(|e| CoreError::InvalidMeta(format!("failed to read meta: {e}")))?;
        let parsed: ResumeMeta = serde_json::from_slice(&raw)
            .map_err(|e| CoreError::InvalidMeta(format!("malformed meta JSON: {e}")))?;
        if parsed.version != Self::CURRENT_VERSION {
            return Err(CoreError::InvalidMeta(format!(
                "unsupported meta version {}",
                parsed.version
            )));
        }
        Ok(parsed)
    }

    pub fn remove_if_exists(path: &Path) {
        let _ = std::fs::remove_file(path);
        let mut tmp_os: OsString = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        let _ = std::fs::remove_file(PathBuf::from(tmp_os));
    }
}

pub struct PositionalFileWriter {
    file: File,
    append_cursor: AtomicU64,
}

impl PositionalFileWriter {
    pub fn open_existing(path: &Path, total_size: Option<u64>) -> Result<Self, CoreError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .open(path)?;

        if let Some(size) = total_size {
            #[cfg(windows)]
            enable_ntfs_sparse(&file);
            file.set_len(size)?;
        }

        Ok(Self {
            file,
            append_cursor: AtomicU64::new(0),
        })
    }

    pub fn reset_to_size(&self, total_size: Option<u64>) -> Result<(), CoreError> {
        self.append_cursor.store(0, Ordering::SeqCst);
        self.file.set_len(total_size.unwrap_or(0))?;
        Ok(())
    }

    pub fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), CoreError> {
        if data.is_empty() {
            return Ok(());
        }
        let mut written = 0usize;
        while written < data.len() {
            let n = write_at_raw(&self.file, offset + written as u64, &data[written..])?;
            if n == 0 {
                return Err(CoreError::Io(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "failed to write whole buffer at offset",
                )));
            }
            written += n;
        }
        Ok(())
    }

    pub fn append(&self, data: &[u8]) -> Result<(), CoreError> {
        let offset = self
            .append_cursor
            .fetch_add(data.len() as u64, Ordering::SeqCst);
        self.write_at(offset, data)
    }

    pub fn sync_all(&self) -> Result<(), CoreError> {
        self.file.sync_all()?;
        Ok(())
    }
}

#[cfg(windows)]
fn write_at_raw(file: &File, offset: u64, buf: &[u8]) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_write(buf, offset)
}

#[cfg(unix)]
fn write_at_raw(file: &File, offset: u64, buf: &[u8]) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.write_at(buf, offset)
}

#[cfg(windows)]
fn enable_ntfs_sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let handle = file.as_raw_handle();
    let mut bytes_returned: u32 = 0;
    // Best-effort: silently ignored on non-NTFS filesystems (e.g. FAT32/exFAT)
    unsafe {
        DeviceIoControl(
            handle as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes_returned,
            std::ptr::null_mut(),
        );
    }
}
