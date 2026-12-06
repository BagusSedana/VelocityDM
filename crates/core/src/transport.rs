use crate::error::CoreError;
use crate::file_writer::sanitize_filename;
use crate::models::RemoteFile;
use async_trait::async_trait;
use bytes::Bytes;
use futures_util::Stream;
use percent_encoding::percent_decode_str;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT_ENCODING, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, USER_AGENT};
use reqwest::Client;
use std::collections::BTreeMap;
use std::pin::Pin;
use std::time::Duration;
use url::Url;

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, CoreError>> + Send>>;

pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub struct HttpStreamResponse {
    pub status: u16,
    pub content_length: Option<u64>,
    pub content_range: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub stream: ByteStream,
}

#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError>;

    async fn open_stream(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
        range: Option<(u64, u64)>,
    ) -> Result<HttpStreamResponse, CoreError>;
}

pub fn is_permanent_http_status(status: u16) -> bool {
    matches!(status, 400 | 401 | 403 | 404 | 405 | 410 | 451)
}

/// Validates RFC 9110 §14.4 `Content-Range: bytes <first>-<last>/<total>`
pub fn validate_content_range(
    header_val: &str,
    expected_start: u64,
    expected_end: u64,
    expected_total: Option<u64>,
) -> bool {
    let trimmed = header_val.trim();
    let Some((unit, spec)) = trimmed.split_once(' ') else {
        return false;
    };
    if !unit.eq_ignore_ascii_case("bytes") {
        return false;
    }
    let Some((span, size_str)) = spec.trim().split_once('/') else {
        return false;
    };
    let Some((first_s, last_s)) = span.split_once('-') else {
        return false;
    };
    let (Ok(first), Ok(last)) = (first_s.parse::<u64>(), last_s.parse::<u64>()) else {
        return false;
    };
    let total_ok = match (expected_total, size_str.parse::<u64>()) {
        (None, _) => true,
        (Some(exp), Ok(actual)) => exp == actual,
        (Some(_), Err(_)) => false,
    };
    first == expected_start && first <= last && last <= expected_end && total_ok
}

pub fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, spec) = header_val.trim().split_once(' ')?;
    let (_, total_str) = spec.split_once('/')?;
    total_str.trim().parse::<u64>().ok()
}

pub fn extract_filename(content_disposition: Option<&str>, final_url: &str) -> String {
    if let Some(cd) = content_disposition {
        if let Some(name) = parse_content_disposition_filename(cd) {
            let safe = sanitize_filename(&name);
            if !safe.is_empty() && safe != "download" {
                return safe;
            }
        }
    }

    if let Ok(parsed) = Url::parse(final_url) {
        if let Some(segments) = parsed.path_segments() {
            if let Some(last) = segments.rev().find(|s| !s.is_empty()) {
                let decoded = percent_decode_str(last).decode_utf8_lossy().into_owned();
                let safe = sanitize_filename(&decoded);
                if !safe.is_empty() {
                    return safe;
                }
            }
        }
    }

    "download".to_string()
}

fn split_header_params(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (idx, ch) in raw.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start <= raw.len() {
        parts.push(&raw[start..]);
    }
    parts
}

fn parse_content_disposition_filename(cd: &str) -> Option<String> {
    let mut fallback: Option<String> = None;

    for part in split_header_params(cd).into_iter().skip(1) {
        let trimmed = part.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();

        // RFC 5987 extended filename*=charset'lang'percent-encoded
        if key == "filename*" {
            let unquoted = val.trim_matches('"');
            if let Some(idx) = unquoted.find("''") {
                let encoded = &unquoted[idx + 2..];
                let decoded = percent_decode_str(encoded).decode_utf8_lossy().into_owned();
                if !decoded.trim().is_empty() {
                    return Some(decoded);
                }
            }
        } else if key == "filename" {
            let unquoted = val.trim_matches('"');
            if !unquoted.trim().is_empty() {
                fallback = Some(unquoted.to_string());
            }
        }
    }

    fallback
}

pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    pub fn new() -> Result<Self, CoreError> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(32)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| CoreError::Http(e.to_string()))?;
        Ok(Self { client })
    }

    fn build_headers(
        headers: &BTreeMap<String, String>,
        range: Option<(u64, u64)>,
    ) -> Result<HeaderMap, CoreError> {
        let mut map = HeaderMap::new();
        let mut has_ua = false;
        for (k, v) in headers {
            if k.eq_ignore_ascii_case("accept-encoding") || k.eq_ignore_ascii_case("range") {
                continue;
            }
            if k.eq_ignore_ascii_case("user-agent") {
                has_ua = true;
            }
            if let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(name, val);
            }
        }
        if !has_ua {
            map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        }
        // Always request uncompressed identity transfer so byte offsets stay exact
        map.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        if let Some((start, end)) = range {
            let val = HeaderValue::from_str(&format!("bytes={start}-{end}"))
                .map_err(|e| CoreError::Http(e.to_string()))?;
            map.insert(RANGE, val);
        }
        Ok(map)
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn probe(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
    ) -> Result<RemoteFile, CoreError> {
        let _ = Url::parse(url).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        let req_headers = Self::build_headers(headers, None)?;

        // Try HEAD first; fall back to GET Range: 0-0 on 400/403/405/501 (e.g. GET-only presigned URLs)
        if let Ok(resp) = self
            .client
            .head(url)
            .headers(req_headers)
            .send()
            .await
        {
            let status = resp.status().as_u16();
            if !matches!(status, 400 | 403 | 405 | 501) {
                if is_permanent_http_status(status) {
                    return Err(CoreError::PermanentHttp(status));
                }
                if resp.status().is_success() {
                    let hdrs = resp.headers();
                    let final_url = resp.url().to_string();
                    let is_chunked = hdrs.contains_key(reqwest::header::TRANSFER_ENCODING);
                    let file_size = if is_chunked {
                        None
                    } else {
                        hdrs.get(CONTENT_LENGTH)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.parse::<u64>().ok())
                    };
                    let accept_ranges = hdrs
                        .get(ACCEPT_RANGES)
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.eq_ignore_ascii_case("bytes"))
                        .unwrap_or(false);
                    let cd = hdrs.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok());
                    let etag = hdrs
                        .get(ETAG)
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    let last_modified = hdrs
                        .get(LAST_MODIFIED)
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    let content_type = hdrs
                        .get(CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);

                    return Ok(RemoteFile {
                        url: url.to_string(),
                        filename: extract_filename(cd, &final_url),
                        final_url,
                        file_size,
                        supports_range: accept_ranges && file_size.is_some(),
                        etag,
                        last_modified,
                        content_type,
                    });
                }
            }
        }

        // Fallback: GET with Range: bytes=0-0 (does not download whole body on Range servers)
        let range_headers = Self::build_headers(headers, Some((0, 0)))?;
        let resp = self
            .client
            .get(url)
            .headers(range_headers)
            .send()
            .await
            .map_err(|e| CoreError::Http(e.to_string()))?;

        let status = resp.status().as_u16();
        if is_permanent_http_status(status) {
            return Err(CoreError::PermanentHttp(status));
        }
        if !resp.status().is_success() && status != 206 {
            return Err(CoreError::Http(format!("HTTP {status}")));
        }

        let hdrs = resp.headers();
        let final_url = resp.url().to_string();
        let cd = hdrs.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok());
        let etag = hdrs
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let last_modified = hdrs
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let content_type = hdrs
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(String::from);

        let is_chunked = hdrs.contains_key(reqwest::header::TRANSFER_ENCODING);
        let (file_size, supports_range) = if status == 206 {
            let total = hdrs
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range_total);
            (total, total.is_some())
        } else if is_chunked {
            (None, false)
        } else {
            let len = hdrs
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let accept = hdrs
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);
            (len, accept && len.is_some())
        };

        Ok(RemoteFile {
            url: url.to_string(),
            filename: extract_filename(cd, &final_url),
            final_url,
            file_size,
            supports_range,
            etag,
            last_modified,
            content_type,
        })
    }

    async fn open_stream(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
        range: Option<(u64, u64)>,
    ) -> Result<HttpStreamResponse, CoreError> {
        let req_headers = Self::build_headers(headers, range)?;
        let resp = self
            .client
            .get(url)
            .headers(req_headers)
            .send()
            .await
            .map_err(|e| CoreError::Http(e.to_string()))?;

        let status = resp.status().as_u16();
        if is_permanent_http_status(status) {
            return Err(CoreError::PermanentHttp(status));
        }
        if !resp.status().is_success() && status != 206 {
            return Err(CoreError::Http(format!("HTTP {status}")));
        }

        let hdrs = resp.headers();
        let content_length = hdrs
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let content_range = hdrs
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let etag = hdrs
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let last_modified = hdrs
            .get(LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(String::from);

        use futures_util::TryStreamExt;
        let stream: ByteStream = Box::pin(
            resp.bytes_stream()
                .map_err(|e| CoreError::Http(e.to_string())),
        );

        Ok(HttpStreamResponse {
            status,
            content_length,
            content_range,
            etag,
            last_modified,
            stream,
        })
    }
}
