//! SSE 事件流：hello、change、订阅上限与释放。

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use pure_note_core::Store;
use pure_note_server::{build_router, AppState};
use tower::ServiceExt;

const PORT: u16 = 3210;

fn router() -> Router {
    build_router(AppState::new(
        Arc::new(Store::open_in_memory().unwrap()),
        PORT,
    ))
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header(header::HOST, format!("localhost:{PORT}"))
        .body(Body::empty())
        .unwrap()
}

fn create() -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/v1/pages")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-pure-note-client", "tab-one")
        .body(Body::from("{\"title\":\"页\"}"))
        .unwrap()
}

async fn next_text(body: &mut Body) -> String {
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .expect("等待 SSE 帧超时")
        .expect("流结束")
        .expect("帧错误");
    String::from_utf8_lossy(&frame.into_data().expect("非数据帧")).to_string()
}

#[tokio::test]
async fn hello_then_change_events_for_successful_writes() {
    let router = router();
    let res = router.clone().oneshot(create()).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let res = router.clone().oneshot(get("/api/v1/events")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "text/event-stream");
    assert_eq!(res.headers()["cache-control"], "no-store");
    assert_eq!(res.headers()["x-accel-buffering"], "no");
    let mut body = res.into_body();
    let hello = next_text(&mut body).await;
    assert!(hello.contains("event: hello"), "{hello}");
    assert!(hello.contains("data: 1"), "{hello}");

    let res = router.clone().oneshot(create()).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let change = next_text(&mut body).await;
    assert!(change.contains("event: change"), "{change}");
    assert!(change.contains("id: 2"), "{change}");
    assert!(change.contains("\"kind\":\"tree\""), "{change}");
    assert!(change.contains("\"origin\":\"tab-one\""), "{change}");
    drop(body);
}

#[tokio::test]
async fn invalid_client_header_becomes_null_origin() {
    let router = router();
    let res = router.clone().oneshot(get("/api/v1/events")).await.unwrap();
    let mut body = res.into_body();
    let _hello = next_text(&mut body).await;

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/pages")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-pure-note-client", "bad client id!")
        .body(Body::from("{\"title\":\"x\"}"))
        .unwrap();
    router.clone().oneshot(req).await.unwrap();
    let change = next_text(&mut body).await;
    assert!(change.contains("\"origin\":null"), "{change}");
}

#[tokio::test]
async fn subscriber_count_is_capped_and_released_on_drop() {
    let router = router();
    let mut bodies = Vec::new();
    for _ in 0..64 {
        let res = router.clone().oneshot(get("/api/v1/events")).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        bodies.push(res.into_body());
    }
    let res = router.clone().oneshot(get("/api/v1/events")).await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["error"], "已打开的窗口太多，请关闭一些后再试");

    bodies.clear();
    let res = router.clone().oneshot(get("/api/v1/events")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
