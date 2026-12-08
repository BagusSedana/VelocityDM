use crate::error::CoreError;
use crate::packs::ytdlp_pack::sanitize_media_title;
use crate::platform::find_binary;
use crate::transport::DEFAULT_USER_AGENT;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use url::Url;
use uuid::Uuid;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const IG_APP_ID: &str = "936619743392459";
const MAX_PROFILE_ITEMS: usize = 36;
const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstagramTarget {
    Profile { username: String, url: String },
    Post { shortcode: String, url: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstagramGridSlide {
    pub index: usize,
    pub media_url: String,
    pub thumbnail_url: String,
    pub thumbnail_data_url: Option<String>,
    pub ext: String,
    pub is_video: bool,
    pub suggested_filename: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstagramGridItem {
    pub id: String,
    pub shortcode: String,
    pub post_url: String,
    pub download_url: String,
    pub thumbnail_url: String,
    pub thumbnail_data_url: Option<String>,
    pub kind: String,
    pub slide_count: usize,
    pub caption: String,
    pub suggested_filename: String,
    pub slides: Vec<InstagramGridSlide>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstagramGridResponse {
    pub mode: String,
    pub username: String,
    pub source_url: String,
    pub total_items: usize,
    pub notice: Option<String>,
    pub items: Vec<InstagramGridItem>,
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn is_valid_ig_username(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 30
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && !matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "p" | "reel" | "reels" | "tv" | "stories" | "explore" | "accounts" | "direct" | "about"
        )
}

pub fn parse_instagram_target(raw: &str) -> Result<InstagramTarget, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::Other(
            "Enter an Instagram profile URL, @username, or carousel/post URL.".to_string(),
        ));
    }

    if let Some(stripped) = trimmed.strip_prefix('@') {
        let user = stripped.trim_matches('/');
        if is_valid_ig_username(user) {
            return Ok(InstagramTarget::Profile {
                username: user.to_string(),
                url: format!("https://www.instagram.com/{user}/"),
            });
        }
    }

    if !trimmed.contains("://") && !trimmed.contains('/') && is_valid_ig_username(trimmed) {
        return Ok(InstagramTarget::Profile {
            username: trimmed.to_string(),
            url: format!("https://www.instagram.com/{trimmed}/"),
        });
    }

    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };

    let parsed = Url::parse(&normalized)
        .map_err(|e| CoreError::Other(format!("Invalid Instagram URL: {e}")))?;
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .unwrap_or_default();
    if host != "instagram.com" && !host.ends_with(".instagram.com") {
        return Err(CoreError::Other(
            "URL must be an Instagram profile or post/carousel link (instagram.com).".to_string(),
        ));
    }

    let segs: Vec<&str> = parsed
        .path_segments()
        .map(|it| it.filter(|s| !s.trim().is_empty()).collect())
        .unwrap_or_default();

    if segs.is_empty() {
        return Err(CoreError::Other(
            "Paste a specific Instagram @username, profile URL, or /p/ carousel URL.".to_string(),
        ));
    }

    for i in 0..segs.len() {
        if matches!(
            segs[i].to_ascii_lowercase().as_str(),
            "p" | "reel" | "reels" | "tv"
        ) {
            if let Some(code) = segs.get(i + 1) {
                let clean_code = code.trim();
                if !clean_code.is_empty() {
                    let kind_seg = if segs[i].eq_ignore_ascii_case("reel")
                        || segs[i].eq_ignore_ascii_case("reels")
                    {
                        "reel"
                    } else {
                        "p"
                    };
                    return Ok(InstagramTarget::Post {
                        shortcode: clean_code.to_string(),
                        url: format!("https://www.instagram.com/{kind_seg}/{clean_code}/"),
                    });
                }
            }
        }
    }

    let first = segs[0];
    if is_valid_ig_username(first) {
        return Ok(InstagramTarget::Profile {
            username: first.to_string(),
            url: format!("https://www.instagram.com/{first}/"),
        });
    }

    Err(CoreError::Other(
        "Could not recognize an Instagram profile or post/carousel in that URL.".to_string(),
    ))
}

fn sanitize_browser_name(raw: Option<&str>) -> Option<&'static str> {
    let lower = raw?.trim().to_ascii_lowercase();
    match lower.as_str() {
        "chrome" => Some("chrome"),
        "safari" => Some("safari"),
        "edge" => Some("edge"),
        "brave" => Some("brave"),
        "firefox" => Some("firefox"),
        "chromium" => Some("chromium"),
        "opera" => Some("opera"),
        "vivaldi" => Some("vivaldi"),
        _ => None,
    }
}

fn extract_node_thumb(node: &Value) -> Option<String> {
    let direct = node
        .get("thumbnail_src")
        .or_else(|| node.get("display_url"))
        .or_else(|| node.get("display_uri"))
        .or_else(|| node.get("thumbnail"))
        .and_then(|v| v.as_str())
        .filter(|s| s.starts_with("http"));
    if let Some(u) = direct {
        return Some(u.to_string());
    }
    if let Some(cands) = node
        .pointer("/image_versions2/candidates")
        .and_then(|v| v.as_array())
    {
        if let Some(u) = cands
            .first()
            .and_then(|c| c.get("url"))
            .and_then(|u| u.as_str())
            .filter(|s| s.starts_with("http"))
        {
            return Some(u.to_string());
        }
    }
    None
}

fn extract_node_video(node: &Value) -> Option<String> {
    if let Some(vvs) = node.get("video_versions").and_then(|v| v.as_array()) {
        if let Some(u) = vvs
            .first()
            .and_then(|v| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|s| s.starts_with("http"))
        {
            return Some(u.to_string());
        }
    }
    node.get("video_url")
        .and_then(|u| u.as_str())
        .filter(|s| s.starts_with("http"))
        .map(str::to_string)
}

fn extract_node_caption(node: &Value) -> String {
    let raw = node
        .pointer("/edge_media_to_caption/edges/0/node/text")
        .or_else(|| node.pointer("/caption/text"))
        .or_else(|| node.get("accessibility_caption"))
        .or_else(|| node.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let one_line: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(120).collect()
}

fn extract_slide_from_node(
    node: &Value,
    username: &str,
    shortcode: &str,
    idx: usize,
) -> Option<InstagramGridSlide> {
    let video = extract_node_video(node);
    let thumb = extract_node_thumb(node);
    let is_video = video.is_some()
        || node
            .get("is_video")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        || node.get("media_type").and_then(|v| v.as_u64()) == Some(2);

    let (media_url, ext) = if let Some(v) = video {
        (v, "mp4")
    } else if let Some(ref t) = thumb {
        (t.clone(), "jpg")
    } else {
        return None;
    };

    let thumbnail_url = thumb.unwrap_or_else(|| media_url.clone());
    let suggested_filename =
        sanitize_media_title(&format!("{username}_{shortcode}_{:02}", idx + 1), ext);

    Some(InstagramGridSlide {
        index: idx + 1,
        media_url,
        thumbnail_url,
        thumbnail_data_url: None,
        ext: ext.to_string(),
        is_video,
        suggested_filename,
    })
}

fn parse_profile_node(node: &Value, default_username: &str) -> Option<InstagramGridItem> {
    let shortcode = node
        .get("shortcode")
        .or_else(|| node.get("code"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())?
        .to_string();

    let id = node
        .get("id")
        .or_else(|| node.get("pk"))
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .unwrap_or_else(|| shortcode.clone());

    let username = node
        .pointer("/owner/username")
        .or_else(|| node.pointer("/user/username"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_username);

    let typename = node
        .get("__typename")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let media_type = node.get("media_type").and_then(|v| v.as_u64());

    let mut slides = Vec::new();
    if let Some(children) = node
        .pointer("/edge_sidecar_to_children/edges")
        .and_then(|v| v.as_array())
    {
        for (idx, edge) in children.iter().enumerate() {
            if let Some(child) = edge.get("node") {
                if let Some(slide) = extract_slide_from_node(child, username, &shortcode, idx) {
                    slides.push(slide);
                }
            }
        }
    } else if let Some(carousel) = node.get("carousel_media").and_then(|v| v.as_array()) {
        for (idx, child) in carousel.iter().enumerate() {
            if let Some(slide) = extract_slide_from_node(child, username, &shortcode, idx) {
                slides.push(slide);
            }
        }
    }

    let is_carousel =
        typename == "GraphSidecar" || media_type == Some(8) || slides.len() > 1;
    let is_video = !is_carousel
        && (typename == "GraphVideo"
            || media_type == Some(2)
            || node
                .get("is_video")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            || extract_node_video(node).is_some());

    let kind = if is_carousel {
        "carousel"
    } else if is_video {
        "video"
    } else {
        "photo"
    };

    let slide_count = if !slides.is_empty() {
        slides.len()
    } else if let Some(c) = node.get("carousel_media_count").and_then(|v| v.as_u64()) {
        c as usize
    } else {
        1
    };

    let thumbnail_url = extract_node_thumb(node)
        .or_else(|| slides.first().map(|s| s.thumbnail_url.clone()))
        .unwrap_or_default();

    let post_url = format!("https://www.instagram.com/p/{shortcode}/");
    let ext = if is_video { "mp4" } else { "jpg" };
    let suggested_filename = sanitize_media_title(&format!("{username}_{shortcode}"), ext);
    let caption = extract_node_caption(node);

    Some(InstagramGridItem {
        id,
        shortcode,
        post_url: post_url.clone(),
        download_url: post_url,
        thumbnail_url,
        thumbnail_data_url: None,
        kind: kind.to_string(),
        slide_count,
        caption,
        suggested_filename,
        slides,
    })
}

pub fn parse_instagram_profile_json(json: &Value, default_username: &str) -> Vec<InstagramGridItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    let edge_lists = [
        json.pointer("/data/user/edge_owner_to_timeline_media/edges"),
        json.pointer("/graphql/user/edge_owner_to_timeline_media/edges"),
        json.pointer("/data/xdt_api__v1__feed__user_timeline_graphql_connection/edges"),
        json.pointer("/data/user/edge_felix_video_timeline/edges"),
    ];

    for maybe_edges in edge_lists {
        if let Some(edges) = maybe_edges.and_then(|v| v.as_array()) {
            for edge in edges {
                let node = edge.get("node").unwrap_or(edge);
                if let Some(item) = parse_profile_node(node, default_username) {
                    if seen.insert(item.shortcode.clone()) {
                        items.push(item);
                        if items.len() >= MAX_PROFILE_ITEMS {
                            return items;
                        }
                    }
                }
            }
        }
    }

    if items.is_empty() {
        if let Some(arr) = json.get("items").and_then(|v| v.as_array()) {
            for node in arr {
                if let Some(item) = parse_profile_node(node, default_username) {
                    if seen.insert(item.shortcode.clone()) {
                        items.push(item);
                        if items.len() >= MAX_PROFILE_ITEMS {
                            return items;
                        }
                    }
                }
            }
        }
    }

    items
}

pub fn parse_instagram_post_grid_json(json: &Value) -> Option<InstagramGridResponse> {
    let media = json
        .pointer("/data/xig_polaris_media")
        .or_else(|| json.pointer("/graphql/shortcode_media"))
        .or_else(|| json.pointer("/data/xdt_shortcode_media"))
        .or_else(|| json.pointer("/items/0"))?;

    let inner = media
        .get("if_not_gated_logged_out")
        .filter(|v| v.is_object())
        .unwrap_or(media);

    let shortcode = inner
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

    let post_caption = extract_node_caption(inner);
    let post_url = format!("https://www.instagram.com/p/{shortcode}/");

    let mut raw_slides = Vec::new();
    if let Some(carousel) = inner.get("carousel_media").and_then(|v| v.as_array()) {
        for (idx, slide) in carousel.iter().enumerate() {
            if let Some(s) = extract_slide_from_node(slide, &username, &shortcode, idx) {
                raw_slides.push(s);
            }
        }
    } else if let Some(edges) = inner
        .pointer("/edge_sidecar_to_children/edges")
        .and_then(|v| v.as_array())
    {
        for (idx, edge) in edges.iter().enumerate() {
            if let Some(node) = edge.get("node") {
                if let Some(s) = extract_slide_from_node(node, &username, &shortcode, idx) {
                    raw_slides.push(s);
                }
            }
        }
    } else if let Some(single) = extract_slide_from_node(inner, &username, &shortcode, 0) {
        raw_slides.push(single);
    }

    if raw_slides.is_empty() {
        return None;
    }

    let mode = if raw_slides.len() > 1 {
        "carousel"
    } else {
        "post"
    };

    let items: Vec<InstagramGridItem> = raw_slides
        .iter()
        .map(|s| InstagramGridItem {
            id: format!("{shortcode}_slide_{:02}", s.index),
            shortcode: shortcode.clone(),
            post_url: post_url.clone(),
            download_url: s.media_url.clone(),
            thumbnail_url: s.thumbnail_url.clone(),
            thumbnail_data_url: None,
            kind: if s.is_video {
                "video".to_string()
            } else {
                "photo".to_string()
            },
            slide_count: 1,
            caption: if post_caption.is_empty() {
                format!("Slide {}", s.index)
            } else {
                format!("Slide {} — {}", s.index, post_caption)
            },
            suggested_filename: s.suggested_filename.clone(),
            slides: vec![s.clone()],
        })
        .collect();

    let total_items = items.len();
    Some(InstagramGridResponse {
        mode: mode.to_string(),
        username,
        source_url: post_url,
        total_items,
        notice: None,
        items,
    })
}

fn find_profile_items_in_html(html: &str, username: &str) -> Vec<InstagramGridItem> {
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
        if !open_tag.contains("application/json") {
            continue;
        }
        let body = html[content_start..content_end].trim();
        if !body.starts_with('{') {
            continue;
        }
        if !body.contains("edge_owner_to_timeline_media")
            && !body.contains("xdt_api__v1__feed__user_timeline_graphql_connection")
        {
            continue;
        }
        if let Ok(json) = serde_json::from_str::<Value>(body) {
            let found = parse_instagram_profile_json(&json, username);
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
}

fn parse_flat_playlist_ndjson(stdout: &str, default_username: &str) -> Vec<InstagramGridItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let url = v
            .get("webpage_url")
            .or_else(|| v.get("url"))
            .and_then(|u| u.as_str())
            .filter(|s| s.starts_with("http"))
            .map(str::to_string);
        let Some(post_url) = url else {
            continue;
        };
        let shortcode = v
            .get("id")
            .and_then(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("post_{}", items.len() + 1));
        if !seen.insert(shortcode.clone()) {
            continue;
        }
        let thumbnail_url = v
            .get("thumbnail")
            .and_then(|s| s.as_str())
            .or_else(|| {
                v.get("thumbnails")
                    .and_then(|a| a.as_array())
                    .and_then(|a| a.last())
                    .and_then(|t| t.get("url"))
                    .and_then(|s| s.as_str())
            })
            .unwrap_or("")
            .to_string();
        let caption = v
            .get("title")
            .or_else(|| v.get("description"))
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .chars()
            .take(120)
            .collect::<String>();
        let is_video = v.get("duration").and_then(|d| d.as_f64()).is_some()
            || post_url.contains("/reel/");
        let kind = if is_video { "video" } else { "photo" };
        let ext = if is_video { "mp4" } else { "jpg" };

        items.push(InstagramGridItem {
            id: shortcode.clone(),
            shortcode: shortcode.clone(),
            post_url: post_url.clone(),
            download_url: post_url,
            thumbnail_url,
            thumbnail_data_url: None,
            kind: kind.to_string(),
            slide_count: 1,
            caption,
            suggested_filename: sanitize_media_title(
                &format!("{default_username}_{shortcode}"),
                ext,
            ),
            slides: vec![],
        });
        if items.len() >= MAX_PROFILE_ITEMS {
            break;
        }
    }

    items
}

async fn fetch_thumbnail_data_url(client: &reqwest::Client, url: &str) -> Option<String> {
    if !url.starts_with("http") {
        return None;
    }
    let resp = client
        .get(url)
        .header("Referer", "https://www.instagram.com/")
        .header("Accept", "image/webp,image/jpeg,image/png,*/*;q=0.8")
        .header("Accept-Encoding", "identity")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|ct| ct.split(';').next())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|m| m.starts_with("image/"))
        .unwrap_or_else(|| "image/jpeg".to_string());
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

async fn hydrate_thumbnails(items: &mut [InstagramGridItem]) {
    let Ok(client) = reqwest::Client::builder()
        .user_agent(DEFAULT_USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return;
    };

    let jobs: Vec<(usize, String)> = items
        .iter()
        .enumerate()
        .filter(|(_, it)| !it.thumbnail_url.is_empty())
        .map(|(i, it)| (i, it.thumbnail_url.clone()))
        .collect();

    let results: Vec<(usize, Option<String>)> = stream::iter(jobs)
        .map(|(idx, url)| {
            let c = client.clone();
            async move { (idx, fetch_thumbnail_data_url(&c, &url).await) }
        })
        .buffer_unordered(8)
        .collect()
        .await;

    for (idx, data_url) in results {
        if let Some(item) = items.get_mut(idx) {
            item.thumbnail_data_url = data_url;
        }
    }
}

fn append_cookie_args(
    cmd: &mut Command,
    browser_cookies: Option<&str>,
    cookie_header: Option<&str>,
) {
    if let Some(browser) = sanitize_browser_name(browser_cookies) {
        cmd.args(["--cookies-from-browser", browser]);
    }
    if let Some(raw_cookie) = cookie_header {
        let clean = raw_cookie.trim();
        if !clean.is_empty() && !clean.contains(['\r', '\n']) {
            cmd.arg("--add-header").arg(format!("Cookie:{clean}"));
        }
    }
}

async fn inspect_post_grid(
    app_data_dir: Option<&Path>,
    shortcode: &str,
    url: &str,
    browser_cookies: Option<&str>,
    cookie_header: Option<&str>,
) -> Result<InstagramGridResponse, CoreError> {
    let bin = find_binary("yt-dlp", app_data_dir).ok_or_else(|| {
        CoreError::Other(
            "yt-dlp is not installed yet. Open Options -> Media & mirrors and click 'Install yt-dlp + ffmpeg'."
                .to_string(),
        )
    })?;

    let scratch_dir =
        std::env::temp_dir().join(format!("vdm_ig_grid_{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&scratch_dir)?;
    let _guard = TempDirGuard(scratch_dir.clone());

    let mut cmd = Command::new(&bin);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.current_dir(&scratch_dir);
    cmd.args(["--write-pages", "--simulate", "--no-warnings"]);
    append_cookie_args(&mut cmd, browser_cookies, cookie_header);
    cmd.arg("--")
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let out = tokio::time::timeout(Duration::from_secs(35), cmd.output())
        .await
        .map_err(|_| CoreError::Other("Timed out inspecting Instagram post.".to_string()))??;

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
                    if let Some(mut resp) = parse_instagram_post_grid_json(&json) {
                        hydrate_thumbnails(&mut resp.items).await;
                        return Ok(resp);
                    }
                }
            }
        }
    }

    let mut cmd2 = Command::new(&bin);
    #[cfg(windows)]
    cmd2.creation_flags(CREATE_NO_WINDOW);
    cmd2.args(["--dump-single-json", "--no-warnings"]);
    append_cookie_args(&mut cmd2, browser_cookies, cookie_header);
    cmd2.arg("--")
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Ok(Ok(out2)) = tokio::time::timeout(Duration::from_secs(30), cmd2.output()).await {
        if out2.status.success() {
            if let Ok(json) = serde_json::from_slice::<Value>(&out2.stdout) {
                let username = json
                    .get("uploader_id")
                    .or_else(|| json.get("channel"))
                    .or_else(|| json.get("uploader"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("instagram")
                    .to_string();
                let mut items = Vec::new();
                if let Some(entries) = json.get("entries").and_then(|v| v.as_array()) {
                    for (idx, entry) in entries.iter().enumerate() {
                        let dl_url = entry
                            .get("url")
                            .or_else(|| entry.get("webpage_url"))
                            .and_then(|v| v.as_str())
                            .unwrap_or(url)
                            .to_string();
                        let thumb = entry
                            .get("thumbnail")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let ext = entry.get("ext").and_then(|v| v.as_str()).unwrap_or("mp4");
                        let is_vid =
                            ext == "mp4" || ext == "webm" || entry.get("duration").is_some();
                        items.push(InstagramGridItem {
                            id: format!("{shortcode}_slide_{:02}", idx + 1),
                            shortcode: shortcode.to_string(),
                            post_url: url.to_string(),
                            download_url: dl_url,
                            thumbnail_url: thumb,
                            thumbnail_data_url: None,
                            kind: if is_vid { "video" } else { "photo" }.to_string(),
                            slide_count: 1,
                            caption: format!("Slide {}", idx + 1),
                            suggested_filename: sanitize_media_title(
                                &format!("{username}_{shortcode}_{:02}", idx + 1),
                                ext,
                            ),
                            slides: vec![],
                        });
                    }
                } else {
                    let thumb = json
                        .get("thumbnail")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let ext = json.get("ext").and_then(|v| v.as_str()).unwrap_or("mp4");
                    let title = json
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Instagram post")
                        .chars()
                        .take(120)
                        .collect();
                    items.push(InstagramGridItem {
                        id: shortcode.to_string(),
                        shortcode: shortcode.to_string(),
                        post_url: url.to_string(),
                        download_url: url.to_string(),
                        thumbnail_url: thumb,
                        thumbnail_data_url: None,
                        kind: "video".to_string(),
                        slide_count: 1,
                        caption: title,
                        suggested_filename: sanitize_media_title(
                            &format!("{username}_{shortcode}"),
                            ext,
                        ),
                        slides: vec![],
                    });
                }
                if !items.is_empty() {
                    hydrate_thumbnails(&mut items).await;
                    let total_items = items.len();
                    return Ok(InstagramGridResponse {
                        mode: if total_items > 1 { "carousel" } else { "post" }.to_string(),
                        username,
                        source_url: url.to_string(),
                        total_items,
                        notice: None,
                        items,
                    });
                }
            }
        }
    }

    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(CoreError::Other(format!(
        "Could not extract slides for Instagram post {shortcode}. Try selecting your logged-in browser (Chrome/Safari/Edge/Brave) in the Browser session menu. {}",
        stderr.lines().next().unwrap_or("")
    )))
}

async fn inspect_profile_grid(
    app_data_dir: Option<&Path>,
    username: &str,
    url: &str,
    browser_cookies: Option<&str>,
    cookie_header: Option<&str>,
) -> Result<InstagramGridResponse, CoreError> {
    let client = reqwest::Client::builder()
        .user_agent(DEFAULT_USER_AGENT)
        .redirect(reqwest::redirect::Policy::limited(8))
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| CoreError::Http(e.to_string()))?;

    let api_url =
        format!("https://www.instagram.com/api/v1/users/web_profile_info/?username={username}");
    let mut req1 = client
        .get(&api_url)
        .header("x-ig-app-id", IG_APP_ID)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("Referer", url)
        .header("Accept", "*/*")
        .header("Accept-Encoding", "identity");
    if let Some(c) = cookie_header.map(str::trim).filter(|s| !s.is_empty()) {
        req1 = req1.header("Cookie", c);
    }

    if let Ok(resp) = req1.send().await {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                if let Ok(json) = serde_json::from_str::<Value>(&text) {
                    let mut items = parse_instagram_profile_json(&json, username);
                    if !items.is_empty() {
                        hydrate_thumbnails(&mut items).await;
                        let total_items = items.len();
                        return Ok(InstagramGridResponse {
                            mode: "profile".to_string(),
                            username: username.to_string(),
                            source_url: url.to_string(),
                            total_items,
                            notice: None,
                            items,
                        });
                    }
                }
            }
        }
    }

    let mut req2 = client
        .get(url)
        .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Accept-Encoding", "identity");
    if let Some(c) = cookie_header.map(str::trim).filter(|s| !s.is_empty()) {
        req2 = req2.header("Cookie", c);
    }

    if let Ok(resp) = req2.send().await {
        if resp.status().is_success() {
            if let Ok(html) = resp.text().await {
                let mut items = find_profile_items_in_html(&html, username);
                if !items.is_empty() {
                    hydrate_thumbnails(&mut items).await;
                    let total_items = items.len();
                    return Ok(InstagramGridResponse {
                        mode: "profile".to_string(),
                        username: username.to_string(),
                        source_url: url.to_string(),
                        total_items,
                        notice: None,
                        items,
                    });
                }
            }
        }
    }

    if let Some(bin) = find_binary("yt-dlp", app_data_dir) {
        let mut cmd = Command::new(&bin);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.args([
            "--flat-playlist",
            "--playlist-end",
            &MAX_PROFILE_ITEMS.to_string(),
            "--dump-json",
            "--no-warnings",
        ]);
        append_cookie_args(&mut cmd, browser_cookies, cookie_header);
        cmd.arg("--")
            .arg(url)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        if let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(40), cmd.output()).await {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let mut items = parse_flat_playlist_ndjson(&stdout, username);
            if !items.is_empty() {
                hydrate_thumbnails(&mut items).await;
                let total_items = items.len();
                return Ok(InstagramGridResponse {
                    mode: "profile".to_string(),
                    username: username.to_string(),
                    source_url: url.to_string(),
                    total_items,
                    notice: Some(
                        "Loaded via yt-dlp. Click any post to select or open a carousel to pick individual slides."
                            .to_string(),
                    ),
                    items,
                });
            }
        }
    }

    Err(CoreError::Other(format!(
        "Instagram blocked anonymous grid loading for @{username} (login wall or rate limit). Select your logged-in browser (Chrome, Safari, Brave, Edge, or Firefox) in the 'Browser session' dropdown above and click Load grid again."
    )))
}

pub async fn inspect_instagram_grid(
    app_data_dir: Option<&Path>,
    raw_input: &str,
    browser_cookies: Option<&str>,
    cookie_header: Option<&str>,
) -> Result<InstagramGridResponse, CoreError> {
    match parse_instagram_target(raw_input)? {
        InstagramTarget::Profile { username, url } => {
            inspect_profile_grid(app_data_dir, &username, &url, browser_cookies, cookie_header)
                .await
        }
        InstagramTarget::Post { shortcode, url } => {
            inspect_post_grid(app_data_dir, &shortcode, &url, browser_cookies, cookie_header).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_encoding_matches_rfc4648() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"M"), "TQ==");
        assert_eq!(encode_base64(b"Ma"), "TWE=");
        assert_eq!(encode_base64(b"Man"), "TWFu");
        assert_eq!(encode_base64(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[test]
    fn parses_instagram_profile_and_post_targets() {
        assert_eq!(
            parse_instagram_target("@natgeo").unwrap(),
            InstagramTarget::Profile {
                username: "natgeo".to_string(),
                url: "https://www.instagram.com/natgeo/".to_string(),
            }
        );
        assert_eq!(
            parse_instagram_target("https://www.instagram.com/pukat.denpasar/?hl=en").unwrap(),
            InstagramTarget::Profile {
                username: "pukat.denpasar".to_string(),
                url: "https://www.instagram.com/pukat.denpasar/".to_string(),
            }
        );
        assert_eq!(
            parse_instagram_target("https://www.instagram.com/p/C9xAbCdEfGh/?img_index=1")
                .unwrap(),
            InstagramTarget::Post {
                shortcode: "C9xAbCdEfGh".to_string(),
                url: "https://www.instagram.com/p/C9xAbCdEfGh/".to_string(),
            }
        );
        assert_eq!(
            parse_instagram_target("https://www.instagram.com/user123/reel/DR123456/").unwrap(),
            InstagramTarget::Post {
                shortcode: "DR123456".to_string(),
                url: "https://www.instagram.com/reel/DR123456/".to_string(),
            }
        );
        assert!(parse_instagram_target("https://example.com/foo").is_err());
    }

    #[test]
    fn parses_profile_timeline_json_with_carousels_and_videos() {
        let json: Value = serde_json::json!({
            "data": {
                "user": {
                    "edge_owner_to_timeline_media": {
                        "edges": [
                            {
                                "node": {
                                    "id": "1001",
                                    "shortcode": "CAROUSEL1",
                                    "__typename": "GraphSidecar",
                                    "owner": { "username": "studio_bali" },
                                    "thumbnail_src": "https://scontent.cdninstagram.com/thumb1.jpg",
                                    "edge_media_to_caption": {
                                        "edges": [{ "node": { "text": "Carousel post caption" } }]
                                    },
                                    "edge_sidecar_to_children": {
                                        "edges": [
                                            { "node": { "display_url": "https://scontent.cdninstagram.com/s1.jpg", "is_video": false } },
                                            { "node": { "display_url": "https://scontent.cdninstagram.com/s2.jpg", "video_url": "https://scontent.cdninstagram.com/s2.mp4", "is_video": true } }
                                        ]
                                    }
                                }
                            },
                            {
                                "node": {
                                    "id": "1002",
                                    "shortcode": "REEL2",
                                    "__typename": "GraphVideo",
                                    "is_video": true,
                                    "owner": { "username": "studio_bali" },
                                    "thumbnail_src": "https://scontent.cdninstagram.com/thumb2.jpg"
                                }
                            }
                        ]
                    }
                }
            }
        });

        let items = parse_instagram_profile_json(&json, "studio_bali");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].kind, "carousel");
        assert_eq!(items[0].slide_count, 2);
        assert_eq!(items[0].slides.len(), 2);
        assert!(!items[0].slides[0].is_video);
        assert!(items[0].slides[1].is_video);
        assert_eq!(items[0].slides[1].ext, "mp4");
        assert_eq!(
            items[0].slides[1].thumbnail_url,
            "https://scontent.cdninstagram.com/s2.jpg"
        );
        assert_eq!(items[1].kind, "video");
        assert_eq!(items[1].post_url, "https://www.instagram.com/p/REEL2/");
    }

    #[test]
    fn parses_carousel_post_graphql_into_slide_grid() {
        let json: Value = serde_json::json!({
            "data": {
                "xig_polaris_media": {
                    "code": "ABC123",
                    "user": { "username": "creator" },
                    "carousel_media": [
                        {
                            "image_versions2": {
                                "candidates": [{ "url": "https://scontent.cdninstagram.com/slide1.jpg" }]
                            }
                        },
                        {
                            "image_versions2": {
                                "candidates": [{ "url": "https://scontent.cdninstagram.com/slide2_cover.jpg" }]
                            },
                            "video_versions": [{ "url": "https://scontent.cdninstagram.com/slide2.mp4" }]
                        }
                    ]
                }
            }
        });

        let resp = parse_instagram_post_grid_json(&json).expect("should parse carousel");
        assert_eq!(resp.mode, "carousel");
        assert_eq!(resp.username, "creator");
        assert_eq!(resp.items.len(), 2);
        assert_eq!(resp.items[0].kind, "photo");
        assert_eq!(
            resp.items[0].download_url,
            "https://scontent.cdninstagram.com/slide1.jpg"
        );
        assert_eq!(resp.items[1].kind, "video");
        assert_eq!(
            resp.items[1].download_url,
            "https://scontent.cdninstagram.com/slide2.mp4"
        );
        assert_eq!(
            resp.items[1].thumbnail_url,
            "https://scontent.cdninstagram.com/slide2_cover.jpg"
        );
    }
}
