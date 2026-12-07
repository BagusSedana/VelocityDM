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

/// Normalizes regional Spotify links like `/intl-id/track/<id>` to canonical `https://open.spotify.com/track/<id>`.
pub fn canonicalize_spotify_url(raw_url: &str) -> Result<String, CoreError> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|_| CoreError::InvalidUrl("Invalid Spotify URL".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::InvalidUrl("Invalid Spotify URL scheme".to_string()));
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host != "open.spotify.com" && host != "spotify.com" {
        return Err(CoreError::InvalidUrl("URL is not a Spotify link".to_string()));
    }
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    let trimmed = if segments
        .first()
        .map(|s| s.to_ascii_lowercase().starts_with("intl-"))
        .unwrap_or(false)
    {
        &segments[1..]
    } else {
        &segments[..]
    };
    if trimmed.len() < 2 {
        return Err(CoreError::InvalidUrl("Unrecognized Spotify item path".to_string()));
    }
    let kind = trimmed[0].to_ascii_lowercase();
    if !matches!(kind.as_str(), "track" | "album" | "episode" | "playlist") {
        return Err(CoreError::InvalidUrl("Unsupported Spotify path".to_string()));
    }
    let id = trimmed[1];
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) || id.is_empty() {
        return Err(CoreError::InvalidUrl("Invalid Spotify item ID".to_string()));
    }
    Ok(format!("https://open.spotify.com/{kind}/{id}"))
}

fn decode_basic_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Looks up the public title & artist of a Spotify link via Spotify's public oEmbed/preview metadata
/// so the user can open a browser search on YouTube or SoundCloud (does NOT access DRM streams).
pub async fn lookup_spotify_public_query(raw_url: &str) -> Result<String, CoreError> {
    let canonical = canonicalize_spotify_url(raw_url)?;
    let client = reqwest::Client::builder()
        .user_agent("VelocityDM/0.2")
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .map_err(|e| CoreError::Other(e.to_string()))?;

    let oembed_url = Url::parse_with_params(
        "https://open.spotify.com/oembed",
        &[("url", canonical.as_str())],
    )
    .map_err(|e| CoreError::Other(e.to_string()))?;

    let oembed_resp = client
        .get(oembed_url)
        .send()
        .await
        .map_err(|e| CoreError::Other(format!("Failed to read Spotify preview: {e}")))?;
    if !oembed_resp.status().is_success() {
        return Err(CoreError::Other(format!(
            "Spotify preview unavailable (HTTP {})",
            oembed_resp.status().as_u16()
        )));
    }
    let oembed_body = oembed_resp
        .text()
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?;
    let oembed_json: serde_json::Value = serde_json::from_str(&oembed_body)
        .map_err(|e| CoreError::Other(e.to_string()))?;
    let title = oembed_json
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CoreError::Other("Spotify preview did not contain a title".to_string()))?
        .to_string();

    // Best-effort public og:description lookup to include artist name for more accurate search
    let mut artist: Option<String> = None;
    if let Ok(page_resp) = client.get(&canonical).send().await {
        if page_resp.status().is_success() {
            if let Ok(html) = page_resp.text().await {
                if let Some(pos) = html.find("property=\"og:description\"") {
                    let tail = &html[pos..html.len().min(pos + 600)];
                    if let Some(c_pos) = tail.find("content=\"") {
                        let rest = &tail[c_pos + "content=\"".len()..];
                        if let Some(end) = rest.find('"') {
                            let desc = decode_basic_html_entities(&rest[..end]);
                            if let Some(first) = desc.split('·').next() {
                                let candidate = first.trim();
                                if !candidate.is_empty()
                                    && candidate.len() <= 80
                                    && !title
                                        .to_ascii_lowercase()
                                        .contains(&candidate.to_ascii_lowercase())
                                {
                                    artist = Some(candidate.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(match artist {
        Some(a) => format!("{title} {a}"),
        None => title,
    })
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
