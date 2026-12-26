//! Host 校验、写请求 Origin / Content-Type 校验与安全响应头。

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::AppState;

pub const PAGE_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const UPLOAD_PATHS: [&str; 3] = [
    "/api/v1/attachments",
    "/api/v1/import",
    "/api/v1/backup/restore",
];

/// Host 头必须是 localhost / 127.0.0.1 / [::1] 加当前监听端口。
pub fn host_allowed(host: &str, port: u16) -> bool {
    host == format!("localhost:{port}")
        || host == format!("127.0.0.1:{port}")
        || host == format!("[::1]:{port}")
}

fn plain(status: StatusCode, message: &'static str) -> Response {
    (status, message).into_response()
}

pub async fn check_host(State(state): State<AppState>, req: Request<Body>, next: Next) -> Response {
    let ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| host_allowed(h, state.port));
    if !ok {
        return plain(StatusCode::FORBIDDEN, "Host 不被允许");
    }
    next.run(req).await
}

pub async fn check_write_origin(req: Request<Body>, next: Next) -> Response {
    let method = req.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if let Some(origin) = headers.get(header::ORIGIN) {
        let expected = format!("http://{host}");
        if origin.to_str().map(|o| o != expected).unwrap_or(true) {
            return plain(StatusCode::FORBIDDEN, "Origin 不被允许");
        }
    }
    let content_type = headers.get(header::CONTENT_TYPE);
    let is_json = content_type
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !is_json {
        if content_type.is_none() {
            // 没有 Content-Type 时只接受没有请求体的请求（DELETE、空 POST）。
            let has_body = headers
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .is_some_and(|n| n > 0);
            if has_body {
                return plain(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "写请求须使用 application/json",
                );
            }
        } else {
            let upload = method == Method::POST
                && UPLOAD_PATHS.contains(&req.uri().path())
                && headers.contains_key("x-pure-note-upload");
            if !upload {
                return plain(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "写请求须使用 application/json",
                );
            }
        }
    }
    next.run(req).await
}

/// 鉴权占位：首版没有认证，以后接入认证只改这里。
pub async fn authenticate(req: Request<Body>, next: Next) -> Response {
    next.run(req).await
}

pub async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    let defaults: [(&'static str, &'static str); 5] = [
        ("content-security-policy", PAGE_CSP),
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "DENY"),
        ("referrer-policy", "no-referrer"),
        ("cross-origin-resource-policy", "same-origin"),
    ];
    for (name, value) in defaults {
        if !headers.contains_key(name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
    res
}

/// 发起写入的标签页标识：1..=64 个 [A-Za-z0-9_-]。
pub fn client_id(headers: &HeaderMap) -> Option<String> {
    let value = headers.get("x-pure-note-client")?.to_str().ok()?;
    if (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Some(value.to_string())
    } else {
        None
    }
}

/// 按 %XX 解码（非法序列原样保留，按 UTF-8 宽松转换）。
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h = (bytes[i + 1] as char).to_digit(16);
            let l = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (h, l) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// X-Filename 头 → 文件名（没有时为空字符串）。
pub fn filename_header(headers: &HeaderMap) -> String {
    headers
        .get("x-filename")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_default()
}

/// Content-Disposition 的两种文件名写法。
pub fn content_disposition(filename: &str) -> String {
    let fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = filename
        .as_bytes()
        .iter()
        .map(|b| {
            let c = *b as char;
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c.to_string()
            } else {
                format!("%{:02X}", b)
            }
        })
        .collect();
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_must_be_one_of_the_loopback_names_on_the_same_port() {
        assert!(host_allowed("localhost:3210", 3210));
        assert!(host_allowed("127.0.0.1:3210", 3210));
        assert!(host_allowed("[::1]:3210", 3210));
        assert!(!host_allowed("localhost:3211", 3210));
        assert!(!host_allowed("localhost.evil.com:3210", 3210));
        assert!(!host_allowed("localhost", 3210));
    }

    #[test]
    fn client_id_validation() {
        let mut h = HeaderMap::new();
        h.insert("x-pure-note-client", HeaderValue::from_static("abc-123_x"));
        assert_eq!(client_id(&h).as_deref(), Some("abc-123_x"));
        h.insert("x-pure-note-client", HeaderValue::from_static("bad value"));
        assert_eq!(client_id(&h), None);
        h.insert("x-pure-note-client", HeaderValue::from_static(""));
        assert_eq!(client_id(&h), None);
    }

    #[test]
    fn content_disposition_has_ascii_fallback_and_utf8_name() {
        let v = content_disposition("带图.zip");
        assert!(v.contains("filename=\"__.zip\"") || v.contains("filename=\"__.zip\""));
        assert!(v.contains("filename*=UTF-8''%E5%B8%A6%E5%9B%BE.zip"));
    }

    #[test]
    fn percent_decoding_tolerates_bad_sequences() {
        assert_eq!(percent_decode("%E6%88%AA%E5%9B%BE.png"), "截图.png");
        assert_eq!(percent_decode("a%ZZb"), "a%ZZb");
    }
}
