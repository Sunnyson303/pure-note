//! 真实 TCP：回环监听、浏览器端口启停与只读。

use std::sync::Arc;
use std::time::Duration;

use pure_note_core::Store;
use pure_note_server::access::{bind_loopback, serve_many, AccessError, BrowserAccess};
use pure_note_server::{AppState, DEFAULT_MAX_UPLOAD_BYTES};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn http_get(port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).to_string()
}

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

#[tokio::test]
async fn bind_loopback_serves_health() {
    let store = Arc::new(Store::open_in_memory().unwrap());
    let listeners = bind_loopback(0).await.unwrap();
    let port = listeners[0].local_addr().unwrap().port();
    assert!(listeners
        .iter()
        .all(|l| l.local_addr().unwrap().ip().is_loopback()));
    let (tx, rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn({
        let state = AppState::new(store, port);
        async move {
            serve_many(listeners, state, async move {
                let mut rx = rx;
                let _ = rx.wait_for(|v| *v).await;
            })
            .await;
        }
    });
    let response = http_get(port, "/api/v1/health").await;
    assert!(response.contains("200 OK"), "{response}");
    assert!(response.contains("\"schema_version\":5"), "{response}");
    assert!(response.contains("content-security-policy"), "{response}");

    // Host 校验：错误 Host 被拒绝
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream
        .write_all(
            b"GET /api/v1/health HTTP/1.1\r\nHost: bad.example:3210\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf).contains("403"));

    let _ = tx.send(true);
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn browser_access_starts_readonly_service_and_stops() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let store = Arc::new(Store::open(&dir.join("pure-note.db")).unwrap());
    let access = Arc::new(BrowserAccess::new(
        dir.clone(),
        store,
        DEFAULT_MAX_UPLOAD_BYTES,
    ));
    let port = free_port();
    access.set(true, Some(port)).await.unwrap();
    assert!(access.info().enabled);
    assert_eq!(
        access.info().url.as_deref(),
        Some(format!("http://localhost:{port}").as_str())
    );

    let health = http_get(port, "/api/v1/health").await;
    assert!(health.contains("200 OK"), "{health}");
    assert!(health.contains("\"can_restore\":false"), "{health}");
    let access_body = http_get(port, "/api/v1/access").await;
    assert!(access_body.contains("\"available\":true"), "{access_body}");
    assert!(access_body.contains("\"writable\":false"), "{access_body}");
    assert!(access_body.contains("\"enabled\":true"), "{access_body}");
    // 只读端口不能修改浏览器访问
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let body = "{\"enabled\":false}";
    let req = format!(
        "PUT /api/v1/access HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf).contains("403"));

    let settings = pure_note_core::Settings::load(&dir).unwrap();
    assert!(settings.browser_access);
    assert_eq!(settings.browser_port, port);

    access.set(false, None).await.unwrap();
    assert!(!access.info().enabled);
    assert!(!pure_note_core::Settings::load(&dir).unwrap().browser_access);
    // 端口已释放
    let mut stream2 = TcpStream::connect(("127.0.0.1", port)).await;
    assert!(stream2.is_err());
    let _ = &mut stream2;
}

#[tokio::test]
async fn browser_access_rejects_privileged_ports() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let store = Arc::new(Store::open(&dir.join("pure-note.db")).unwrap());
    let access = Arc::new(BrowserAccess::new(dir, store, DEFAULT_MAX_UPLOAD_BYTES));
    assert!(matches!(
        access.set(true, Some(80)).await,
        Err(AccessError::BadPort)
    ));
    assert!(!access.info().enabled);
}
