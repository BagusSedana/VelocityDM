use crate::error::CoreError;
use crate::models::PostQueueAction;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use url::Url;

static TOOLCHAIN_INSTALL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn toolchain_lock() -> &'static Mutex<()> {
    TOOLCHAIN_INSTALL_LOCK.get_or_init(|| Mutex::new(()))
}

const MIRROR_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "huggingface.co",
];

pub fn rewrite_mirror_url(url: &str, mirror_prefix: &str) -> String {
    let prefix = mirror_prefix.trim();
    if prefix.is_empty() {
        return url.to_string();
    }
    let Ok(parsed) = Url::parse(url) else {
        return url.to_string();
    };
    let Some(host) = parsed.host_str() else {
        return url.to_string();
    };
    if !MIRROR_HOSTS
        .iter()
        .any(|h| host.eq_ignore_ascii_case(h))
    {
        return url.to_string();
    }
    let normalized_prefix = if prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    format!("{normalized_prefix}{url}")
}

/// Searches `{app_data_dir}/bin/{name}`, macOS Homebrew Apple Silicon/Intel dirs, then system PATH.
pub fn find_binary(name: &str, app_data_dir: Option<&Path>) -> Option<PathBuf> {
    let candidates: Vec<String> = if cfg!(windows) {
        if name.ends_with(".exe") || name.ends_with(".cmd") || name.ends_with(".bat") {
            vec![name.to_string()]
        } else {
            vec![
                format!("{name}.exe"),
                format!("{name}.cmd"),
                format!("{name}.bat"),
            ]
        }
    } else {
        vec![name.to_string()]
    };

    if let Some(dir) = app_data_dir {
        let bin_dir = dir.join("bin");
        for exe in &candidates {
            let bundled = bin_dir.join(exe);
            if bundled.is_file() {
                return Some(bundled);
            }
        }
    }

    // macOS GUI apps (.app bundles on Apple Silicon M1/M2/M3 & Intel) often do not inherit Homebrew PATH
    #[cfg(target_os = "macos")]
    {
        for brew_dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"] {
            for exe in &candidates {
                let candidate = Path::new(brew_dir).join(exe);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let path_var = std::env::var_os("PATH")?;
    for entry in std::env::split_paths(&path_var) {
        for exe in &candidates {
            let candidate = entry.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Applies OS-native Mark-of-the-Web / Gatekeeper quarantine metadata to downloaded files.
/// Never fails the download if unsupported by the underlying filesystem (e.g. FAT32/exFAT).
pub fn apply_download_quarantine(path: &Path, source_url: &str) {
    #[cfg(windows)]
    {
        let ads_path = format!("{}:Zone.Identifier", path.display());
        let content = format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={source_url}\r\n");
        let _ = std::fs::write(ads_path, content);
    }

    #[cfg(target_os = "macos")]
    {
        let _ = source_url;
        let ts = chrono::Utc::now().timestamp();
        let val = format!("0081;{ts:08x};VelocityDM;");
        let _ = std::process::Command::new("xattr")
            .args(["-w", "com.apple.quarantine", &val])
            .arg(path)
            .status();
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = (path, source_url);
    }
}

/// Downloads the official `yt-dlp` binary for the current OS/architecture into `{app_data_dir}/bin/`.
pub async fn install_ytdlp_binary(app_data_dir: &Path) -> Result<PathBuf, CoreError> {
    let _guard = toolchain_lock().lock().await;
    let bin_dir = app_data_dir.join("bin");
    std::fs::create_dir_all(&bin_dir)?;

    let (download_url, target_name) = if cfg!(windows) {
        (
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
            "yt-dlp.exe",
        )
    } else if cfg!(target_os = "macos") {
        (
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos",
            "yt-dlp",
        )
    } else {
        (
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp",
            "yt-dlp",
        )
    };

    let client = reqwest::Client::builder()
        .user_agent("VelocityDM/0.2")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| CoreError::Other(e.to_string()))?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(CoreError::Other(format!(
            "Failed to download yt-dlp (HTTP {})",
            resp.status().as_u16()
        )));
    }

    let final_path = bin_dir.join(target_name);
    let tmp_path = bin_dir.join(format!("{target_name}.tmp"));
    let write_res: Result<(), CoreError> = async {
        let mut file = tokio::fs::File::create(&tmp_path).await?;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| CoreError::Other(e.to_string()))?;
            file.write_all(&bytes).await?;
        }
        file.flush().await?;
        Ok(())
    }
    .await;
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&tmp_path, perms)?;
    }

    let _ = std::fs::remove_file(&final_path);
    std::fs::rename(&tmp_path, &final_path)?;
    Ok(final_path)
}

/// Downloads a standalone static `ffmpeg` binary for the current OS/architecture into `{app_data_dir}/bin/`.
/// Uses gzip-compressed static builds (~19 MB on Apple Silicon macOS, ~29.5 MB on Windows x64).
pub async fn install_ffmpeg_binary(app_data_dir: &Path) -> Result<PathBuf, CoreError> {
    let _guard = toolchain_lock().lock().await;
    let bin_dir = app_data_dir.join("bin");
    std::fs::create_dir_all(&bin_dir)?;

    let (download_url, target_name) = if cfg!(target_os = "windows") {
        (
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-win32-x64.gz",
            "ffmpeg.exe",
        )
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        (
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-arm64.gz",
            "ffmpeg",
        )
    } else if cfg!(target_os = "macos") {
        (
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-x64.gz",
            "ffmpeg",
        )
    } else if cfg!(target_arch = "aarch64") {
        (
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-linux-arm64.gz",
            "ffmpeg",
        )
    } else {
        (
            "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-linux-x64.gz",
            "ffmpeg",
        )
    };

    let final_path = bin_dir.join(target_name);
    if final_path.is_file() && std::fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0) > 1_000_000 {
        return Ok(final_path);
    }

    let client = reqwest::Client::builder()
        .user_agent("VelocityDM/0.2")
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| CoreError::Other(e.to_string()))?;

    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(CoreError::Other(format!(
            "Failed to download ffmpeg (HTTP {})",
            resp.status().as_u16()
        )));
    }

    let gz_path = bin_dir.join(format!("{target_name}.gz.tmp"));
    let tmp_path = bin_dir.join(format!("{target_name}.tmp"));

    let dl_res: Result<(), CoreError> = async {
        let mut file = tokio::fs::File::create(&gz_path).await?;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| CoreError::Other(e.to_string()))?;
            file.write_all(&bytes).await?;
        }
        file.flush().await?;
        Ok(())
    }
    .await;
    if let Err(err) = dl_res {
        let _ = std::fs::remove_file(&gz_path);
        return Err(err);
    }

    let gz_for_unpack = gz_path.clone();
    let tmp_for_unpack = tmp_path.clone();
    let unpack_res = tokio::task::spawn_blocking(move || -> Result<(), CoreError> {
        let gz_file = std::fs::File::open(&gz_for_unpack)?;
        let mut decoder = GzDecoder::new(gz_file);
        let mut out_file = std::fs::File::create(&tmp_for_unpack)?;
        std::io::copy(&mut decoder, &mut out_file)?;
        out_file.sync_all()?;
        Ok(())
    })
    .await
    .map_err(|e| CoreError::Other(e.to_string()))?;

    let _ = std::fs::remove_file(&gz_path);
    if let Err(err) = unpack_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&tmp_path, perms)?;
    }

    let _ = std::fs::remove_file(&final_path);
    std::fs::rename(&tmp_path, &final_path)?;
    Ok(final_path)
}

/// Executes OS power actions (Sleep/Hibernate/Shutdown). `ExitApp` is handled by desktop host.
pub fn execute_os_power_action(action: PostQueueAction) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match action {
            PostQueueAction::Shutdown => {
                Command::new("shutdown")
                    .args(["/s", "/t", "30", "/c", "VelocityDM queue completed"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::Hibernate => {
                Command::new("shutdown")
                    .args(["/h"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::Sleep => {
                Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()?;
            }
            PostQueueAction::None | PostQueueAction::ExitApp => {}
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        match action {
            PostQueueAction::Sleep | PostQueueAction::Hibernate => {
                Command::new("pmset").arg("sleepnow").spawn()?;
            }
            PostQueueAction::Shutdown => {
                Command::new("osascript")
                    .args(["-e", "tell app \"System Events\" to shut down"])
                    .spawn()?;
            }
            PostQueueAction::None | PostQueueAction::ExitApp => {}
        }
        Ok(())
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = action;
        Ok(())
    }
}
