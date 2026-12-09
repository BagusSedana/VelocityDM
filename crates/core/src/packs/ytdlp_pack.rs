use crate::error::CoreError;
use crate::file_writer::{resolve_and_reserve_path, sanitize_filename};
use crate::models::{ConflictPolicy, MediaFormat, RemoteFile};
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult, ProgressReport};
use crate::platform::{find_binary, install_ffmpeg_binary, install_ytdlp_binary};
use crate::speed_limiter::EmaSpeedMeter;
use crate::transport::DEFAULT_USER_AGENT;
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::task::JoinHandle;
use url::Url;
use uuid::Uuid;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MEDIA_SITE_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "bilibili.com",
    "www.bilibili.com",
    "b23.tv",
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "vimeo.com",
    "www.vimeo.com",
    "tiktok.com",
    "www.tiktok.com",
    "vm.tiktok.com",
    "twitch.tv",
    "www.twitch.tv",
    "clips.twitch.tv",
    "dailymotion.com",
    "www.dailymotion.com",
    "dai.ly",
    "facebook.com",
    "www.facebook.com",
    "fb.watch",
    "instagram.com",
    "www.instagram.com",
    "x.com",
    "www.x.com",
    "twitter.com",
    "www.twitter.com",
    "reddit.com",
    "www.reddit.com",
    "v.redd.it",
    "rumble.com",
    "www.rumble.com",
    "bandcamp.com",
    "mixcloud.com",
    "www.mixcloud.com",
    "ted.com",
    "www.ted.com",
];

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Ephemeral localhost HTTP CONNECT proxy that forces `yt-dlp` (`curl_cffi` / `c-ares`)
/// to resolve hostnames through the OS native DNS / DoH resolver (`GetAddrInfoW` / `getaddrinfo`)
/// while preserving `curl_cffi`'s Chrome/Safari TLS fingerprint end-to-end.
struct LocalConnectProxy {
    port: u16,
    accept_task: JoinHandle<()>,
}

impl Drop for LocalConnectProxy {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

fn is_forbidden_proxy_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

async fn resolve_public_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, CoreError> {
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| CoreError::Http(format!("DNS lookup failed for {host}: {e}")))?
        .filter(|sa| !is_forbidden_proxy_ip(&sa.ip()))
        .collect();
    if resolved.is_empty() {
        return Err(CoreError::Http(format!(
            "No public IP addresses resolved for {host}"
        )));
    }
    Ok(resolved)
}

async fn handle_proxy_client(mut client: TcpStream) {
    let mut header_buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];
    let header_end = loop {
        let read_res =
            tokio::time::timeout(Duration::from_secs(10), client.read(&mut tmp)).await;
        let Ok(Ok(n)) = read_res else {
            return;
        };
        if n == 0 {
            return;
        }
        header_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = header_buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if header_buf.len() > 8192 {
            return;
        }
    };

    let head_str = String::from_utf8_lossy(&header_buf[..header_end]);
    let mut lines = head_str.split("\r\n");
    let Some(req_line) = lines.next() else {
        return;
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return;
    };

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = match target.rsplit_once(':') {
            Some((h, p)) => {
                let Ok(port_num) = p.parse::<u16>() else {
                    return;
                };
                (h.trim_matches(['[', ']']), port_num)
            }
            None => (target.trim_matches(['[', ']']), 443),
        };
        let Ok(addrs) = resolve_public_addrs(host, port).await else {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
            return;
        };
        let Ok(Ok(mut upstream)) =
            tokio::time::timeout(Duration::from_secs(12), TcpStream::connect(&addrs[..])).await
        else {
            let _ = client.write_all(b"HTTP/1.1 504 Gateway Timeout\r\n\r\n").await;
            return;
        };
        if client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .is_err()
        {
            return;
        }
        if header_buf.len() > header_end
            && upstream.write_all(&header_buf[header_end..]).await.is_err()
        {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    } else if let Ok(parsed) = Url::parse(target) {
        if parsed.scheme() != "http" {
            return;
        }
        let Some(host) = parsed.host_str() else {
            return;
        };
        let port = parsed.port().unwrap_or(80);
        let Ok(addrs) = resolve_public_addrs(host, port).await else {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
            return;
        };
        let Ok(Ok(mut upstream)) =
            tokio::time::timeout(Duration::from_secs(12), TcpStream::connect(&addrs[..])).await
        else {
            let _ = client.write_all(b"HTTP/1.1 504 Gateway Timeout\r\n\r\n").await;
            return;
        };
        let mut path_and_q = parsed.path().to_string();
        if path_and_q.is_empty() {
            path_and_q.push('/');
        }
        if let Some(q) = parsed.query() {
            path_and_q.push('?');
            path_and_q.push_str(q);
        }
        let mut forwarded = format!("{method} {path_and_q} HTTP/1.1\r\n");
        for line in lines {
            if line.is_empty() {
                break;
            }
            if line.to_ascii_lowercase().starts_with("proxy-") {
                continue;
            }
            forwarded.push_str(line);
            forwarded.push_str("\r\n");
        }
        forwarded.push_str("\r\n");
        if upstream.write_all(forwarded.as_bytes()).await.is_err() {
            return;
        }
        if header_buf.len() > header_end
            && upstream.write_all(&header_buf[header_end..]).await.is_err()
        {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    }
}

impl LocalConnectProxy {
    async fn start() -> Option<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.ok()?;
        let port = listener.local_addr().ok()?.port();
        let accept_task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(handle_proxy_client(stream));
            }
        });
        Some(Self { port, accept_task })
    }

    fn proxy_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

fn has_user_proxy_env() -> bool {
    [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .any(|k| {
        std::env::var_os(k)
            .map(|v| !v.is_empty())
            .unwrap_or(false)
    })
}

async fn maybe_start_local_dns_proxy(ytdlp_bin: &Path) -> Option<LocalConnectProxy> {
    if !is_real_ytdlp_binary(ytdlp_bin) || has_user_proxy_env() {
        return None;
    }
    LocalConnectProxy::start().await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstagramFeedItem {
    pub url: String,
    pub ext: &'static str,
    pub is_video: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstagramFeedPost {
    pub username: String,
    pub code: String,
    pub has_dash_video: bool,
    pub items: Vec<InstagramFeedItem>,
}

fn extract_ig_node_item(node: &Value) -> Option<InstagramFeedItem> {
    if let Some(vvs) = node.get("video_versions").and_then(|v| v.as_array()) {
        if let Some(url) = vvs
            .first()
            .and_then(|v| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|s| s.starts_with("http"))
        {
            return Some(InstagramFeedItem {
                url: url.to_string(),
                ext: "mp4",
                is_video: true,
            });
        }
    }
    if let Some(url) = node
        .get("video_url")
        .and_then(|u| u.as_str())
        .filter(|s| s.starts_with("http"))
    {
        return Some(InstagramFeedItem {
            url: url.to_string(),
            ext: "mp4",
            is_video: true,
        });
    }
    if let Some(cands) = node
        .pointer("/image_versions2/candidates")
        .and_then(|v| v.as_array())
    {
        if let Some(url) = cands
            .first()
            .and_then(|c| c.get("url"))
            .and_then(|u| u.as_str())
            .filter(|s| s.starts_with("http"))
        {
            return Some(InstagramFeedItem {
                url: url.to_string(),
                ext: "jpg",
                is_video: false,
            });
        }
    }
    if let Some(url) = node
        .get("display_uri")
        .or_else(|| node.get("display_url"))
        .and_then(|u| u.as_str())
        .filter(|s| s.starts_with("http"))
    {
        return Some(InstagramFeedItem {
            url: url.to_string(),
            ext: "jpg",
            is_video: false,
        });
    }
    None
}

/// Parses Instagram's `xig_polaris_media` (or `shortcode_media`) GraphQL JSON dump into
/// video, single-photo feed, or multi-slide carousel items.
pub fn parse_instagram_graphql_dump(json: &Value) -> Option<InstagramFeedPost> {
    let media = json
        .pointer("/data/xig_polaris_media")
        .or_else(|| json.pointer("/graphql/shortcode_media"))
        .or_else(|| json.pointer("/data/xdt_shortcode_media"))
        .or_else(|| json.pointer("/items/0"))?;

    let inner = media
        .get("if_not_gated_logged_out")
        .filter(|v| v.is_object())
        .unwrap_or(media);

    let code = inner
        .get("code")
        .or_else(|| inner.get("shortcode"))
        .or_else(|| media.get("code"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("post")
        .to_string();

    let username = inner
        .pointer("/user/username")
        .or_else(|| inner.pointer("/owner/username"))
        .or_else(|| media.pointer("/user/username"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("instagram")
        .to_string();

    let has_dash_video = inner
        .get("video_dash_manifest")
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false);

    let mut items = Vec::new();
    if let Some(carousel) = inner.get("carousel_media").and_then(|v| v.as_array()) {
        for slide in carousel {
            if let Some(item) = extract_ig_node_item(slide) {
                items.push(item);
            }
        }
    } else if let Some(edges) = inner
        .pointer("/edge_sidecar_to_children/edges")
        .and_then(|v| v.as_array())
    {
        for edge in edges {
            if let Some(node) = edge.get("node") {
                if let Some(item) = extract_ig_node_item(node) {
                    items.push(item);
                }
            }
        }
    } else if let Some(single) = extract_ig_node_item(inner) {
        items.push(single);
    }

    if items.is_empty() {
        return None;
    }

    Some(InstagramFeedPost {
        username,
        code,
        has_dash_video,
        items,
    })
}

pub fn is_instagram_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    lower == "instagram.com" || lower.ends_with(".instagram.com")
}

pub fn is_pinterest_host(host: &str) -> bool {
    let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if lower == "pin.it" || lower.ends_with(".pin.it") {
        return true;
    }
    let parts: Vec<&str> = lower.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    let Some(idx) = parts.iter().rposition(|&p| p == "pinterest") else {
        return false;
    };
    let tld_parts = &parts[idx + 1..];
    match tld_parts.len() {
        1 => {
            let tld = tld_parts[0];
            (2..=6).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic())
        }
        2 => {
            matches!(tld_parts[0], "co" | "com" | "org" | "net")
                && tld_parts[1].len() == 2
                && tld_parts[1].chars().all(|c| c.is_ascii_alphabetic())
        }
        _ => false,
    }
}

pub fn is_pinterest_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    parsed.host_str().map(is_pinterest_host).unwrap_or(false)
}

pub fn extract_pinterest_pin_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let segs: Vec<&str> = parsed
        .path_segments()?
        .filter(|s| !s.trim().is_empty())
        .collect();
    for pair in segs.windows(2) {
        if pair[0].eq_ignore_ascii_case("pin") {
            let id_candidate = pair[1]
                .rsplit("--")
                .next()
                .unwrap_or(pair[1])
                .trim_matches('/');
            let digits: String = id_candidate
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return Some(digits);
            }
            if !id_candidate.is_empty()
                && id_candidate
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Some(id_candidate.to_string());
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinterestMediaItem {
    pub url: String,
    pub fallback_url: Option<String>,
    pub ext: &'static str,
    pub is_video: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinterestPinMedia {
    pub pin_id: String,
    pub canonical_url: String,
    pub title: Option<String>,
    pub items: Vec<PinterestMediaItem>,
}

fn infer_pinterest_ext(url: &str, default_ext: &'static str) -> &'static str {
    let lower = Url::parse(url)
        .ok()
        .map(|u| u.path().to_ascii_lowercase())
        .unwrap_or_else(|| url.to_ascii_lowercase());
    if lower.ends_with(".mp4") {
        "mp4"
    } else if lower.ends_with(".mov") {
        "mov"
    } else if lower.ends_with(".webm") {
        "webm"
    } else if lower.ends_with(".m3u8") {
        "m3u8"
    } else if lower.ends_with(".gif") {
        "gif"
    } else if lower.ends_with(".png") {
        "png"
    } else if lower.ends_with(".webp") {
        "webp"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "jpg"
    } else {
        default_ext
    }
}

pub fn upgrade_pinimg_to_originals(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "i.pinimg.com" {
        return None;
    }
    let segs: Vec<String> = parsed
        .path_segments()?
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if segs.len() < 2 {
        return None;
    }
    let first = segs[0].as_str();
    if first == "originals" {
        return None;
    }
    let is_size_prefix = first
        .as_bytes()
        .first()
        .map(|b| b.is_ascii_digit())
        .unwrap_or(false)
        && first.contains('x');
    if !is_size_prefix {
        return None;
    }
    let rest = segs[1..].join("/");
    parsed.set_path(&format!("/originals/{rest}"));
    Some(parsed.to_string())
}

fn unescape_html_basic(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("\\u0026", "&")
        .replace("\\/", "/")
}

fn extract_video_from_list(video_list: &Value) -> Option<PinterestMediaItem> {
    let obj = video_list.as_object()?;
    const PREFERRED_KEYS: &[&str] = &[
        "V_720P", "V_EXP7", "V_EXP6", "V_EXP5", "V_EXP4", "V_EXP3", "V_480P", "V_360P",
    ];
    for key in PREFERRED_KEYS {
        if let Some(url) = obj
            .get(*key)
            .and_then(|v| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("http"))
        {
            let ext = infer_pinterest_ext(url, "mp4");
            if ext == "mp4" || ext == "mov" || ext == "webm" {
                return Some(PinterestMediaItem {
                    url: url.to_string(),
                    fallback_url: None,
                    ext,
                    is_video: true,
                });
            }
        }
    }
    for entry in obj.values() {
        if let Some(url) = entry
            .get("url")
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("http"))
        {
            let ext = infer_pinterest_ext(url, "");
            if ext == "mp4" || ext == "mov" || ext == "webm" {
                return Some(PinterestMediaItem {
                    url: url.to_string(),
                    fallback_url: None,
                    ext,
                    is_video: true,
                });
            }
        }
    }
    const HLS_KEYS: &[&str] = &["V_HLSV4", "V_HLSV3_WEB", "V_HLS"];
    for key in HLS_KEYS {
        if let Some(url) = obj
            .get(*key)
            .and_then(|v| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("http"))
        {
            if infer_pinterest_ext(url, "") == "m3u8" {
                return Some(PinterestMediaItem {
                    url: url.to_string(),
                    fallback_url: None,
                    ext: "m3u8",
                    is_video: true,
                });
            }
        }
    }
    for entry in obj.values() {
        if let Some(url) = entry
            .get("url")
            .and_then(|u| u.as_str())
            .filter(|u| u.starts_with("http"))
        {
            if infer_pinterest_ext(url, "") == "m3u8" {
                return Some(PinterestMediaItem {
                    url: url.to_string(),
                    fallback_url: None,
                    ext: "m3u8",
                    is_video: true,
                });
            }
        }
    }
    None
}

fn extract_image_from_pin_node(node: &Value) -> Option<PinterestMediaItem> {
    let candidates = [
        node.pointer("/images/orig/url"),
        node.pointer("/images/originals/url"),
        node.pointer("/imageSpec_orig/url"),
        node.pointer("/image_large_url"),
        node.pointer("/images/736x/url"),
        node.pointer("/imageSpec_736x/url"),
        node.pointer("/images/564x/url"),
    ];
    for cand in candidates {
        if let Some(url) = cand
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http"))
        {
            let clean = unescape_html_basic(url);
            if clean.contains("/avatars/") || clean.contains("/75x75_") {
                continue;
            }
            if let Some(upgraded) = upgrade_pinimg_to_originals(&clean) {
                let ext = infer_pinterest_ext(&upgraded, "jpg");
                return Some(PinterestMediaItem {
                    url: upgraded,
                    fallback_url: Some(clean),
                    ext,
                    is_video: false,
                });
            }
            let ext = infer_pinterest_ext(&clean, "jpg");
            return Some(PinterestMediaItem {
                url: clean,
                fallback_url: None,
                ext,
                is_video: false,
            });
        }
    }
    None
}

fn extract_title_from_pin_node(node: &Value) -> Option<String> {
    for key in ["grid_title", "title", "seo_title", "headline", "name"] {
        if let Some(s) = node.get(key).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("pinterest") {
                return Some(trimmed.chars().take(120).collect());
            }
        }
    }
    None
}

fn extract_items_from_pin_node(node: &Value) -> Vec<PinterestMediaItem> {
    let mut items = Vec::new();
    if let Some(pages) = node
        .pointer("/story_pin_data/pages")
        .or_else(|| node.pointer("/storyPinData/pages"))
        .and_then(|v| v.as_array())
    {
        for page in pages {
            if let Some(blocks) = page.get("blocks").and_then(|b| b.as_array()) {
                for block in blocks {
                    if let Some(vl) = block
                        .pointer("/video/video_list")
                        .or_else(|| block.pointer("/videoDataV2/videoList720P"))
                        .or_else(|| block.pointer("/videoDataV2/videoListMobile"))
                    {
                        if let Some(item) = extract_video_from_list(vl) {
                            items.push(item);
                            continue;
                        }
                    }
                    if let Some(img_node) = block.get("image") {
                        if let Some(item) = extract_image_from_pin_node(img_node) {
                            items.push(item);
                        }
                    }
                }
            }
            if items.is_empty() {
                if let Some(item) = extract_image_from_pin_node(page) {
                    items.push(item);
                }
            }
        }
        if !items.is_empty() {
            return items;
        }
    }

    for ptr in [
        "/videos/video_list",
        "/videos/videoList",
        "/video_list",
        "/videoDataV2/videoList720P",
        "/videoDataV2/videoListMobile",
    ] {
        if let Some(vl) = node.pointer(ptr) {
            if let Some(item) = extract_video_from_list(vl) {
                items.push(item);
                return items;
            }
        }
    }

    if let Some(item) = extract_image_from_pin_node(node) {
        items.push(item);
    }

    items
}

fn json_node_matches_pin_id(node: &Value, pin_id: &str) -> bool {
    if pin_id.is_empty() {
        return false;
    }
    for key in ["id", "entityId", "pin_id", "pinId"] {
        match node.get(key) {
            Some(Value::String(s)) if s == pin_id => return true,
            Some(Value::Number(n)) if n.to_string() == pin_id => return true,
            _ => {}
        }
    }
    false
}

fn find_pin_node_in_json<'a>(val: &'a Value, pin_id: &str, depth: usize) -> Option<&'a Value> {
    if depth > 24 {
        return None;
    }
    match val {
        Value::Object(map) => {
            if json_node_matches_pin_id(val, pin_id)
                && (val.get("images").is_some()
                    || val.get("imageSpec_orig").is_some()
                    || val.get("videos").is_some()
                    || val.get("story_pin_data").is_some()
                    || val.get("storyPinData").is_some())
            {
                return Some(val);
            }
            for child in map.values() {
                if let Some(found) = find_pin_node_in_json(child, pin_id, depth + 1) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for child in arr {
                if let Some(found) = find_pin_node_in_json(child, pin_id, depth + 1) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_json_ld_media(val: &Value) -> (Option<String>, Vec<PinterestMediaItem>) {
    let mut title = extract_title_from_pin_node(val);
    let mut items = Vec::new();

    if let Some(content_url) = val
        .get("contentUrl")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("http"))
    {
        let clean = unescape_html_basic(content_url);
        let ext = infer_pinterest_ext(&clean, "mp4");
        if matches!(ext, "mp4" | "mov" | "webm" | "m3u8") {
            items.push(PinterestMediaItem {
                url: clean,
                fallback_url: None,
                ext,
                is_video: true,
            });
            return (title, items);
        }
    }

    let img_url = match val.get("image") {
        Some(Value::String(s)) if s.starts_with("http") => Some(s.as_str()),
        Some(Value::Object(o)) => o
            .get("url")
            .or_else(|| o.get("contentUrl"))
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http")),
        Some(Value::Array(arr)) => arr.first().and_then(|v| {
            v.as_str()
                .or_else(|| v.get("url").and_then(|u| u.as_str()))
                .filter(|u| u.starts_with("http"))
        }),
        _ => None,
    };

    if let Some(raw_img) = img_url {
        let clean = unescape_html_basic(raw_img);
        if let Some(upgraded) = upgrade_pinimg_to_originals(&clean) {
            let ext = infer_pinterest_ext(&upgraded, "jpg");
            items.push(PinterestMediaItem {
                url: upgraded,
                fallback_url: Some(clean),
                ext,
                is_video: false,
            });
        } else {
            let ext = infer_pinterest_ext(&clean, "jpg");
            items.push(PinterestMediaItem {
                url: clean,
                fallback_url: None,
                ext,
                is_video: false,
            });
        }
    }

    if title.is_none() {
        if let Some(desc) = val.get("description").and_then(|v| v.as_str()) {
            let t = desc.trim();
            if !t.is_empty() {
                title = Some(t.chars().take(120).collect());
            }
        }
    }

    (title, items)
}

fn extract_attr_value(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let pos = search_from + rel;
        let preceded_ok = pos == 0
            || lower.as_bytes()[pos - 1].is_ascii_whitespace()
            || lower.as_bytes()[pos - 1] == b'<';
        let after_eq = pos + needle.len();
        search_from = after_eq;
        if !preceded_ok || after_eq >= tag.len() {
            continue;
        }
        let rest = &tag[after_eq..];
        let first = rest.as_bytes()[0];
        if first == b'"' || first == b'\'' {
            let quote = first as char;
            if let Some(end) = rest[1..].find(quote) {
                return Some(unescape_html_basic(&rest[1..1 + end]));
            }
        } else {
            let end = rest
                .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                .unwrap_or(rest.len());
            if end > 0 {
                return Some(unescape_html_basic(&rest[..end]));
            }
        }
    }
    None
}

fn extract_html_meta_content(html: &str, meta_key: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<meta") {
        let start = pos + rel;
        let Some(end_rel) = lower[start..].find('>') else {
            break;
        };
        let end = start + end_rel + 1;
        pos = end;
        let tag = &html[start..end];
        let matches_key = extract_attr_value(tag, "property")
            .map(|v| v.eq_ignore_ascii_case(meta_key))
            .unwrap_or(false)
            || extract_attr_value(tag, "name")
                .map(|v| v.eq_ignore_ascii_case(meta_key))
                .unwrap_or(false);
        if matches_key {
            if let Some(content) = extract_attr_value(tag, "content") {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn scan_pinimg_originals_in_html(html: &str) -> Option<String> {
    let needle = "https://i.pinimg.com/originals/";
    let mut pos = 0usize;
    while let Some(rel) = html[pos..].find(needle) {
        let start = pos + rel;
        let rest = &html[start..];
        let end = rest
            .find(|c: char| {
                c.is_ascii_whitespace()
                    || matches!(c, '"' | '\'' | '<' | '>' | '\\' | ')' | ']' | '}')
            })
            .unwrap_or(rest.len());
        pos = start + needle.len();
        let candidate = &rest[..end];
        if candidate.len() > needle.len() + 4 && !candidate.contains("/avatars/") {
            let ext = infer_pinterest_ext(candidate, "");
            if matches!(ext, "jpg" | "png" | "gif" | "webp") {
                return Some(candidate.to_string());
            }
        }
    }
    None
}

pub fn parse_pinterest_pin_html(html: &str, final_url: &str) -> Option<PinterestPinMedia> {
    let pin_id = extract_pinterest_pin_id(final_url).unwrap_or_default();
    let canonical_url = if !pin_id.is_empty() {
        format!("https://www.pinterest.com/pin/{pin_id}/")
    } else {
        final_url.to_string()
    };

    let mut json_ld_items: Vec<PinterestMediaItem> = Vec::new();
    let mut json_ld_title: Option<String> = None;
    let mut state_pin_media: Option<PinterestPinMedia> = None;

    let lower = html.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("<script") {
        let open_start = pos + rel;
        let Some(open_end_rel) = lower[open_start..].find('>') else {
            break;
        };
        let content_start = open_start + open_end_rel + 1;
        let Some(close_rel) = lower[content_start..].find("</script>") else {
            break;
        };
        let content_end = content_start + close_rel;
        pos = content_end + "</script>".len();

        let open_tag = &lower[open_start..content_start];
        let is_ld_json = open_tag.contains("application/ld+json");
        let is_state_json = open_tag.contains("application/json")
            || open_tag.contains("__pws_initial_props__")
            || open_tag.contains("data-relay-response");
        if !is_ld_json && !is_state_json {
            continue;
        }

        let body = html[content_start..content_end].trim();
        if body.is_empty() || !body.starts_with(['{', '[']) {
            continue;
        }
        let Ok(json) = serde_json::from_str::<Value>(body) else {
            continue;
        };

        if is_ld_json {
            let nodes: Vec<&Value> = match &json {
                Value::Array(arr) => arr.iter().collect(),
                other => vec![other],
            };
            for node in nodes {
                let (t, items) = extract_json_ld_media(node);
                if json_ld_title.is_none() {
                    json_ld_title = t;
                }
                if !items.is_empty() {
                    let new_has_video = items.iter().any(|i| i.is_video);
                    let cur_has_video = json_ld_items.iter().any(|i| i.is_video);
                    if json_ld_items.is_empty() || (new_has_video && !cur_has_video) {
                        json_ld_items = items;
                    }
                }
            }
            continue;
        }

        if !pin_id.is_empty() {
            if let Some(pin_node) = find_pin_node_in_json(&json, &pin_id, 0) {
                let items = extract_items_from_pin_node(pin_node);
                if !items.is_empty() {
                    let title = extract_title_from_pin_node(pin_node)
                        .or_else(|| extract_html_meta_content(html, "og:title"));
                    if items.iter().any(|i| i.is_video) {
                        return Some(PinterestPinMedia {
                            pin_id,
                            canonical_url,
                            title,
                            items,
                        });
                    }
                    if state_pin_media.is_none() {
                        state_pin_media = Some(PinterestPinMedia {
                            pin_id: pin_id.clone(),
                            canonical_url: canonical_url.clone(),
                            title,
                            items,
                        });
                    }
                }
            }
        }
    }

    let og_title = extract_html_meta_content(html, "og:title")
        .or_else(|| extract_html_meta_content(html, "twitter:title"));
    let fallback_title = json_ld_title.or(og_title);
    let resolved_id = if pin_id.is_empty() {
        "pin".to_string()
    } else {
        pin_id
    };

    if json_ld_items.iter().any(|i| i.is_video) {
        return Some(PinterestPinMedia {
            pin_id: resolved_id,
            canonical_url,
            title: fallback_title,
            items: json_ld_items,
        });
    }

    if let Some(state_media) = state_pin_media {
        return Some(state_media);
    }

    if !json_ld_items.is_empty() {
        return Some(PinterestPinMedia {
            pin_id: resolved_id,
            canonical_url,
            title: fallback_title,
            items: json_ld_items,
        });
    }

    for key in ["og:video:secure_url", "og:video:url", "og:video"] {
        if let Some(vid_url) = extract_html_meta_content(html, key) {
            if vid_url.starts_with("http") {
                let ext = infer_pinterest_ext(&vid_url, "");
                if matches!(ext, "mp4" | "mov" | "webm") {
                    return Some(PinterestPinMedia {
                        pin_id: resolved_id,
                        canonical_url,
                        title: fallback_title,
                        items: vec![PinterestMediaItem {
                            url: vid_url,
                            fallback_url: None,
                            ext,
                            is_video: true,
                        }],
                    });
                }
            }
        }
    }

    for key in ["og:image:secure_url", "og:image", "twitter:image:src", "twitter:image"] {
        if let Some(img_url) = extract_html_meta_content(html, key) {
            if img_url.starts_with("http") && !img_url.contains("pinterest_logo") {
                if let Some(upgraded) = upgrade_pinimg_to_originals(&img_url) {
                    let ext = infer_pinterest_ext(&upgraded, "jpg");
                    return Some(PinterestPinMedia {
                        pin_id: resolved_id,
                        canonical_url,
                        title: fallback_title,
                        items: vec![PinterestMediaItem {
                            url: upgraded,
                            fallback_url: Some(img_url),
                            ext,
                            is_video: false,
                        }],
                    });
                }
                let ext = infer_pinterest_ext(&img_url, "jpg");
                return Some(PinterestPinMedia {
                    pin_id: resolved_id,
                    canonical_url,
                    title: fallback_title,
                    items: vec![PinterestMediaItem {
                        url: img_url,
                        fallback_url: None,
                        ext,
                        is_video: false,
                    }],
                });
            }
        }
    }

    if let Some(orig_url) = scan_pinimg_originals_in_html(html) {
        let ext = infer_pinterest_ext(&orig_url, "jpg");
        return Some(PinterestPinMedia {
            pin_id: resolved_id,
            canonical_url,
            title: fallback_title,
            items: vec![PinterestMediaItem {
                url: orig_url,
                fallback_url: None,
                ext,
                is_video: false,
            }],
        });
    }

    None
}

pub fn derive_provisional_media_stem(raw_url: &str) -> String {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return "media_download".to_string();
    };
    let host = parsed.host_str().unwrap_or("media").to_ascii_lowercase();
    let label = if host.contains("youtu") {
        "youtube"
    } else if host.contains("instagram") {
        "instagram"
    } else if host.contains("tiktok") {
        "tiktok"
    } else if host.contains("soundcloud") {
        "soundcloud"
    } else if host.contains("bilibili") || host == "b23.tv" {
        "bilibili"
    } else if host.contains("vimeo") {
        "vimeo"
    } else if host.contains("twitter") || host == "x.com" || host.ends_with(".x.com") {
        "x"
    } else if host.contains("facebook") || host == "fb.watch" {
        "facebook"
    } else if is_pinterest_host(&host) {
        "pinterest"
    } else if host.contains("reddit") || host == "v.redd.it" {
        "reddit"
    } else {
        "media"
    };

    let raw_slug = if is_pinterest_host(&host) {
        extract_pinterest_pin_id(raw_url)
    } else {
        None
    }
    .or_else(|| {
        parsed
            .query_pairs()
            .find(|(k, v)| (k == "v" || k == "id") && !v.trim().is_empty())
            .map(|(_, v)| v.into_owned())
    })
    .or_else(|| {
        parsed
            .path_segments()
            .and_then(|segs| segs.rev().find(|s| !s.trim().is_empty()).map(str::to_string))
    })
    .unwrap_or_else(|| "item".to_string());

    let clean_slug: String = raw_slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(32)
        .collect();
    let slug = if clean_slug.is_empty() {
        "item"
    } else {
        clean_slug.as_str()
    };
    format!("{label}_{slug}")
}

pub fn derive_provisional_media_filename(raw_url: &str, fmt: MediaFormat) -> String {
    let stem = derive_provisional_media_stem(raw_url);
    let ext = match fmt {
        MediaFormat::AudioMp3 => "mp3",
        MediaFormat::AudioM4a => "m4a",
        MediaFormat::Auto
        | MediaFormat::VideoBest
        | MediaFormat::Video1080p
        | MediaFormat::Video720p => "mp4",
    };
    format!("{stem}.{ext}")
}

fn strip_auto_rename_counter(stem: &str) -> &str {
    if let Some(open) = stem.rfind(" (") {
        if stem.ends_with(')') {
            let digits = &stem[open + 2..stem.len() - 1];
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                return &stem[..open];
            }
        }
    }
    stem
}

fn is_provisional_media_filename(target_path: &Path, raw_url: &str) -> bool {
    let Some(stem) = target_path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let normalized = strip_auto_rename_counter(stem);
    normalized.eq_ignore_ascii_case(&derive_provisional_media_stem(raw_url))
}

pub struct YtDlpPack {
    app_data_dir: Option<PathBuf>,
}

impl YtDlpPack {
    pub fn new(app_data_dir: Option<PathBuf>) -> Self {
        Self { app_data_dir }
    }

    fn resolve_ytdlp(&self) -> Result<PathBuf, CoreError> {
        find_binary("yt-dlp", self.app_data_dir.as_deref()).ok_or_else(|| {
            CoreError::Other(
                "yt-dlp is not installed yet. Open Options -> Media & mirrors and click 'Install yt-dlp + ffmpeg' (1-click setup)."
                    .to_string(),
            )
        })
    }

    async fn resolve_or_install_ytdlp(
        &self,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<PathBuf, CoreError> {
        if let Ok(bin) = self.resolve_ytdlp() {
            return Ok(bin);
        }
        let Some(dir) = self.app_data_dir.as_deref() else {
            return self.resolve_ytdlp();
        };
        tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(CoreError::Cancelled);
                }
                install_ytdlp_binary(dir).await
            }
            res = install_ytdlp_binary(dir) => res,
        }
    }

    async fn resolve_or_install_ffmpeg(
        &self,
        ytdlp_bin: &Path,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<Option<PathBuf>, CoreError> {
        if let Some(bin) = find_binary("ffmpeg", self.app_data_dir.as_deref()) {
            return Ok(Some(bin));
        }
        // Only auto-download ffmpeg for real production yt-dlp binaries (never during mock-script unit tests)
        if !is_real_ytdlp_binary(ytdlp_bin) {
            return Ok(None);
        }
        let Some(dir) = self.app_data_dir.as_deref() else {
            return Ok(None);
        };
        let installed = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(CoreError::Cancelled);
                }
                install_ffmpeg_binary(dir).await
            }
            res = install_ffmpeg_binary(dir) => res,
        };
        match installed {
            Ok(path) => Ok(Some(path)),
            Err(err) => {
                tracing::warn!("auto-install ffmpeg failed: {err}");
                Ok(None)
            }
        }
    }

    fn append_js_runtime_if_available(&self, cmd: &mut Command, ytdlp_bin: &Path) {
        if !is_real_ytdlp_binary(ytdlp_bin) {
            return;
        }
        if find_binary("deno", self.app_data_dir.as_deref()).is_some() {
            return;
        }
        if let Some(node) = find_binary("node", self.app_data_dir.as_deref()) {
            cmd.args(["--js-runtimes", &format!("node:{}", node.display())]);
        }
    }

    async fn extract_instagram_feed_post(
        &self,
        ytdlp_bin: &Path,
        proxy_url: Option<&str>,
        url: &str,
        headers: &BTreeMap<String, String>,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<Option<InstagramFeedPost>, CoreError> {
        let scratch_dir = std::env::temp_dir().join(format!("vdm_ig_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&scratch_dir)?;
        let _guard = TempDirGuard(scratch_dir.clone());

        let mut cmd = Command::new(ytdlp_bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.current_dir(&scratch_dir);
        cmd.args(["--write-pages", "--simulate", "--no-warnings"]);
        if let Some(p) = proxy_url {
            cmd.args(["--proxy", p]);
        }
        append_safe_headers(&mut cmd, headers);
        cmd.arg("--")
            .arg(url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = cmd.spawn()?;
        tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(CoreError::Cancelled);
                }
                let _ = child.wait().await;
            }
            _ = child.wait() => {}
        }

        if let Ok(entries) = std::fs::read_dir(&scratch_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let fname = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !fname.ends_with(".dump") {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(json) = serde_json::from_slice::<Value>(&bytes) {
                        if let Some(post) = parse_instagram_graphql_dump(&json) {
                            return Ok(Some(post));
                        }
                    }
                }
            }
        }
        Ok(None)
    }

    async fn download_instagram_feed_items(
        &self,
        req: &DownloadRequest,
        post: &InstagramFeedPost,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<DownloadResult, CoreError> {
        let parent_dir = req.target_path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent_dir)?;

        // Remove 0-byte reserved placeholder so final `.jpg`/`.mp4` files have clean names
        if let Ok(md) = std::fs::metadata(&req.target_path) {
            if md.len() == 0 {
                let _ = std::fs::remove_file(&req.target_path);
            }
        }

        let is_prov = is_provisional_media_filename(&req.target_path, &req.url);
        let base_stem = if is_prov {
            format!("{}_{}", post.username, post.code)
        } else {
            req.target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("instagram_post")
                .to_string()
        };

        let client = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| CoreError::Http(e.to_string()))?;

        let count = post.items.len();
        let mut cumulative_bytes: u64 = 0;
        let mut first_saved_path: Option<PathBuf> = None;
        let mut meter = EmaSpeedMeter::new(0);
        let mut last_emit = Instant::now();

        for (idx, item) in post.items.iter().enumerate() {
            if *cancel_rx.borrow() {
                return Err(CoreError::Cancelled);
            }

            let desired_name = if count == 1 {
                sanitize_media_title(&base_stem, item.ext)
            } else {
                sanitize_media_title(&format!("{base_stem}_{:02}", idx + 1), item.ext)
            };
            let dest_path =
                resolve_and_reserve_path(parent_dir, &desired_name, ConflictPolicy::AutoRename)?;

            let resp = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        let _ = std::fs::remove_file(&dest_path);
                        return Err(CoreError::Cancelled);
                    }
                    return Err(CoreError::Cancelled);
                }
                res = client
                    .get(&item.url)
                    .header("Referer", "https://www.instagram.com/")
                    .send() => res.map_err(|e| CoreError::Http(e.to_string()))?,
            };

            if !resp.status().is_success() {
                let _ = std::fs::remove_file(&dest_path);
                return Err(CoreError::Http(format!(
                    "Instagram CDN returned HTTP {}",
                    resp.status().as_u16()
                )));
            }

            let item_len = resp.content_length();
            let est_total = if count == 1 { item_len } else { None };
            let mut file = tokio::fs::File::create(&dest_path).await?;
            let mut stream = resp.bytes_stream();

            loop {
                let next_chunk = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            drop(file);
                            let _ = std::fs::remove_file(&dest_path);
                            return Err(CoreError::Cancelled);
                        }
                        continue;
                    }
                    c = stream.next() => c,
                };
                let Some(chunk_res) = next_chunk else {
                    break;
                };
                let chunk = chunk_res.map_err(|e| CoreError::Http(e.to_string()))?;

                tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            drop(file);
                            let _ = std::fs::remove_file(&dest_path);
                            return Err(CoreError::Cancelled);
                        }
                    }
                    _ = req.speed_limiter.acquire(chunk.len()) => {}
                }

                file.write_all(&chunk).await?;
                cumulative_bytes += chunk.len() as u64;

                if last_emit.elapsed() >= Duration::from_millis(150) {
                    let (speed_bps, eta_seconds) = meter.sample(cumulative_bytes, est_total);
                    (req.on_progress)(ProgressReport {
                        downloaded_bytes: cumulative_bytes,
                        total_size: est_total,
                        speed_bps,
                        eta_seconds,
                        supports_range: false,
                        segments: vec![],
                    });
                    last_emit = Instant::now();
                }
            }
            file.flush().await?;
            if first_saved_path.is_none() {
                first_saved_path = Some(dest_path);
            }
        }

        if cumulative_bytes == 0 {
            return Err(CoreError::Other(
                "Instagram feed post produced 0 bytes".to_string(),
            ));
        }

        (req.on_progress)(ProgressReport {
            downloaded_bytes: cumulative_bytes,
            total_size: Some(cumulative_bytes),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: cumulative_bytes,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: first_saved_path,
        })
    }

    async fn fetch_pinterest_pin_media(
        &self,
        ytdlp_bin: Option<&Path>,
        proxy_url: Option<&str>,
        url: &str,
        headers: &BTreeMap<String, String>,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<Option<PinterestPinMedia>, CoreError> {
        let client = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .redirect(reqwest::redirect::Policy::limited(10))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| CoreError::Http(e.to_string()))?;

        let mut req_builder = client
            .get(url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("Accept-Encoding", "identity");

        for (k, v) in headers {
            if k.eq_ignore_ascii_case("cookie") {
                req_builder = req_builder.header("Cookie", v);
            }
        }

        let mut resolved_url = url.to_string();
        let direct_res = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return Err(CoreError::Cancelled);
                }
                None
            }
            res = req_builder.send() => res.ok(),
        };

        if let Some(resp) = direct_res {
            resolved_url = resp.url().to_string();
            if resp.status().is_success() {
                let text_res = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            return Err(CoreError::Cancelled);
                        }
                        None
                    }
                    t = resp.text() => t.ok(),
                };
                if let Some(html) = text_res {
                    if let Some(parsed) = parse_pinterest_pin_html(&html, &resolved_url) {
                        return Ok(Some(parsed));
                    }
                }
            }
        }

        let Some(bin) = ytdlp_bin else {
            return Ok(None);
        };
        let scratch_dir =
            std::env::temp_dir().join(format!("vdm_pin_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&scratch_dir)?;
        let _guard = TempDirGuard(scratch_dir.clone());

        let mut cmd = Command::new(bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.current_dir(&scratch_dir);
        cmd.args(["--write-pages", "--simulate", "--no-warnings"]);
        if let Some(p) = proxy_url {
            cmd.args(["--proxy", p]);
        }
        append_safe_headers(&mut cmd, headers);
        cmd.arg("--")
            .arg(&resolved_url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = cmd.spawn()?;
        tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(CoreError::Cancelled);
                }
                let _ = child.wait().await;
            }
            _ = child.wait() => {}
        }

        if let Ok(entries) = std::fs::read_dir(&scratch_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let fname = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !fname.ends_with(".dump") {
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&path) {
                    let dump_text = String::from_utf8_lossy(&bytes);
                    if let Some(parsed) = parse_pinterest_pin_html(&dump_text, &resolved_url) {
                        return Ok(Some(parsed));
                    }
                }
            }
        }

        Ok(None)
    }

    async fn download_pinterest_media_items(
        &self,
        req: &DownloadRequest,
        pin: &PinterestPinMedia,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<DownloadResult, CoreError> {
        let parent_dir = req.target_path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent_dir)?;

        if let Ok(md) = std::fs::metadata(&req.target_path) {
            if md.len() == 0 {
                let _ = std::fs::remove_file(&req.target_path);
            }
        }

        let is_prov = is_provisional_media_filename(&req.target_path, &req.url);
        let base_stem = if is_prov {
            pin.title
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|t| format!("{}_{}", t.trim(), pin.pin_id))
                .unwrap_or_else(|| format!("pinterest_{}", pin.pin_id))
        } else {
            req.target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("pinterest_pin")
                .to_string()
        };

        let client = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .redirect(reqwest::redirect::Policy::limited(10))
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|e| CoreError::Http(e.to_string()))?;

        let count = pin.items.len();
        let mut cumulative_bytes: u64 = 0;
        let mut first_saved_path: Option<PathBuf> = None;
        let mut meter = EmaSpeedMeter::new(0);
        let mut last_emit = Instant::now();

        for (idx, item) in pin.items.iter().enumerate() {
            if *cancel_rx.borrow() {
                return Err(CoreError::Cancelled);
            }

            let mut resp = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return Err(CoreError::Cancelled);
                    }
                    return Err(CoreError::Cancelled);
                }
                res = client
                    .get(&item.url)
                    .header("Referer", "https://www.pinterest.com/")
                    .send() => res.map_err(|e| CoreError::Http(e.to_string()))?,
            };

            if !resp.status().is_success() {
                if let Some(ref fb_url) = item.fallback_url {
                    resp = tokio::select! {
                        biased;
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                return Err(CoreError::Cancelled);
                            }
                            return Err(CoreError::Cancelled);
                        }
                        res = client
                            .get(fb_url)
                            .header("Referer", "https://www.pinterest.com/")
                            .send() => res.map_err(|e| CoreError::Http(e.to_string()))?,
                    };
                }
            }

            if !resp.status().is_success() {
                return Err(CoreError::Http(format!(
                    "Pinterest CDN returned HTTP {}",
                    resp.status().as_u16()
                )));
            }

            let content_ext = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|ct| {
                    let lower = ct.to_ascii_lowercase();
                    if lower.contains("image/png") {
                        "png"
                    } else if lower.contains("image/gif") {
                        "gif"
                    } else if lower.contains("image/webp") {
                        "webp"
                    } else if lower.contains("image/jpeg") || lower.contains("image/jpg") {
                        "jpg"
                    } else if lower.contains("video/mp4") {
                        "mp4"
                    } else if lower.contains("video/webm") {
                        "webm"
                    } else {
                        item.ext
                    }
                })
                .unwrap_or(item.ext);

            let desired_name = if count == 1 {
                sanitize_media_title(&base_stem, content_ext)
            } else {
                sanitize_media_title(&format!("{base_stem}_{:02}", idx + 1), content_ext)
            };
            let dest_path =
                resolve_and_reserve_path(parent_dir, &desired_name, ConflictPolicy::AutoRename)?;

            let item_len = resp.content_length();
            let est_total = if count == 1 { item_len } else { None };
            let mut file = tokio::fs::File::create(&dest_path).await?;
            let mut stream = resp.bytes_stream();

            loop {
                let next_chunk = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            drop(file);
                            let _ = std::fs::remove_file(&dest_path);
                            return Err(CoreError::Cancelled);
                        }
                        continue;
                    }
                    c = stream.next() => c,
                };
                let Some(chunk_res) = next_chunk else {
                    break;
                };
                let chunk = chunk_res.map_err(|e| CoreError::Http(e.to_string()))?;

                tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => {
                        if *cancel_rx.borrow() {
                            drop(file);
                            let _ = std::fs::remove_file(&dest_path);
                            return Err(CoreError::Cancelled);
                        }
                    }
                    _ = req.speed_limiter.acquire(chunk.len()) => {}
                }

                file.write_all(&chunk).await?;
                cumulative_bytes += chunk.len() as u64;

                if last_emit.elapsed() >= Duration::from_millis(150) {
                    let (speed_bps, eta_seconds) = meter.sample(cumulative_bytes, est_total);
                    (req.on_progress)(ProgressReport {
                        downloaded_bytes: cumulative_bytes,
                        total_size: est_total,
                        speed_bps,
                        eta_seconds,
                        supports_range: false,
                        segments: vec![],
                    });
                    last_emit = Instant::now();
                }
            }
            file.flush().await?;
            if first_saved_path.is_none() {
                first_saved_path = Some(dest_path);
            }
        }

        if cumulative_bytes == 0 {
            return Err(CoreError::Other(
                "Pinterest pin download produced 0 bytes".to_string(),
            ));
        }

        (req.on_progress)(ProgressReport {
            downloaded_bytes: cumulative_bytes,
            total_size: Some(cumulative_bytes),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: cumulative_bytes,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: first_saved_path,
        })
    }

    async fn download_hls_url_via_ytdlp(
        &self,
        ytdlp_bin: &Path,
        ffmpeg_bin: Option<&Path>,
        proxy_url: Option<&str>,
        hls_url: &str,
        title_hint: Option<&str>,
        req: &DownloadRequest,
        cancel_rx: &mut tokio::sync::watch::Receiver<bool>,
    ) -> Result<DownloadResult, CoreError> {
        let mut cmd = Command::new(ytdlp_bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args([
            "--no-playlist",
            "--force-overwrites",
            "--merge-output-format",
            "mp4",
        ]);
        if let Some(p) = proxy_url {
            cmd.args(["--proxy", p]);
        }
        if let Some(ffmpeg) = ffmpeg_bin {
            if let Some(dir) = ffmpeg.parent() {
                cmd.arg("--ffmpeg-location").arg(dir);
            }
        }
        cmd.args(["--add-header", "Referer:https://www.pinterest.com/"]);
        let escaped_out = escape_ytdlp_output_template(&req.target_path);
        cmd.arg("-o")
            .arg(&escaped_out)
            .arg("--")
            .arg(hls_url)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Ok(md) = std::fs::metadata(&req.target_path) {
            if md.len() == 0 {
                let _ = std::fs::remove_file(&req.target_path);
            }
        }

        let mut child = cmd.spawn()?;
        let status = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(CoreError::Cancelled);
                }
                child.wait().await?
            }
            st = child.wait() => st?,
        };
        if !status.success() {
            return Err(CoreError::Other(format!(
                "yt-dlp HLS fallback exited with status {status}"
            )));
        }

        let mut actual_path = req.target_path.clone();
        let final_size = std::fs::metadata(&actual_path)
            .map(|m| m.len())
            .unwrap_or(0);
        if final_size == 0 {
            return Err(CoreError::Other(
                "yt-dlp HLS fallback produced 0 bytes".to_string(),
            ));
        }

        if is_provisional_media_filename(&req.target_path, &req.url) {
            if let Some(title) = title_hint.filter(|s| !s.trim().is_empty()) {
                let pretty_name = sanitize_media_title(title, "mp4");
                if let Some(parent) = actual_path.parent() {
                    if let Ok(reserved) = resolve_and_reserve_path(
                        parent,
                        &pretty_name,
                        ConflictPolicy::AutoRename,
                    ) {
                        let _ = std::fs::remove_file(&reserved);
                        if std::fs::rename(&actual_path, &reserved).is_ok() {
                            actual_path = reserved;
                        }
                    }
                }
            }
        }

        let resolved_final_path = if actual_path != req.target_path {
            Some(actual_path)
        } else {
            None
        };

        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_size,
            total_size: Some(final_size),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: final_size,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: resolved_final_path,
        })
    }
}

fn is_real_ytdlp_binary(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.len() >= 1_000_000)
        .unwrap_or(false)
}

pub fn sanitize_media_title(title: &str, ext: &str) -> String {
    // Replace path separators inside media titles (e.g. "OFFICIAL M/V", "AC/DC")
    // BEFORE sanitize_filename so titles are never truncated at '/'.
    let flattened = title.replace(['/', '\\'], "-");
    let clean_ext = ext.trim().trim_start_matches('.');
    if clean_ext.is_empty() {
        sanitize_filename(&flattened)
    } else {
        sanitize_filename(&format!("{flattened}.{clean_ext}"))
    }
}

pub fn escape_ytdlp_output_template(path: &Path) -> String {
    path.to_string_lossy().replace('%', "%%")
}

fn append_safe_headers(cmd: &mut Command, headers: &BTreeMap<String, String>) {
    for (k, v) in headers {
        let key = k.trim();
        let val = v.trim();
        if key.is_empty()
            || val.is_empty()
            || key.contains(['\r', '\n', ':'])
            || val.contains(['\r', '\n'])
        {
            continue;
        }
        cmd.arg("--add-header").arg(format!("{key}:{val}"));
    }
}

#[async_trait]
impl DownloadPack for YtDlpPack {
    fn id(&self) -> &'static str {
        "ytdlp"
    }

    fn priority(&self) -> u32 {
        30
    }

    fn matches(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url.trim()) else {
            return false;
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return false;
        }
        let Some(host) = parsed.host_str() else {
            return false;
        };
        let lower_host = host.to_ascii_lowercase();
        is_pinterest_host(&lower_host)
            || MEDIA_SITE_HOSTS
                .iter()
                .any(|h| lower_host == *h || lower_host.ends_with(&format!(".{h}")))
    }

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let bin = self.resolve_ytdlp()?;
        let proxy = maybe_start_local_dns_proxy(&bin).await;
        let proxy_url = proxy.as_ref().map(|p| p.proxy_url());

        let mut cmd = Command::new(&bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args(["--dump-single-json", "--no-playlist", "--no-warnings"]);
        if let Some(ref p) = proxy_url {
            cmd.args(["--proxy", p]);
        }
        self.append_js_runtime_if_available(&mut cmd, &bin);
        append_safe_headers(&mut cmd, headers);
        cmd.arg("--")
            .arg(url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let out = cmd.output().await?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            if is_instagram_url(url) && err.contains("There is no video in this post") {
                let (_tx, mut rx) = tokio::sync::watch::channel(false);
                if let Ok(Some(post)) = self
                    .extract_instagram_feed_post(&bin, proxy_url.as_deref(), url, headers, &mut rx)
                    .await
                {
                    let first_ext = post.items.first().map(|i| i.ext).unwrap_or("jpg");
                    return Ok(RemoteFile {
                        url: url.to_string(),
                        final_url: url.to_string(),
                        filename: sanitize_media_title(
                            &format!("{}_{}", post.username, post.code),
                            first_ext,
                        ),
                        file_size: None,
                        supports_range: false,
                        etag: None,
                        last_modified: None,
                        content_type: Some("image/jpeg".to_string()),
                    });
                }
            }
            if is_pinterest_url(url) {
                let (_tx, mut rx) = tokio::sync::watch::channel(false);
                if let Ok(Some(pin_media)) = self
                    .fetch_pinterest_pin_media(
                        Some(&bin),
                        proxy_url.as_deref(),
                        url,
                        headers,
                        &mut rx,
                    )
                    .await
                {
                    let raw_ext = pin_media.items.first().map(|i| i.ext).unwrap_or("jpg");
                    let first_ext = if raw_ext == "m3u8" { "mp4" } else { raw_ext };
                    let stem = pin_media
                        .title
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("pinterest_{}", pin_media.pin_id));
                    let ctype = match first_ext {
                        "mp4" => "video/mp4",
                        "png" => "image/png",
                        "gif" => "image/gif",
                        "webp" => "image/webp",
                        _ => "image/jpeg",
                    };
                    return Ok(RemoteFile {
                        url: url.to_string(),
                        final_url: pin_media.canonical_url,
                        filename: sanitize_media_title(&stem, first_ext),
                        file_size: None,
                        supports_range: false,
                        etag: None,
                        last_modified: None,
                        content_type: Some(ctype.to_string()),
                    });
                }
            }
            return Err(CoreError::Other(format!("yt-dlp probe failed: {err}")));
        }

        let json: Value = serde_json::from_slice(&out.stdout)?;
        let title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("video");
        let ext = json.get("ext").and_then(|v| v.as_str()).unwrap_or("mp4");
        let size = json
            .get("filesize")
            .or_else(|| json.get("filesize_approx"))
            .and_then(|v| v.as_u64());

        Ok(RemoteFile {
            url: url.to_string(),
            final_url: url.to_string(),
            filename: sanitize_media_title(title, ext),
            file_size: size,
            supports_range: false,
            etag: None,
            last_modified: None,
            content_type: Some("video/mp4".to_string()),
        })
    }

    async fn run_download(&self, req: DownloadRequest) -> Result<DownloadResult, CoreError> {
        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }

        let mut cancel_rx = req.cancel_rx.clone();

        // Fast-path for Pinterest photo/GIF pins: extract & download directly via HTTP
        // without waiting for yt-dlp or ffmpeg auto-installation on first run.
        let mut effective_url = req.url.clone();
        let mut pin_fallback_media: Option<PinterestPinMedia> = None;
        let mut pinterest_checked = false;
        if is_pinterest_url(&req.url)
            && !matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a)
        {
            if let Ok(Some(pin_media)) = self
                .fetch_pinterest_pin_media(None, None, &req.url, &req.headers, &mut cancel_rx)
                .await
            {
                pinterest_checked = true;
                if !pin_media.canonical_url.is_empty() {
                    effective_url = pin_media.canonical_url.clone();
                }
                let has_video = pin_media.items.iter().any(|i| i.is_video);
                let all_direct = pin_media.items.iter().all(|i| i.ext != "m3u8");
                if req.media_format == MediaFormat::Auto
                    && all_direct
                    && (!has_video || pin_media.items.len() > 1)
                {
                    return self
                        .download_pinterest_media_items(&req, &pin_media, &mut cancel_rx)
                        .await;
                }
                pin_fallback_media = Some(pin_media);
            }
        }

        let bin = self.resolve_or_install_ytdlp(&mut cancel_rx).await?;
        let mut ffmpeg_bin = find_binary("ffmpeg", self.app_data_dir.as_deref());

        let proxy = maybe_start_local_dns_proxy(&bin).await;
        let proxy_url = proxy.as_ref().map(|p| p.proxy_url());

        // Instagram unified handler: runs BEFORE auto-downloading ffmpeg so IG photos/carousels start immediately
        let mut ig_fallback_post: Option<InstagramFeedPost> = None;
        if is_instagram_url(&req.url)
            && is_real_ytdlp_binary(&bin)
            && !matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a)
        {
            if let Ok(Some(post)) = self
                .extract_instagram_feed_post(
                    &bin,
                    proxy_url.as_deref(),
                    &req.url,
                    &req.headers,
                    &mut cancel_rx,
                )
                .await
            {
                let prefer_dash_1080p = post.items.len() == 1
                    && post.items[0].is_video
                    && post.has_dash_video
                    && ffmpeg_bin.is_some()
                    && matches!(req.media_format, MediaFormat::VideoBest | MediaFormat::Video1080p);

                if !prefer_dash_1080p {
                    return self
                        .download_instagram_feed_items(&req, &post, &mut cancel_rx)
                        .await;
                }
                ig_fallback_post = Some(post);
            }
        }

        // Pinterest fallback via yt-dlp --write-pages (if direct reqwest did not extract media)
        if !pinterest_checked && is_pinterest_url(&req.url) && is_real_ytdlp_binary(&bin) {
            if let Ok(Some(pin_media)) = self
                .fetch_pinterest_pin_media(
                    Some(&bin),
                    proxy_url.as_deref(),
                    &req.url,
                    &req.headers,
                    &mut cancel_rx,
                )
                .await
            {
                if !pin_media.canonical_url.is_empty() {
                    effective_url = pin_media.canonical_url.clone();
                }
                let has_video = pin_media.items.iter().any(|i| i.is_video);
                let all_direct = pin_media.items.iter().all(|i| i.ext != "m3u8");
                if matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a) {
                    if !has_video {
                        return Err(CoreError::Other(
                            "This Pinterest pin contains only images (no audio track to convert to MP3/M4A). Select Auto or Best MP4 to download the full-resolution image."
                                .to_string(),
                        ));
                    }
                } else if req.media_format == MediaFormat::Auto && !has_video && all_direct {
                    return self
                        .download_pinterest_media_items(&req, &pin_media, &mut cancel_rx)
                        .await;
                } else {
                    pin_fallback_media = Some(pin_media);
                }
            }
        }

        // Only auto-install ffmpeg when actually invoking yt-dlp for video/audio downloads
        if ffmpeg_bin.is_none() {
            ffmpeg_bin = self
                .resolve_or_install_ffmpeg(&bin, &mut cancel_rx)
                .await?;
        }

        if req.media_format == MediaFormat::AudioMp3 && ffmpeg_bin.is_none() {
            return Err(CoreError::Other(
                "MP3 audio extraction requires ffmpeg. Open Options -> Media & mirrors and click 'Install yt-dlp + ffmpeg' (1-click setup)."
                    .to_string(),
            ));
        }

        let has_ffmpeg = ffmpeg_bin.is_some();

        let mut cmd = Command::new(&bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        cmd.args([
            "--newline",
            "--no-simulate",
            "--progress",
            "--progress-delta",
            "0.25",
            "--force-overwrites",
            "--print",
            "before_dl:VDM_TITLE:%(title)s",
            "--print",
            "after_move:VDM_FINAL:%(filepath)s",
            "--progress-template",
            "download:VDM_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress._percent_str)s",
        ]);

        if is_instagram_url(&req.url) {
            cmd.args(["--playlist-items", "1"]);
        } else {
            cmd.arg("--no-playlist");
        }

        if let Some(ref p) = proxy_url {
            cmd.args(["--proxy", p]);
        }
        self.append_js_runtime_if_available(&mut cmd, &bin);

        if let Some(ref ffmpeg) = ffmpeg_bin {
            if let Some(dir) = ffmpeg.parent() {
                cmd.arg("--ffmpeg-location").arg(dir);
            }
        }

        match req.media_format {
            MediaFormat::AudioMp3 => {
                cmd.args([
                    "-x",
                    "--audio-format",
                    "mp3",
                    "--audio-quality",
                    "0",
                    "--embed-metadata",
                ]);
            }
            MediaFormat::AudioM4a => {
                if has_ffmpeg {
                    cmd.args([
                        "-x",
                        "--audio-format",
                        "m4a",
                        "--audio-quality",
                        "0",
                        "--embed-metadata",
                    ]);
                } else {
                    cmd.args(["-f", "bestaudio[ext=m4a]/bestaudio"]);
                }
            }
            MediaFormat::Video1080p => {
                if has_ffmpeg {
                    cmd.args([
                        "-f",
                        "bestvideo[vcodec^=avc1][height<=1080]+bestaudio[acodec^=mp4a]/bestvideo[height<=1080]+bestaudio/best[height<=1080]/best",
                        "--merge-output-format",
                        "mp4",
                    ]);
                } else {
                    cmd.args(["-f", "best[height<=1080][ext=mp4]/best[height<=1080]/best"]);
                }
            }
            MediaFormat::Video720p => {
                if has_ffmpeg {
                    cmd.args([
                        "-f",
                        "bestvideo[vcodec^=avc1][height<=720]+bestaudio[acodec^=mp4a]/bestvideo[height<=720]+bestaudio/best[height<=720]/best",
                        "--merge-output-format",
                        "mp4",
                    ]);
                } else {
                    cmd.args(["-f", "best[height<=720][ext=mp4]/best[height<=720]/best"]);
                }
            }
            MediaFormat::VideoBest => {
                if has_ffmpeg {
                    cmd.args([
                        "-f",
                        "bestvideo[vcodec^=avc1]+bestaudio[acodec^=mp4a]/bestvideo+bestaudio/best",
                        "--merge-output-format",
                        "mp4",
                    ]);
                } else {
                    cmd.args(["-f", "best[ext=mp4]/best"]);
                }
            }
            MediaFormat::Auto => {
                if has_ffmpeg {
                    let ext = req
                        .target_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase());
                    if ext.as_deref() == Some("mp4") {
                        cmd.args(["--merge-output-format", "mp4"]);
                    }
                } else if is_real_ytdlp_binary(&bin) {
                    cmd.args(["-f", "best[ext=mp4]/best"]);
                }
            }
        }

        let rate_limit = req.speed_limiter.effective_limit_bps();
        if rate_limit > 0 {
            cmd.args(["--limit-rate", &rate_limit.to_string()]);
        }

        append_safe_headers(&mut cmd, &req.headers);

        let escaped_out = escape_ytdlp_output_template(&req.target_path);
        cmd.arg("-o")
            .arg(&escaped_out)
            .arg("--")
            .arg(&effective_url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Ok(md) = std::fs::metadata(&req.target_path) {
            if md.len() == 0 {
                let _ = std::fs::remove_file(&req.target_path);
            }
        }

        let mut child = cmd.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| CoreError::Other("failed to capture yt-dlp stdout".into()))?;
        let stderr = child.stderr.take();
        let stderr_handle = tokio::spawn(async move {
            let mut buf = String::new();
            if let Some(se) = stderr {
                let mut reader = BufReader::new(se).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if buf.len() < 4096 {
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(&line);
                    }
                }
            }
            buf
        });

        let mut reader = BufReader::new(stdout);
        let mut line_buf = Vec::new();
        let mut reported_final_path: Option<PathBuf> = None;
        let mut captured_title: Option<String> = None;

        loop {
            line_buf.clear();
            let bytes_read = tokio::select! {
                biased;
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        return Err(CoreError::Cancelled);
                    }
                    continue;
                }
                res = reader.read_until(b'\n', &mut line_buf) => res?,
            };
            if bytes_read == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&line_buf);
            let trimmed = line.trim();

            if let Some(t_str) = trimmed.strip_prefix("VDM_TITLE:") {
                let t = t_str.trim();
                if !t.is_empty() && !t.eq_ignore_ascii_case("NA") {
                    captured_title = Some(t.to_string());
                }
                continue;
            }

            if let Some(path_str) = trimmed.strip_prefix("VDM_FINAL:") {
                let p = path_str.trim();
                if !p.is_empty() {
                    reported_final_path = Some(PathBuf::from(p));
                }
                continue;
            }

            if let Some(report) = parse_structured_progress(trimmed) {
                (req.on_progress)(report);
            } else if parse_ytdlp_percent(trimmed).is_some() {
                (req.on_progress)(ProgressReport {
                    downloaded_bytes: 0,
                    total_size: None,
                    speed_bps: 0,
                    eta_seconds: None,
                    supports_range: false,
                    segments: vec![],
                });
            }
        }

        let status = tokio::select! {
            biased;
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    return Err(CoreError::Cancelled);
                }
                child.wait().await?
            }
            st = child.wait() => st?,
        };
        let stderr_text = stderr_handle.await.unwrap_or_default();

        if !status.success() {
            if let Some(ref post) = ig_fallback_post {
                return self
                    .download_instagram_feed_items(&req, post, &mut cancel_rx)
                    .await;
            }
            if let Some(ref pin_media) = pin_fallback_media {
                if !matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a) {
                    if let Some(hls) = pin_media
                        .items
                        .iter()
                        .find(|i| i.is_video && i.ext == "m3u8")
                    {
                        return self
                            .download_hls_url_via_ytdlp(
                                &bin,
                                ffmpeg_bin.as_deref(),
                                proxy_url.as_deref(),
                                &hls.url,
                                pin_media.title.as_deref(),
                                &req,
                                &mut cancel_rx,
                            )
                            .await;
                    }
                    if pin_media.items.iter().all(|i| i.ext != "m3u8") {
                        return self
                            .download_pinterest_media_items(&req, pin_media, &mut cancel_rx)
                            .await;
                    }
                }
            }
            if is_pinterest_url(&req.url)
                && (stderr_text.contains("No video formats found")
                    || stderr_text.contains("Unsupported URL"))
            {
                if matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a) {
                    return Err(CoreError::Other(
                        "This Pinterest pin contains only images (no audio track to convert to MP3/M4A). Select Auto or Best MP4 to download the full-resolution image."
                            .to_string(),
                    ));
                }
                if let Ok(Some(pin_media)) = self
                    .fetch_pinterest_pin_media(
                        Some(&bin),
                        proxy_url.as_deref(),
                        &req.url,
                        &req.headers,
                        &mut cancel_rx,
                    )
                    .await
                {
                    if let Some(hls) = pin_media
                        .items
                        .iter()
                        .find(|i| i.is_video && i.ext == "m3u8")
                    {
                        return self
                            .download_hls_url_via_ytdlp(
                                &bin,
                                ffmpeg_bin.as_deref(),
                                proxy_url.as_deref(),
                                &hls.url,
                                pin_media.title.as_deref(),
                                &req,
                                &mut cancel_rx,
                            )
                            .await;
                    }
                    if pin_media.items.iter().all(|i| i.ext != "m3u8") {
                        return self
                            .download_pinterest_media_items(&req, &pin_media, &mut cancel_rx)
                            .await;
                    }
                }
            }
            if is_instagram_url(&req.url) && stderr_text.contains("There is no video in this post") {
                if matches!(req.media_format, MediaFormat::AudioMp3 | MediaFormat::AudioM4a) {
                    return Err(CoreError::Other(
                        "This Instagram feed post contains only photos (no audio track to convert to MP3/M4A). Select Auto or MP4 to download the feed photos."
                            .to_string(),
                    ));
                }
                if let Ok(Some(post)) = self
                    .extract_instagram_feed_post(
                        &bin,
                        proxy_url.as_deref(),
                        &req.url,
                        &req.headers,
                        &mut cancel_rx,
                    )
                    .await
                {
                    return self
                        .download_instagram_feed_items(&req, &post, &mut cancel_rx)
                        .await;
                }
            }
            let detail = if stderr_text.trim().is_empty() {
                format!("yt-dlp exited with status {status}")
            } else {
                format!("yt-dlp exited with status {status}: {}", stderr_text.trim())
            };
            return Err(CoreError::Other(detail));
        }

        let mut actual_path = reported_final_path
            .filter(|p| p.is_file() && std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) > 0)
            .unwrap_or_else(|| req.target_path.clone());

        let final_size = std::fs::metadata(&actual_path)
            .map(|m| m.len())
            .unwrap_or(0);
        if final_size == 0 {
            let detail = if stderr_text.trim().is_empty() {
                "yt-dlp finished without producing a non-empty media file. Open Options -> Media & mirrors and click 'Install yt-dlp + ffmpeg'."
                    .to_string()
            } else {
                format!(
                    "yt-dlp finished without producing a non-empty media file ({})",
                    stderr_text.trim()
                )
            };
            return Err(CoreError::Other(detail));
        }

        // Remove unused 0-byte placeholder if yt-dlp wrote a merged file under another extension
        if actual_path != req.target_path {
            if let Ok(md) = std::fs::metadata(&req.target_path) {
                if md.len() == 0 {
                    let _ = std::fs::remove_file(&req.target_path);
                }
            }
        }

        // If `add_task` used a provisional instant filename (`youtube_xyz.mp4`), rename to the real media title cleanly
        if is_provisional_media_filename(&req.target_path, &req.url) {
            if let Some(ref title) = captured_title {
                let ext = actual_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("mp4");
                let pretty_name = sanitize_media_title(title, ext);
                if let Some(parent) = actual_path.parent() {
                    if !actual_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n == pretty_name)
                        .unwrap_or(false)
                    {
                        if let Ok(reserved) = resolve_and_reserve_path(
                            parent,
                            &pretty_name,
                            ConflictPolicy::AutoRename,
                        ) {
                            let _ = std::fs::remove_file(&reserved);
                            if std::fs::rename(&actual_path, &reserved).is_ok() {
                                actual_path = reserved;
                            }
                        }
                    }
                }
            }
        }

        let resolved_final_path = if actual_path != req.target_path {
            Some(actual_path)
        } else {
            None
        };

        (req.on_progress)(ProgressReport {
            downloaded_bytes: final_size,
            total_size: Some(final_size),
            speed_bps: 0,
            eta_seconds: Some(0),
            supports_range: false,
            segments: vec![],
        });

        Ok(DownloadResult {
            total_bytes: final_size,
            supports_range: false,
            etag: None,
            last_modified: None,
            final_path: resolved_final_path,
        })
    }
}

fn parse_opt_u64(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("NA")
        || trimmed.eq_ignore_ascii_case("None")
    {
        return None;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| v as u64)
}

fn parse_structured_progress(line: &str) -> Option<ProgressReport> {
    let body = line.strip_prefix("VDM_PROG|")?;
    let parts: Vec<&str> = body.split('|').collect();
    if parts.len() < 5 {
        return None;
    }
    let downloaded_bytes = parse_opt_u64(parts[0]).unwrap_or(0);
    let total_size = parse_opt_u64(parts[1]).or_else(|| parse_opt_u64(parts[2]));
    let speed_bps = parse_opt_u64(parts[3]).unwrap_or(0);
    let eta_seconds = parse_opt_u64(parts[4]);

    Some(ProgressReport {
        downloaded_bytes,
        total_size,
        speed_bps,
        eta_seconds,
        supports_range: false,
        segments: vec![],
    })
}

pub fn parse_ytdlp_percent(line: &str) -> Option<f64> {
    if !line.contains("[download]") {
        return None;
    }
    let pct_idx = line.find('%')?;
    let before = line[..pct_idx].trim();
    let num_str = before.split_whitespace().last()?;
    num_str.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinterest_host_and_pack_matching() {
        assert!(is_pinterest_url("https://www.pinterest.com/pin/123456789/"));
        assert!(is_pinterest_url("https://id.pinterest.com/pin/123456789/"));
        assert!(is_pinterest_url("https://www.pinterest.co.uk/pin/123456789/"));
        assert!(is_pinterest_url("https://pinterest.com.au/pin/123456789/"));
        assert!(is_pinterest_url("https://pinterest.jp/pin/123456789/"));
        assert!(is_pinterest_url("https://pin.it/3AbCdEfGh"));
        assert!(!is_pinterest_url(
            "https://i.pinimg.com/originals/ab/cd/ef/abcdef.jpg"
        ));
        assert!(!is_pinterest_url("https://evilpinterest.com/pin/123"));
        assert!(!is_pinterest_url("https://pinterest.evil.com/pin/123"));

        let pack = YtDlpPack::new(None);
        assert!(pack.matches("https://id.pinterest.com/pin/987654321/"));
        assert!(pack.matches("https://pin.it/3AbCdEfGh"));
        assert!(!pack.matches("https://i.pinimg.com/originals/ab/cd/ef/abcdef.jpg"));

        assert_eq!(
            derive_provisional_media_stem(
                "https://www.pinterest.com/pin/987654321/sent/?invite_code=1"
            ),
            "pinterest_987654321"
        );
        assert_eq!(
            derive_provisional_media_stem("https://www.pinterest.com/pin/cool-art--555444333/"),
            "pinterest_555444333"
        );
        assert_eq!(
            derive_provisional_media_stem("https://pin.it/3AbCdEfGh"),
            "pinterest_3AbCdEfGh"
        );
    }

    #[test]
    fn pinterest_originals_upgrade() {
        assert_eq!(
            upgrade_pinimg_to_originals("https://i.pinimg.com/736x/ab/cd/ef/pic.jpg").as_deref(),
            Some("https://i.pinimg.com/originals/ab/cd/ef/pic.jpg")
        );
        assert_eq!(
            upgrade_pinimg_to_originals("https://i.pinimg.com/236x/11/22/33/pic.png").as_deref(),
            Some("https://i.pinimg.com/originals/11/22/33/pic.png")
        );
        assert_eq!(
            upgrade_pinimg_to_originals("https://i.pinimg.com/originals/ab/cd/ef/pic.jpg"),
            None
        );
        assert_eq!(
            upgrade_pinimg_to_originals("https://i.pinimg.com/avatars/user.jpg"),
            None
        );
    }

    #[test]
    fn pinterest_html_prefers_target_pin_over_related_pins() {
        let html = r#"
        <html><head>
        <meta property="og:title" content="Fallback Title">
        <script id="__PWS_INITIAL_PROPS__" type="application/json">
        {
          "initialReduxState": {
            "pins": {
              "999999": {
                "id": "999999",
                "grid_title": "Unrelated Pin",
                "images": { "orig": { "url": "https://i.pinimg.com/originals/00/11/22/related.jpg" } }
              },
              "123456": {
                "id": "123456",
                "grid_title": "Minimalist Desk",
                "images": { "orig": { "url": "https://i.pinimg.com/originals/aa/bb/cc/target.png" } }
              }
            }
          }
        }
        </script>
        </head></html>
        "#;

        let parsed = parse_pinterest_pin_html(html, "https://id.pinterest.com/pin/123456/")
            .expect("should extract target pin");
        assert_eq!(parsed.pin_id, "123456");
        assert_eq!(parsed.canonical_url, "https://www.pinterest.com/pin/123456/");
        assert_eq!(parsed.title.as_deref(), Some("Minimalist Desk"));
        assert_eq!(parsed.items.len(), 1);
        assert_eq!(
            parsed.items[0].url,
            "https://i.pinimg.com/originals/aa/bb/cc/target.png"
        );
        assert_eq!(parsed.items[0].ext, "png");
        assert!(!parsed.items[0].is_video);
    }

    #[test]
    fn pinterest_html_extracts_video_and_story_pins() {
        let video_html = r#"
        <html><head>
        <script data-relay-response="true" type="application/json">
        {
          "response": {
            "data": {
              "v3GetPinQuery": {
                "data": {
                  "entityId": "777888",
                  "title": "Motion Reel",
                  "videos": {
                    "video_list": {
                      "V_HLSV4": { "url": "https://v1.pinimg.com/videos/iht/hls/a/b/c.m3u8" },
                      "V_720P": { "url": "https://v1.pinimg.com/videos/mc/720p/aa/bb/clip.mp4" }
                    }
                  }
                }
              }
            }
          }
        }
        </script>
        </head></html>
        "#;

        let video = parse_pinterest_pin_html(video_html, "https://www.pinterest.com/pin/777888/")
            .expect("should extract video pin");
        assert_eq!(video.items.len(), 1);
        assert!(video.items[0].is_video);
        assert_eq!(video.items[0].ext, "mp4");
        assert_eq!(
            video.items[0].url,
            "https://v1.pinimg.com/videos/mc/720p/aa/bb/clip.mp4"
        );

        let story_html = r#"
        <html><head>
        <script data-relay-response="true" type="application/json">
        {
          "pin": {
            "id": "555666",
            "title": "Recipe Steps",
            "story_pin_data": {
              "pages": [
                {
                  "blocks": [
                    { "video": { "video_list": { "V_720P": { "url": "https://v1.pinimg.com/videos/mc/720p/1/2/step1.mp4" } } } }
                  ]
                },
                {
                  "blocks": [
                    { "image": { "images": { "originals": { "url": "https://i.pinimg.com/originals/1/2/step2.jpg" } } } }
                  ]
                }
              ]
            }
          }
        }
        </script>
        </head></html>
        "#;

        let story = parse_pinterest_pin_html(story_html, "https://www.pinterest.com/pin/555666/")
            .expect("should extract story pin");
        assert_eq!(story.items.len(), 2);
        assert!(story.items[0].is_video);
        assert!(!story.items[1].is_video);
        assert_eq!(story.items[1].ext, "jpg");
    }

    #[test]
    fn pinterest_html_extracts_json_ld_and_og_image_fallback() {
        let ld_html = r#"
        <html><head>
        <script type="application/ld+json">
        {
          "@type": "VideoObject",
          "name": "Sunset Timelapse",
          "contentUrl": "https://v1.pinimg.com/videos/mc/720p/x/y/sunset.mp4"
        }
        </script>
        </head></html>
        "#;
        let ld = parse_pinterest_pin_html(ld_html, "https://www.pinterest.com/pin/333222/")
            .expect("should parse JSON-LD video");
        assert_eq!(ld.title.as_deref(), Some("Sunset Timelapse"));
        assert!(ld.items[0].is_video);

        let og_html = r#"
        <html><head>
        <meta content="Cozy Studio" property="og:title">
        <meta content="https://i.pinimg.com/736x/aa/bb/cc/photo.jpg" property="og:image">
        </head></html>
        "#;
        let og = parse_pinterest_pin_html(og_html, "https://www.pinterest.com/pin/444111/")
            .expect("should parse og:image fallback");
        assert_eq!(og.title.as_deref(), Some("Cozy Studio"));
        assert_eq!(
            og.items[0].url,
            "https://i.pinimg.com/originals/aa/bb/cc/photo.jpg"
        );
        assert_eq!(
            og.items[0].fallback_url.as_deref(),
            Some("https://i.pinimg.com/736x/aa/bb/cc/photo.jpg")
        );
    }

    #[test]
    fn pinterest_video_object_hls_overrides_social_media_posting_poster() {
        let html = r#"
        <html><head>
        <meta property="og:type" content="pinterestapp:pin">
        <meta property="og:image" content="https://i.pinimg.com/736x/42/10/10/421010b9a29ab997497498cdd94ae65f.jpg">
        <script type="application/ld+json">
        {
          "@type": "SocialMediaPosting",
          "headline": "Club Videos Nightclub",
          "image": "https://i.pinimg.com/originals/42/10/10/421010b9a29ab997497498cdd94ae65f.jpg"
        }
        </script>
        <script type="application/ld+json">
        {
          "@type": "VideoObject",
          "name": "Video femme",
          "contentUrl": "https://v1.pinimg.com/videos/iht/hls/e4/a9/6d/e4a96d8b691127ed8b942bafc043955b.m3u8"
        }
        </script>
        </head></html>
        "#;

        let parsed = parse_pinterest_pin_html(
            html,
            "https://id.pinterest.com/pin/979251512745126584/",
        )
        .expect("should parse HLS VideoObject over SocialMediaPosting poster");
        assert_eq!(parsed.pin_id, "979251512745126584");
        assert_eq!(parsed.title.as_deref(), Some("Club Videos Nightclub"));
        assert_eq!(parsed.items.len(), 1);
        assert!(parsed.items[0].is_video);
        assert_eq!(parsed.items[0].ext, "m3u8");
        assert_eq!(
            parsed.items[0].url,
            "https://v1.pinimg.com/videos/iht/hls/e4/a9/6d/e4a96d8b691127ed8b942bafc043955b.m3u8"
        );
    }
}
