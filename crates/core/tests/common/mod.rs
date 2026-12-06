#![allow(dead_code)]

use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::Response,
    routing::any,
    Router,
};
use bytes::Bytes;
use futures_util::stream;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::time::{sleep, Duration};

#[derive(Clone)]
struct ServerState {
    etag_version: Arc<AtomicU64>,
}

pub struct MockServer {
    pub base_url: String,
    state: ServerState,
    _handle: tokio::task::JoinHandle<()>,
}

impl MockServer {
    pub async fn start() -> Self {
        let state = ServerState {
            etag_version: Arc::new(AtomicU64::new(1)),
        };

        let app = Router::new()
            .route("/file/{size}", any(serve_range_file))
            .route("/alt/{size}", any(serve_range_file))
            .route("/mutable/{size}", any(serve_mutable_file))
            .route("/slow-first/{size}", any(serve_slow_first_segment))
            .route("/slow-probe/{size}", any(serve_slow_probe))
            .route("/get-only/{size}", any(serve_get_only))
            .route("/capped-range/{size}", any(serve_capped_range))
            .route("/flip-etag/{size}", any(serve_flip_etag))
            .route("/no-range/{size}", any(serve_no_range_file))
            .route("/slow-no-range/{size}", any(serve_slow_no_range_file))
            .route("/chunked/{size}", any(serve_chunked_file))
            .route("/status/{code}", any(serve_status))
            .route("/disposition", any(serve_disposition))
            .route("/hls/master.m3u8", any(serve_hls_master))
            .route("/hls/high.m3u8", any(serve_hls_media))
            .route("/hls/encrypted.m3u8", any(serve_hls_encrypted))
            .route("/hls/slow.m3u8", any(serve_hls_slow_media))
            .route("/hls/seg/{idx}", any(serve_hls_segment))
            .route("/hls/slow-seg/{idx}", any(serve_hls_slow_segment))
            .with_state(state.clone());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        Self {
            base_url: format!("http://{addr}"),
            state,
            _handle: handle,
        }
    }

    pub fn bump_etag(&self) {
        self.state.etag_version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }
}

pub fn generate_pattern(size: usize, seed: u8) -> Vec<u8> {
    (0..size)
        .map(|i| {
            let x = i.wrapping_mul(37).wrapping_add(seed as usize * 17) ^ (i >> 6);
            (x & 0xFF) as u8
        })
        .collect()
}

pub fn sha256_of_pattern(size: usize, seed: u8) -> String {
    hex::encode(Sha256::digest(generate_pattern(size, seed)))
}

fn parse_range_header(headers: &HeaderMap, total: usize) -> Option<(usize, usize)> {
    let raw = headers.get(header::RANGE)?.to_str().ok()?;
    let spec = raw.strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    let start: usize = s.parse().ok()?;
    let end: usize = if e.is_empty() {
        total.saturating_sub(1)
    } else {
        e.parse::<usize>().ok()?.min(total.saturating_sub(1))
    };
    if start > end || start >= total {
        return None;
    }
    Some((start, end))
}

async fn serve_range_file(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    serve_bytes_with_range(method, size, 1, &format!("\"v1-{size}\""), headers, false).await
}

async fn serve_mutable_file(
    State(state): State<ServerState>,
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    let ver = state.etag_version.load(Ordering::SeqCst);
    serve_bytes_with_range(
        method,
        size,
        ver as u8,
        &format!("\"v{ver}-{size}\""),
        headers,
        false,
    )
    .await
}

async fn serve_slow_first_segment(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    serve_bytes_with_range(method, size, 1, &format!("\"slow-{size}\""), headers, true).await
}

async fn serve_bytes_with_range(
    method: Method,
    size: usize,
    seed: u8,
    etag: &str,
    headers: HeaderMap,
    throttle_zero_start: bool,
) -> Response {
    if size == 0 {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, "0")
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, etag)
            .body(Body::empty())
            .unwrap();
    }

    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, size.to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, etag)
            .body(Body::empty())
            .unwrap();
    }

    let data = generate_pattern(size, seed);
    if let Some((start, end)) = parse_range_header(&headers, size) {
        let slice = data[start..=end].to_vec();
        let len = slice.len();
        let is_slow = throttle_zero_start && start == 0;
        let body = if is_slow {
            let chunks: Vec<Bytes> = slice
                .chunks(32 * 1024)
                .map(|c| Bytes::copy_from_slice(c))
                .collect();
            let s = stream::unfold(chunks.into_iter(), |mut iter| async move {
                let next = iter.next()?;
                sleep(Duration::from_millis(35)).await;
                Some((Ok::<Bytes, std::io::Error>(next), iter))
            });
            Body::from_stream(s)
        } else {
            Body::from(slice)
        };

        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_LENGTH, len.to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, etag)
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{size}"),
            )
            .body(body)
            .unwrap();
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_LENGTH, size.to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, etag)
        .body(Body::from(data))
        .unwrap()
}

async fn serve_no_range_file(method: Method, AxumPath(size): AxumPath<usize>) -> Response {
    let data = generate_pattern(size, 1);
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(data)
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_LENGTH, size.to_string())
        .body(body)
        .unwrap()
}

async fn serve_chunked_file(method: Method, AxumPath(size): AxumPath<usize>) -> Response {
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .body(Body::from_stream(stream::empty::<Result<Bytes, std::io::Error>>()))
            .unwrap();
    }
    let data = generate_pattern(size, 1);
    let chunks: Vec<Bytes> = data
        .chunks(16 * 1024)
        .map(|c| Bytes::copy_from_slice(c))
        .collect();
    let s = stream::iter(chunks.into_iter().map(Ok::<Bytes, std::io::Error>));
    Response::builder()
        .status(StatusCode::OK)
        .body(Body::from_stream(s))
        .unwrap()
}

async fn serve_status(AxumPath(code): AxumPath<u16>) -> Response {
    let status = StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    Response::builder()
        .status(status)
        .body(Body::from(format!("HTTP {code}")))
        .unwrap()
}

async fn serve_disposition(method: Method) -> Response {
    let data = generate_pattern(1024, 1);
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_LENGTH, data.len().to_string())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static(
                "attachment; filename=\"fallback.pdf\"; filename*=UTF-8''laporan%20akhir%202026.pdf",
            ),
        );
    if method == Method::HEAD {
        builder = builder.header(header::CONTENT_TYPE, "application/pdf");
        return builder.body(Body::empty()).unwrap();
    }
    builder.body(Body::from(data)).unwrap()
}

async fn serve_slow_probe(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    sleep(Duration::from_secs(4)).await;
    serve_bytes_with_range(method, size, 1, &format!("\"slowp-{size}\""), headers, false).await
}

async fn serve_get_only(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .body(Body::from("HEAD forbidden on presigned URL"))
            .unwrap();
    }
    serve_bytes_with_range(method, size, 1, &format!("\"getonly-{size}\""), headers, false).await
}

async fn serve_capped_range(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    let etag = format!("\"capped-{size}\"");
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, size.to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, &etag)
            .body(Body::empty())
            .unwrap();
    }
    let data = generate_pattern(size, 1);
    if let Some((start, req_end)) = parse_range_header(&headers, size) {
        // Server caps every 206 response to at most 128 KiB
        let cap = 128 * 1024usize;
        let end = req_end.min(start + cap - 1).min(size - 1);
        let slice = data[start..=end].to_vec();
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_LENGTH, slice.len().to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, &etag)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}"))
            .body(Body::from(slice))
            .unwrap();
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_LENGTH, size.to_string())
        .body(Body::from(data))
        .unwrap()
}

async fn serve_flip_etag(
    method: Method,
    AxumPath(size): AxumPath<usize>,
    headers: HeaderMap,
) -> Response {
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, size.to_string())
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, format!("\"v1-{size}\""))
            .body(Body::empty())
            .unwrap();
    }
    // Any range starting past byte 0 returns a different version/ETag!
    if let Some((start, _)) = parse_range_header(&headers, size) {
        if start > 0 {
            return serve_bytes_with_range(
                method,
                size,
                2,
                &format!("\"v2-{size}\""),
                headers,
                false,
            )
            .await;
        }
    }
    serve_bytes_with_range(method, size, 1, &format!("\"v1-{size}\""), headers, false).await
}

async fn serve_slow_no_range_file(method: Method, AxumPath(size): AxumPath<usize>) -> Response {
    if method == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, size.to_string())
            .body(Body::empty())
            .unwrap();
    }
    let data = generate_pattern(size, 1);
    let chunks: Vec<Bytes> = data
        .chunks(32 * 1024)
        .map(|c| Bytes::copy_from_slice(c))
        .collect();
    let s = stream::unfold(chunks.into_iter(), |mut iter| async move {
        let next = iter.next()?;
        sleep(Duration::from_millis(30)).await;
        Some((Ok::<Bytes, std::io::Error>(next), iter))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_LENGTH, size.to_string())
        .body(Body::from_stream(s))
        .unwrap()
}

async fn serve_hls_master() -> Response {
    let body = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
low.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=4500000,RESOLUTION=1920x1080
high.m3u8
";
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
        .body(Body::from(body))
        .unwrap()
}

async fn serve_hls_media() -> Response {
    let body = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXTINF:6.0,
seg/0
#EXTINF:6.0,
seg/1
#EXTINF:6.0,
seg/2
#EXTINF:6.0,
seg/3
#EXT-X-ENDLIST
";
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
        .body(Body::from(body))
        .unwrap()
}

async fn serve_hls_segment(AxumPath(idx): AxumPath<u8>) -> Response {
    let data = generate_pattern(64 * 1024, idx + 10);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp2t")
        .header(header::CONTENT_LENGTH, data.len().to_string())
        .body(Body::from(data))
        .unwrap()
}

async fn serve_hls_encrypted() -> Response {
    let body = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXT-X-KEY:METHOD=AES-128,URI=\"https://example.com/key.bin\"
#EXTINF:6.0,
seg/0
#EXT-X-ENDLIST
";
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
        .body(Body::from(body))
        .unwrap()
}

async fn serve_hls_slow_media() -> Response {
    let body = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXTINF:6.0,
slow-seg/0
#EXTINF:6.0,
slow-seg/1
#EXTINF:6.0,
slow-seg/2
#EXTINF:6.0,
slow-seg/3
#EXT-X-ENDLIST
";
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
        .body(Body::from(body))
        .unwrap()
}

async fn serve_hls_slow_segment(AxumPath(idx): AxumPath<u8>) -> Response {
    let data = generate_pattern(64 * 1024, idx + 20);
    let chunks: Vec<Bytes> = data
        .chunks(16 * 1024)
        .map(|c| Bytes::copy_from_slice(c))
        .collect();
    let s = stream::unfold(chunks.into_iter(), |mut iter| async move {
        let next = iter.next()?;
        sleep(Duration::from_millis(80)).await;
        Some((Ok::<Bytes, std::io::Error>(next), iter))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp2t")
        .header(header::CONTENT_LENGTH, data.len().to_string())
        .body(Body::from_stream(s))
        .unwrap()
}
