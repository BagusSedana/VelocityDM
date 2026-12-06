use crate::error::CoreError;
use crate::models::RemoteFile;
use crate::packs::http_pack::HttpPack;
use crate::packs::{DownloadPack, DownloadRequest, DownloadResult};
use crate::transport::HttpTransport;
use async_trait::async_trait;
use futures_util::StreamExt;
use std::collections::BTreeMap;
use std::sync::Arc;
use url::Url;

/// Handles public Google Drive share links (`drive.google.com/file/d/<ID>`, `open?id=`, `uc?id=`,
/// and `drive.usercontent.google.com/download`), resolves Google's large-file virus-scan confirmation
/// form automatically, and delegates transfer to `HttpPack` for full multi-segment speed.
pub struct GoogleDrivePack {
    transport: Arc<dyn HttpTransport>,
    http_pack: Arc<HttpPack>,
}

impl GoogleDrivePack {
    pub fn new(transport: Arc<dyn HttpTransport>, http_pack: Arc<HttpPack>) -> Self {
        Self {
            transport,
            http_pack,
        }
    }

    async fn resolve_direct_url(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<String, CoreError> {
        let Some(file_id) = extract_gdrive_file_id(url) else {
            return Ok(url.to_string());
        };
        let direct = format!(
            "https://drive.usercontent.google.com/download?id={file_id}&export=download&confirm=t"
        );

        // Quick probe: if Google serves a real file (not text/html warning interstitial), use it directly!
        if let Ok(remote) = self.transport.probe(&direct, headers).await {
            let is_html = remote
                .content_type
                .as_deref()
                .map(|ct| ct.to_ascii_lowercase().contains("text/html"))
                .unwrap_or(false);
            if !is_html {
                return Ok(remote.final_url);
            }
        }

        // Fallback: fetch small HTML confirmation page and extract confirm/uuid tokens
        if let Ok(mut resp) = self.transport.open_stream(&direct, headers, None).await {
            let mut buf = Vec::new();
            while let Some(chunk) = resp.stream.next().await {
                if let Ok(b) = chunk {
                    buf.extend_from_slice(&b);
                    if buf.len() > 256 * 1024 {
                        break;
                    }
                }
            }
            if let Ok(html) = String::from_utf8(buf) {
                if let Some(confirmed) = parse_gdrive_confirm_url(&file_id, &html) {
                    return Ok(confirmed);
                }
                let lower = html.to_ascii_lowercase();
                if lower.contains("accounts.google.com") || lower.contains("servicelogin") {
                    return Err(CoreError::PermanentHttp(403));
                }
            }
        }

        Ok(direct)
    }
}

pub fn extract_gdrive_file_id(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "drive.google.com"
        && host != "drive.usercontent.google.com"
        && host != "docs.google.com"
    {
        return None;
    }
    if host == "docs.google.com" && parsed.path() != "/uc" {
        return None;
    }

    // 1. /file/d/<ID>/view or /d/<ID>
    let segs: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    for i in 0..segs.len() {
        if segs[i] == "d" {
            if let Some(id) = segs.get(i + 1) {
                if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                    return Some((*id).to_string());
                }
            }
        }
    }

    // 2. ?id=<ID>
    for (k, v) in parsed.query_pairs() {
        if k == "id" && !v.is_empty() {
            return Some(v.into_owned());
        }
    }
    None
}

pub fn parse_gdrive_confirm_url(file_id: &str, html: &str) -> Option<String> {
    let extract_input = |name: &str| -> Option<String> {
        let needle = format!("name=\"{name}\"");
        let idx = html.find(&needle)?;
        let slice = &html[idx..html.len().min(idx + 240)];
        let val_start = slice.find("value=\"")? + 7;
        let rest = &slice[val_start..];
        let val_end = rest.find('"')?;
        Some(rest[..val_end].to_string())
    };

    let confirm = extract_input("confirm")?;
    let mut url = format!(
        "https://drive.usercontent.google.com/download?id={file_id}&export=download&confirm={confirm}"
    );
    if let Some(uuid) = extract_input("uuid") {
        url.push_str("&uuid=");
        url.push_str(&uuid);
    }
    Some(url)
}

#[async_trait]
impl DownloadPack for GoogleDrivePack {
    fn id(&self) -> &'static str {
        "gdrive"
    }

    fn priority(&self) -> u32 {
        25
    }

    fn matches(&self, url: &str) -> bool {
        extract_gdrive_file_id(url).is_some()
    }

    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let direct = self.resolve_direct_url(url, headers).await?;
        self.http_pack.probe(&direct, headers).await
    }

    async fn run_download(&self, mut req: DownloadRequest) -> Result<DownloadResult, CoreError> {
        let direct = self.resolve_direct_url(&req.url, &req.headers).await?;
        req.url = direct;
        self.http_pack.run_download(req).await
    }
}
