//! /api/v1 的接口集成测试（oneshot，不开端口）。

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::Response;
use axum::Router;
use http_body_util::BodyExt;
use pure_note_core::Store;
use pure_note_server::{build_router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

const PORT: u16 = 3210;
const BASE: &str = "http://localhost:3210";

fn router_with(state: AppState) -> Router {
    build_router(state)
}

fn memory_router() -> Router {
    router_with(AppState::new(
        Arc::new(Store::open_in_memory().unwrap()),
        PORT,
    ))
}

fn make_req(method: Method, uri: &str, body: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, format!("localhost:{PORT}"));
    if let Some(body) = body {
        builder = builder
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, BASE);
        builder.body(Body::from(body.to_string())).unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    }
}

async fn send(router: &Router, request: Request<Body>) -> Response {
    router.clone().oneshot(request).await.unwrap()
}

async fn body_json(res: Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

async fn body_text(res: Response) -> String {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).to_string()
}

async fn create_page(router: &Router, body: Value) -> Value {
    let res = send(
        router,
        make_req(Method::POST, "/api/v1/pages", Some(&body.to_string())),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    body_json(res).await
}

#[tokio::test]
async fn health_reports_versions_and_can_restore() {
    let router = memory_router();
    let res = send(&router, make_req(Method::GET, "/api/v1/health", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let value = body_json(res).await;
    assert_eq!(value["status"], "ok");
    assert_eq!(value["version"], "1.0.0");
    assert_eq!(value["schema_version"], 5);
    assert_eq!(value["can_restore"], true);
}

#[tokio::test]
async fn page_lifecycle_and_conflict() {
    let router = memory_router();
    let page = create_page(&router, json!({"title": "第一页"})).await;
    let id = page["id"].as_str().unwrap().to_string();
    assert_eq!(page["version"], 1);
    assert_eq!(page["content"], "{}");
    assert_eq!(page["has_board"], false);

    let res = send(
        &router,
        make_req(
            Method::PUT,
            &format!("/api/v1/pages/{id}"),
            Some(
                &json!({"base_version": 1, "title": "改名", "content": "{\"type\":\"doc\"}"})
                    .to_string(),
            ),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let updated = body_json(res).await;
    assert_eq!(updated["version"], 2);
    assert_eq!(updated["title"], "改名");

    let stale = send(
        &router,
        make_req(
            Method::PUT,
            &format!("/api/v1/pages/{id}"),
            Some(&json!({"base_version": 1, "title": "旧版本"}).to_string()),
        ),
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let conflict = body_json(stale).await;
    assert_eq!(conflict["current_version"], 2);
    assert!(conflict["error"]
        .as_str()
        .unwrap()
        .contains("页面已在别处被修改"));

    let tree = body_json(send(&router, make_req(Method::GET, "/api/v1/tree", None)).await).await;
    assert_eq!(tree.as_array().unwrap().len(), 1);
    assert_eq!(tree[0]["title"], "改名");
}

#[tokio::test]
async fn validation_errors_use_json_error_body() {
    let router = memory_router();
    let res = send(
        &router,
        make_req(
            Method::POST,
            "/api/v1/pages",
            Some(&json!({"title": "字".repeat(501)}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let value = body_json(res).await;
    assert!(value["error"].as_str().unwrap().starts_with("参数不合法: "));

    let res = send(
        &router,
        make_req(
            Method::POST,
            "/api/v1/pages",
            Some(&json!({"content": "not json"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = send(
        &router,
        make_req(
            Method::POST,
            "/api/v1/pages",
            Some(&json!({"icon": "fa:light:rocket"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = send(
        &router,
        make_req(
            Method::POST,
            "/api/v1/pages",
            Some(&json!({"parent_id": "missing"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = send(&router, make_req(Method::POST, "/api/v1/pages", Some("{}"))).await;
    assert_eq!(res.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn missing_base_version_is_422_and_unknown_page_is_404() {
    let router = memory_router();
    let page = create_page(&router, json!({"title": "p"})).await;
    let id = page["id"].as_str().unwrap();
    let res = send(
        &router,
        make_req(
            Method::PUT,
            &format!("/api/v1/pages/{id}"),
            Some(&json!({"title": "x"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let res = send(
        &router,
        make_req(Method::GET, "/api/v1/pages/missing", None),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let value = body_json(res).await;
    assert!(value["error"].as_str().unwrap().contains("页面不存在"));
}

#[tokio::test]
async fn host_header_is_rejected_with_plain_text_and_security_headers() {
    let router = memory_router();
    let req = Request::builder()
        .uri("/api/v1/health")
        .header(header::HOST, "evil.example:3210")
        .body(Body::empty())
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        res.headers()["content-security-policy"],
        pure_note_server::guard::PAGE_CSP
    );
    assert_eq!(res.headers()["x-frame-options"], "DENY");
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert_eq!(body_text(res).await, "Host 不被允许");
}

#[tokio::test]
async fn write_requests_require_json_or_upload_header() {
    let router = memory_router();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/pages")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .header(header::ORIGIN, BASE)
        .body(Body::from("{}"))
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body_text(res).await, "写请求须使用 application/json");

    let mut req = make_req(Method::POST, "/api/v1/pages", Some("{}"));
    req.headers_mut()
        .insert(header::ORIGIN, "http://evil.example".parse().unwrap());
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(body_text(res).await, "Origin 不被允许");
}

#[tokio::test]
async fn upload_header_cannot_bypass_json_for_other_writes() {
    let router = memory_router();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/pages")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "text/plain")
        .header("x-pure-note-upload", "1")
        .body(Body::from("{}"))
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn upload_requires_upload_header_and_empty_body_is_400() {
    let router = memory_router();
    let png = [0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1];
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/attachments")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(png.to_vec()))
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/attachments")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header("x-pure-note-upload", "1")
        .body(Body::empty())
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let value = body_json(res).await;
    assert_eq!(value["error"], "参数不合法: 文件为空");
}

#[tokio::test]
async fn attachment_upload_and_read_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&tmp.path().join("pure-note.db")).unwrap());
    let state = AppState::new(store, PORT);
    let router = router_with(state);
    let png = [0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 9, 8, 7];
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/attachments")
        .header(header::HOST, format!("localhost:{PORT}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ORIGIN, BASE)
        .header("x-pure-note-upload", "1")
        .header("x-filename", "%E5%9B%BE.png")
        .body(Body::from(png.to_vec()))
        .unwrap();
    let res = send(&router, req).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let att = body_json(res).await;
    assert_eq!(att["mime"], "image/png");
    assert_eq!(att["filename"], "图.png");
    let hash = att["hash"].as_str().unwrap().to_string();
    assert_eq!(att["reference"], format!("attachment://{hash}"));
    let res = send(
        &router,
        make_req(Method::GET, &format!("/api/v1/attachments/{hash}"), None),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/png");
    assert!(res.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .starts_with("sandbox"));
    let body = res.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(body.as_ref(), &png[..]);
    let res = send(
        &router,
        make_req(Method::GET, "/api/v1/attachments/not-a-hash", None),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn preferences_and_sidebar_validation() {
    let router = memory_router();
    let res = send(&router, make_req(Method::GET, "/api/v1/preferences", None)).await;
    assert_eq!(body_json(res).await["theme"], "system");
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences",
            Some(&json!({"theme": "dark"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences",
            Some(&json!({"theme": "blue"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(body_json(res).await["error"]
        .as_str()
        .unwrap()
        .contains("主题只能是"));

    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences/sidebar",
            Some(&json!({"width": 300, "collapsed": true}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences/sidebar",
            Some(&json!({"width": 10, "collapsed": false}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let value = body_json(
        send(
            &router,
            make_req(Method::GET, "/api/v1/preferences/sidebar", None),
        )
        .await,
    )
    .await;
    assert_eq!(value["width"], 300);
}

#[tokio::test]
async fn trash_flow_restore_and_purge() {
    let router = memory_router();
    let page = create_page(&router, json!({"title": "父"})).await;
    let id = page["id"].as_str().unwrap().to_string();
    let child = create_page(&router, json!({"title": "子", "parent_id": id})).await;
    let child_id = child["id"].as_str().unwrap().to_string();
    let res = send(
        &router,
        make_req(Method::DELETE, &format!("/api/v1/pages/{id}"), None),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["count"], 2);
    let trash = body_json(send(&router, make_req(Method::GET, "/api/v1/trash", None)).await).await;
    assert_eq!(trash.as_array().unwrap().len(), 1);
    assert_eq!(trash[0]["page_count"], 2);
    let res = send(
        &router,
        make_req(
            Method::POST,
            &format!("/api/v1/trash/{id}/restore"),
            Some(""),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["count"], 2);
    assert_eq!(
        body_json(
            send(
                &router,
                make_req(Method::GET, &format!("/api/v1/pages/{child_id}"), None)
            )
            .await
        )
        .await["title"],
        "子"
    );
    send(
        &router,
        make_req(Method::DELETE, &format!("/api/v1/pages/{id}"), None),
    )
    .await;
    let res = send(
        &router,
        make_req(Method::DELETE, &format!("/api/v1/trash/{id}"), None),
    )
    .await;
    assert_eq!(body_json(res).await["count"], 2);
    let res = send(&router, make_req(Method::DELETE, "/api/v1/trash", None)).await;
    assert_eq!(body_json(res).await["count"], 0);
}

#[tokio::test]
async fn search_endpoint_finds_pages_and_clamps_limit() {
    let router = memory_router();
    create_page(
        &router,
        json!({"title": "搜索目标", "plain_text": "这里有独特词语"}),
    )
    .await;
    let res = send(
        &router,
        make_req(
            Method::GET,
            "/api/v1/search?q=%E7%8B%AC%E7%89%B9%E8%AF%8D%E8%AF%AD&limit=0",
            None,
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let hits = body_json(res).await;
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert!(hits[0]["snippet"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["hit"] == true));
    let res = send(&router, make_req(Method::GET, "/api/v1/search?q=", None)).await;
    assert_eq!(body_json(res).await, json!([]));
}

#[tokio::test]
async fn board_fields_and_props_flow_through_the_api() {
    let router = memory_router();
    let board = create_page(
        &router,
        json!({"title": "看板", "content": serde_json::to_string(&json!({"type":"doc","content":[{"type":"timelineBoard"}]})).unwrap()}),
    )
    .await;
    assert_eq!(board["has_board"], true);
    let id = board["id"].as_str().unwrap();
    let child = create_page(
        &router,
        json!({"title": "条目", "parent_id": id, "props": "{\"status\":\"doing\",\"start\":\"2026-12-15\"}"}),
    )
    .await;
    assert_eq!(
        child["props"],
        "{\"status\":\"doing\",\"start\":\"2026-12-15\"}"
    );
    let rows = body_json(
        send(
            &router,
            make_req(Method::GET, &format!("/api/v1/pages/{id}/rows"), None),
        )
        .await,
    )
    .await;
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["has_children"], false);
    let res = send(
        &router,
        make_req(
            Method::POST,
            "/api/v1/pages",
            Some(&json!({"props": "{\"unknown\":1}"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn openapi_lists_all_26_paths_and_35_operations() {
    let router = memory_router();
    let res = send(&router, make_req(Method::GET, "/api/v1/openapi.json", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let doc = body_json(res).await;
    let paths = doc["paths"].as_object().unwrap();
    assert_eq!(paths.len(), 26);
    let ops: usize = paths
        .values()
        .map(|p| {
            p.as_object()
                .unwrap()
                .keys()
                .filter(|k| ["get", "post", "put", "delete"].contains(&k.as_str()))
                .count()
        })
        .sum();
    assert_eq!(ops, 35);
    assert_eq!(doc["info"]["title"], "pure-note API");
}

#[tokio::test]
async fn static_assets_fall_back_to_index_with_injected_theme() {
    let router = memory_router();
    let res = send(&router, make_req(Method::GET, "/p/whatever", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    assert_eq!(res.headers()["cache-control"], "no-cache");
    let text = body_text(res).await;
    assert!(
        text.contains("data-pref=\"system\""),
        "主题注入失败：{text}"
    );

    let res = send(&router, make_req(Method::GET, "/api/unknown", None)).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(body_text(res).await, "not found");
    let res = send(&router, make_req(Method::GET, "/missing.js", None)).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = send(&router, make_req(Method::GET, "/api/v1/unknown", None)).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn access_endpoint_is_unavailable_for_standalone_server() {
    let router = memory_router();
    let value = body_json(send(&router, make_req(Method::GET, "/api/v1/access", None)).await).await;
    assert_eq!(value["available"], false);
    assert_eq!(value["writable"], false);
    assert_eq!(value["port"], 0);
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/access",
            Some(&json!({"enabled": true}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn auto_backup_settings_validation_is_reported_without_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&tmp.path().join("pure-note.db")).unwrap());
    let router = router_with(AppState::new(store, PORT));
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/settings/auto-backup",
            Some(&json!({"enabled": true, "interval_hours": 0, "keep": 7}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let value = body_json(res).await;
    assert_eq!(
        value["error"],
        "自动备份间隔需要在 1 到 720 小时之间，当前为 0"
    );
    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/settings/auto-backup",
            Some(&json!({"enabled": true, "interval_hours": 24, "keep": 7}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let status = body_json(res).await;
    assert_eq!(status["settings"]["keep"], 7);
    assert_eq!(status["writable"], true);
}

#[tokio::test]
async fn accent_preference_round_trip_and_validation() {
    let router = memory_router();
    let value =
        body_json(send(&router, make_req(Method::GET, "/api/v1/preferences", None)).await).await;
    assert_eq!(value["theme"], "system");
    assert_eq!(value["accent"], "blue");

    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences",
            Some(&json!({"accent": "green"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let value = body_json(res).await;
    assert_eq!(value["accent"], "green");
    assert_eq!(value["theme"], "system");

    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences",
            Some(&json!({"theme": "dark", "accent": "purple"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let value = body_json(res).await;
    assert_eq!(value["theme"], "dark");
    assert_eq!(value["accent"], "purple");

    let res = send(
        &router,
        make_req(
            Method::PUT,
            "/api/v1/preferences",
            Some(&json!({"accent": "teal"}).to_string()),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert!(body_json(res).await["error"]
        .as_str()
        .unwrap()
        .contains("主题色只能是"));
    // 失败时旧值不变
    let value =
        body_json(send(&router, make_req(Method::GET, "/api/v1/preferences", None)).await).await;
    assert_eq!(value["accent"], "purple");
    assert_eq!(value["theme"], "dark");

    let res = send(
        &router,
        make_req(Method::PUT, "/api/v1/preferences", Some("{}")),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
