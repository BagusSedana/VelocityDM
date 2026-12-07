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
/// `docs.google.com/uc?id=`, and `drive.usercontent.google.com/download`), resolves Google's
/// large-file virus-scan confirmation form automatically, and delegates transfer to `HttpPack`.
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
        let direct = Url::parse_with_params(
            "https://drive.usercontent.google.com/download",
            &[("id", file_id.as_str()), ("export", "download"), ("confirm", "t")],
        )
        .map_err(|e| CoreError::InvalidUrl(e.to_string()))?
        .to_string();

        let probe_res = self.transport.probe(&direct, headers).await;
        if let Ok(remote) = probe_res {
            let is_html = remote
                .content_type
                .as_deref()
                .map(|ct| ct.to_ascii_lowercase().contains("text/html"))
                .unwrap_or(false);
            if !is_html {
                return Ok(remote.final_url);
            }
        }

        let mut resp = self.transport.open_stream(&direct, headers, None).await?;
        let mut buf = Vec::new();
        while let Some(chunk) = resp.stream.next().await {
            let b = chunk?;
            buf.extend_from_slice(&b);
            if buf.len() > 256 * 1024 {
                break;
            }
        }
        if let Ok(html) = String::from_utf8(buf) {
            if let Some(confirmed) = parse_gdrive_confirm_url(&file_id, &html) {
                return Ok(confirmed);
            }
            let lower = html.to_ascii_lowercase();
            if lower.contains("accounts.google.com") || lower.contains("servicelogin") {
                return Err(CoreError::Other(
                    "Google Drive link requires sign-in. Set sharing to 'Anyone with the link' first."
                        .to_string(),
                ));
            }
        }

        Ok(direct)
    }
}

fn is_valid_gdrive_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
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

    let segs: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    for i in 0..segs.len() {
        if segs[i] == "d" {
            if let Some(id) = segs.get(i + 1) {
                if is_valid_gdrive_id(id) {
                    return Some((*id).to_string());
                }
            }
        }
    }

    for (k, v) in parsed.query_pairs() {
        if k == "id" && is_valid_gdrive_id(&v) {
            return Some(v.into_owned());
        }
    }
    None
}

pub fn parse_gdrive_confirm_url(file_id: &str, html: &str) -> Option<String> {
    let extract_input = |name: &str| -> Option<String> {
        for needle in [format!("name=\"{name}\""), format!("name='{name}'")] {
            if let Some(idx) = html.find(&needle) {
                // Strictly stay inside the enclosing <input ...> element
                let tag_start = html[..idx].rfind('<').unwrap_or(0);
                let tag_end = html[idx..].find('>').map(|e| idx + e).unwrap_or(html.len());
                let slice = &html[tag_start..tag_end];
                for (prefix, quote) in [("value=\"", '"'), ("value='", '\'')] {
                    if let Some(vpos) = slice.find(prefix) {
                        let rest = &slice[vpos + prefix.len()..];
                        if let Some(vend) = rest.find(quote) {
                            return Some(rest[..vend].to_string());
                        }
                    }
                }
            }
        }
        None
    };

    let confirm = extract_input("confirm")?;
    let uuid = extract_input("uuid");
    let mut params: Vec<(&str, &str)> = vec![
        ("id", file_id),
        ("export", "download"),
        ("confirm", confirm.as_str()),
    ];
    if let Some(ref u) = uuid {
        params.push(("uuid", u.as_str()));
    }
    Url::parse_with_params("https://drive.usercontent.google.com/download", &params)
        .ok()
        .map(|u| u.to_string())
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
        if *req.cancel_rx.borrow() {
            return Err(CoreError::Cancelled);
        }
        let mut cancel_rx = req.cancel_rx.clone();
        let direct = tokio::select! {
            biased;
            _ = cancel_rx.changed() => return Err(CoreError::Cancelled),
            res = self.resolve_direct_url(&req.url, &req.headers) => res?,
        };
        req.url = direct;
        self.http_pack.run_download(req).await
    }
}
