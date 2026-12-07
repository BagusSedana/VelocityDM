use crate::models::{AppSettings, SecurityReport, SecurityStatus};
use crate::platform::apply_download_quarantine;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MagicKind {
    WindowsPe,
    LinuxElf,
    MacOsMachO,
    ShellOrBatchScript,
    ZipArchive,
    RarArchive,
    SevenZipArchive,
    PdfDocument,
    Mp4Media,
    Mp3Audio,
    FlacAudio,
    OggAudio,
    WavAudio,
    MkvOrWebm,
    PngImage,
    JpegImage,
    GifImage,
    WebpImage,
    HtmlDocument,
    Unknown,
}

impl MagicKind {
    pub fn label(&self) -> Option<&'static str> {
        match self {
            MagicKind::WindowsPe => Some("Windows PE Executable (MZ)"),
            MagicKind::LinuxElf => Some("Linux ELF Executable"),
            MagicKind::MacOsMachO => Some("macOS Mach-O Executable"),
            MagicKind::ShellOrBatchScript => Some("Executable Script"),
            MagicKind::ZipArchive => Some("ZIP Archive"),
            MagicKind::RarArchive => Some("RAR Archive"),
            MagicKind::SevenZipArchive => Some("7-Zip Archive"),
            MagicKind::PdfDocument => Some("PDF Document"),
            MagicKind::Mp4Media => Some("MP4 / M4A Media"),
            MagicKind::Mp3Audio => Some("MP3 Audio"),
            MagicKind::FlacAudio => Some("FLAC Audio"),
            MagicKind::OggAudio => Some("OGG Audio"),
            MagicKind::WavAudio => Some("WAV Audio"),
            MagicKind::MkvOrWebm => Some("MKV / WebM Video"),
            MagicKind::PngImage => Some("PNG Image"),
            MagicKind::JpegImage => Some("JPEG Image"),
            MagicKind::GifImage => Some("GIF Image"),
            MagicKind::WebpImage => Some("WebP Image"),
            MagicKind::HtmlDocument => Some("HTML Webpage"),
            MagicKind::Unknown => None,
        }
    }

    pub fn is_executable_binary(&self) -> bool {
        matches!(
            self,
            MagicKind::WindowsPe
                | MagicKind::LinuxElf
                | MagicKind::MacOsMachO
                | MagicKind::ShellOrBatchScript
        )
    }
}

const BINARY_MEDIA_OR_DOC_EXTS: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "ts",
    "mp3", "m4a", "flac", "wav", "ogg", "aac", "opus",
    "jpg", "jpeg", "png", "gif", "webp", "bmp",
    "pdf",
];

const SAFE_MEDIA_OR_DOC_EXTS: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "ts",
    "mp3", "m4a", "flac", "wav", "ogg", "aac", "opus",
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "svg",
    "pdf", "txt", "csv", "srt", "vtt",
];

const RISKY_EXTS: &[&str] = &[
    "exe", "msi", "dll", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse",
    "scr", "lnk", "hta", "com", "pif", "reg", "wsf", "jar", "apk",
    "dmg", "pkg", "app", "command", "sh", "deb", "rpm",
    "zip", "rar", "7z", "tar", "gz", "iso", "img",
];

const DANGEROUS_SECOND_EXTS: &[&str] = &[
    "exe", "scr", "bat", "cmd", "vbs", "vbe", "ps1", "lnk", "hta", "com", "pif", "msi", "app",
    "command", "js", "jse", "jar", "wsf", "reg", "sh", "dmg", "pkg", "dll",
];

pub fn detect_magic_bytes(header: &[u8]) -> MagicKind {
    if header.len() >= 2 && header[0] == b'M' && header[1] == b'Z' {
        return MagicKind::WindowsPe;
    }
    if header.len() >= 4 && &header[0..4] == b"\x7fELF" {
        return MagicKind::LinuxElf;
    }
    if header.len() >= 4 {
        let m = &header[0..4];
        if matches!(
            m,
            [0xFE, 0xED, 0xFA, 0xCE]
                | [0xFE, 0xED, 0xFA, 0xCF]
                | [0xCE, 0xFA, 0xED, 0xFE]
                | [0xCF, 0xFA, 0xED, 0xFE]
                | [0xCA, 0xFE, 0xBA, 0xBE]
                | [0xBE, 0xBA, 0xFE, 0xCA]
        ) {
            return MagicKind::MacOsMachO;
        }
    }
    if header.len() >= 2 && &header[0..2] == b"#!" {
        return MagicKind::ShellOrBatchScript;
    }
    if header.len() >= 4 && (&header[0..4] == b"PK\x03\x04" || &header[0..4] == b"PK\x05\x06") {
        return MagicKind::ZipArchive;
    }
    if header.len() >= 4 && &header[0..4] == b"Rar!" {
        return MagicKind::RarArchive;
    }
    if header.len() >= 6 && &header[0..6] == b"7z\xBC\xAF\x27\x1C" {
        return MagicKind::SevenZipArchive;
    }
    if header.len() >= 5 && &header[0..5] == b"%PDF-" {
        return MagicKind::PdfDocument;
    }
    if header.len() >= 12 && &header[4..8] == b"ftyp" {
        return MagicKind::Mp4Media;
    }
    if header.len() >= 3 && &header[0..3] == b"ID3" {
        return MagicKind::Mp3Audio;
    }
    if header.len() >= 2 && header[0] == 0xFF && matches!(header[1], 0xFB | 0xF3 | 0xF2 | 0xE3) {
        return MagicKind::Mp3Audio;
    }
    if header.len() >= 4 && &header[0..4] == b"fLaC" {
        return MagicKind::FlacAudio;
    }
    if header.len() >= 4 && &header[0..4] == b"OggS" {
        return MagicKind::OggAudio;
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WAVE" {
        return MagicKind::WavAudio;
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        return MagicKind::WebpImage;
    }
    if header.len() >= 4 && &header[0..4] == b"\x1A\x45\xDF\xA3" {
        return MagicKind::MkvOrWebm;
    }
    if header.len() >= 8 && &header[0..8] == b"\x89PNG\r\n\x1A\n" {
        return MagicKind::PngImage;
    }
    if header.len() >= 3 && &header[0..3] == b"\xFF\xD8\xFF" {
        return MagicKind::JpegImage;
    }
    if header.len() >= 6 && (&header[0..6] == b"GIF87a" || &header[0..6] == b"GIF89a") {
        return MagicKind::GifImage;
    }

    if let Ok(text) = std::str::from_utf8(&header[..header.len().min(512)]) {
        let lower = text.trim_start().to_ascii_lowercase();
        if lower.starts_with("@echo off")
            || lower.starts_with("powershell ")
            || lower.contains("invoke-expression")
            || lower.contains("downloadstring(")
        {
            return MagicKind::ShellOrBatchScript;
        }
        if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
            return MagicKind::HtmlDocument;
        }
    }

    MagicKind::Unknown
}

fn strip_auto_rename_suffix(segment: &str) -> &str {
    // Handles ConflictPolicy::AutoRename turning "movie.mp4.exe" into "movie.mp4 (1).exe"
    if let Some(open) = segment.rfind(" (") {
        if segment.ends_with(')') {
            let num = &segment[open + 2..segment.len() - 1];
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                return &segment[..open];
            }
        }
    }
    segment
}

pub fn has_suspicious_filename(filename: &str) -> bool {
    // 1. Unicode BiDi / RTLO spoofing (e.g. "video\u{202E}4pm.exe")
    if filename.chars().any(|c| {
        matches!(
            c,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
        )
    }) {
        return true;
    }

    // 2. Classic double extension trick ("movie.mp4.exe", "movie.mp4 (1).exe", "invoice.pdf.scr")
    let lower = filename.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('.').collect();
    if parts.len() >= 3 {
        let last = *parts.last().unwrap_or(&"");
        let prev = strip_auto_rename_suffix(parts[parts.len() - 2]);
        if DANGEROUS_SECOND_EXTS.contains(&last) && SAFE_MEDIA_OR_DOC_EXTS.contains(&prev) {
            return true;
        }
    }
    false
}

pub fn is_extension_spoofed(filename: &str, magic: &MagicKind) -> bool {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    // Only flag spoofing for binary media/document formats (avoids false positives on plain .txt/.csv docs)
    BINARY_MEDIA_OR_DOC_EXTS.contains(&ext.as_str()) && magic.is_executable_binary()
}

pub fn needs_deep_av_scan(
    filename: &str,
    magic: &MagicKind,
    spoofed: bool,
    suspicious: bool,
) -> bool {
    if spoofed || suspicious || magic.is_executable_binary() {
        return true;
    }
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    RISKY_EXTS.contains(&ext.as_str())
}

fn read_header_sha256_and_quarantine(
    path: &Path,
    source_url: &str,
) -> std::io::Result<(Vec<u8>, String)> {
    // Verify file still exists BEFORE writing OS quarantine/ADS so we never create a 0-byte ghost file
    if !path.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "file no longer exists",
        ));
    }

    let mut file = File::open(path)?;
    let mut header = Vec::with_capacity(4096);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];

    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if header.len() < 4096 {
            let take = (4096 - header.len()).min(n);
            header.extend_from_slice(&buf[..take]);
        }
        hasher.update(&buf[..n]);
    }
    drop(file);

    // Apply OS Mark-of-the-Web / Gatekeeper quarantine inside blocking pool while file exists
    apply_download_quarantine(path, source_url);

    Ok((header, hex::encode(hasher.finalize())))
}

/// Layer 2: Zero-upload hash reputation check via MalwareBazaar (free, no key) and optional VirusTotal v3.
async fn query_hash_reputation(
    sha256: &str,
    vt_api_key: &str,
) -> (bool, Option<String>, u32, Option<String>) {
    let Ok(client) = reqwest::Client::builder()
        .user_agent("VelocityDM-SecurityShield/0.2")
        .timeout(Duration::from_millis(2500))
        .build()
    else {
        return (false, None, 0, None);
    };

    let vt_key = vt_api_key.trim();
    if !vt_key.is_empty() {
        let url = format!("https://www.virustotal.com/api/v3/files/{sha256}");
        if let Ok(resp) = client.get(&url).header("x-apikey", vt_key).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if let Ok(json) = serde_json::from_slice::<Value>(&bytes) {
                        let malicious = json
                            .pointer("/data/attributes/last_analysis_stats/malicious")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0) as u32;
                        if malicious > 0 {
                            return (
                                true,
                                Some("VirusTotal".to_string()),
                                malicious,
                                Some(format!(
                                    "Flagged malicious by {malicious} VirusTotal engines"
                                )),
                            );
                        }
                        return (true, Some("VirusTotal".to_string()), 0, None);
                    }
                }
            }
        }
    }

    if let Ok(resp) = client
        .post("https://mb-api.abuse.ch/api/v1/")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(format!("query=get_info&hash={sha256}"))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(bytes) = resp.bytes().await {
                if let Ok(json) = serde_json::from_slice::<Value>(&bytes) {
                    let status = json
                        .get("query_status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if status == "ok" {
                        let sig = json
                            .pointer("/data/0/signature")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Known Malware");
                        return (
                            true,
                            Some("MalwareBazaar".to_string()),
                            1,
                            Some(format!("Known malware hash in MalwareBazaar: {sig}")),
                        );
                    }
                    if status == "hash_not_found" {
                        return (true, Some("MalwareBazaar".to_string()), 0, None);
                    }
                }
            }
        }
    }

    (false, None, 0, None)
}

/// Layer 3: Smart Selective OS Antivirus scan (only executed for risky executables/archives or spoofed files).
async fn run_os_av_scan(path: &Path) -> (bool, Option<String>, Option<String>) {
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(Path::new(&pf).join("Windows Defender").join("MpCmdRun.exe"));
        }
        candidates.push(Path::new(r"C:\Program Files\Windows Defender\MpCmdRun.exe").to_path_buf());

        let Some(mpcmd) = candidates.into_iter().find(|p| p.is_file()) else {
            return (false, None, None);
        };

        let mut cmd = tokio::process::Command::new(mpcmd);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd.args(["-Scan", "-ScanType", "3", "-File"])
            .arg(path)
            .arg("-DisableRemediation")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);

        match tokio::time::timeout(Duration::from_secs(15), cmd.status()).await {
            Ok(Ok(status)) => match status.code() {
                Some(0) => (true, Some("Windows Defender".to_string()), None),
                Some(2) => (
                    true,
                    Some("Windows Defender".to_string()),
                    Some("Threat detected by Windows Defender!".to_string()),
                ),
                _ => (false, Some("Windows Defender".to_string()), None),
            },
            _ => (false, None, None),
        }
    }

    #[cfg(target_os = "macos")]
    {
        // macOS Gatekeeper quarantine xattr was applied, but no local signature AV scan ran;
        // report av_scanned = false so executables are never falsely claimed AV-verified.
        let _ = path;
        (false, Some("macOS Gatekeeper Quarantine".to_string()), None)
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = path;
        (false, None, None)
    }
}

/// Runs the Fast 3-Layer Security Shield on a completed download file.
pub async fn scan_downloaded_file(
    path: &Path,
    filename: &str,
    source_url: &str,
    settings: &AppSettings,
) -> SecurityReport {
    let started = Instant::now();

    if !settings.security_scan_enabled {
        return SecurityReport {
            status: SecurityStatus::Skipped,
            sha256: None,
            magic_type: None,
            spoofing_detected: false,
            suspicious_filename: false,
            reputation_checked: false,
            reputation_source: None,
            reputation_hits: 0,
            av_scanned: false,
            av_engine: None,
            summary: "Security shield disabled in Options".to_string(),
            scan_duration_ms: 0,
        };
    }

    let path_owned = path.to_path_buf();
    let url_owned = source_url.to_string();
    let read_res = tokio::task::spawn_blocking(move || {
        read_header_sha256_and_quarantine(&path_owned, &url_owned)
    })
    .await;
    let (header, sha256) = match read_res {
        Ok(Ok(pair)) => pair,
        _ => {
            return SecurityReport {
                status: SecurityStatus::Warning,
                sha256: None,
                magic_type: None,
                spoofing_detected: false,
                suspicious_filename: has_suspicious_filename(filename),
                reputation_checked: false,
                reputation_source: None,
                reputation_hits: 0,
                av_scanned: false,
                av_engine: None,
                summary: "Unable to read file for security inspection".to_string(),
                scan_duration_ms: started.elapsed().as_millis() as u64,
            };
        }
    };

    let magic = detect_magic_bytes(&header);
    let magic_label = magic.label().map(str::to_string);
    let suspicious_filename = has_suspicious_filename(filename);
    let spoofing_detected = is_extension_spoofed(filename, &magic);
    let file_ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let unexpected_html_page = magic == MagicKind::HtmlDocument
        && !matches!(file_ext.as_str(), "html" | "htm" | "xhtml" | "xml" | "svg");

    // Layer 2: Zero-upload hash reputation lookup
    let (rep_checked, rep_source, rep_hits, rep_alert) = if settings.security_hash_lookup_enabled {
        query_hash_reputation(&sha256, &settings.virustotal_api_key).await
    } else {
        (false, None, 0, None)
    };

    // Layer 3: Smart selective OS AV scan ONLY for risky files (skips clean verified media!)
    let deep_needed = needs_deep_av_scan(filename, &magic, spoofing_detected, suspicious_filename);
    let (av_scanned, av_engine, av_alert) =
        if deep_needed && settings.security_deep_av_for_executables {
            run_os_av_scan(path).await
        } else {
            (false, None, None)
        };

    let elapsed_ms = started.elapsed().as_millis() as u64;

    // Synthesize honest final verdict: never claim "Verified safe" for risky executables if neither AV nor hash lookup completed
    let (status, summary) = if let Some(threat) = av_alert {
        (SecurityStatus::Malicious, threat)
    } else if let Some(rep_threat) = rep_alert {
        (SecurityStatus::Malicious, rep_threat)
    } else if spoofing_detected {
        (
            SecurityStatus::Malicious,
            format!(
                "Danger: File disguised as {} but contains {}!",
                Path::new(filename)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("media"),
                magic_label.as_deref().unwrap_or("executable code")
            ),
        )
    } else if suspicious_filename {
        (
            SecurityStatus::Warning,
            "Caution: Suspicious double extension or hidden Unicode filename detected".to_string(),
        )
    } else if unexpected_html_page {
        (
            SecurityStatus::Warning,
            "Downloaded content is an HTML webpage, not the actual file (use the VelocityDM Browser Extension if this site requires verification)".to_string(),
        )
    } else if deep_needed && !av_scanned && !rep_checked {
        (
            SecurityStatus::Warning,
            format!(
                "Caution: Unverified executable/archive (AV & hash reputation did not complete, {} ms)",
                elapsed_ms
            ),
        )
    } else {
        let mut checks = Vec::new();
        if let Some(m) = &magic_label {
            checks.push(m.clone());
        } else {
            checks.push("Header OK".to_string());
        }
        if rep_checked {
            if let Some(src) = &rep_source {
                checks.push(format!("{src} clean"));
            }
        }
        if av_scanned {
            if let Some(eng) = &av_engine {
                checks.push(format!("{eng} clean"));
            }
        }
        (
            SecurityStatus::Clean,
            format!("Verified safe ({}, {} ms)", checks.join(", "), elapsed_ms),
        )
    };

    SecurityReport {
        status,
        sha256: Some(sha256),
        magic_type: magic_label,
        spoofing_detected,
        suspicious_filename,
        reputation_checked: rep_checked,
        reputation_source: rep_source,
        reputation_hits: rep_hits,
        av_scanned,
        av_engine,
        summary,
        scan_duration_ms: elapsed_ms,
    }
}
