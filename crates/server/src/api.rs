//! /api/v1 的页面、树、收藏、回收站、搜索、附件、偏好、访问与 SSE 接口。

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use utoipa::{IntoParams, OpenApi, ToSchema};

use pure_note_core::{
    Error as CoreError, NewPage, PagePatch, Position, SidebarPrefs, Store, Subscription,
};

use crate::guard;
use crate::AppState;

// ---------- 错误 ----------

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub body: serde_json::Value,
}

impl ApiError {
    pub fn message(status: StatusCode, message: impl Into<String>) -> Self {
        ApiError {
            status,
            body: json!({ "error": message.into() }),
        }
    }

    /// 不带"参数不合法:"前缀的 400（位置参数互斥等）。
    pub fn raw_bad(message: impl Into<String>) -> Self {
        ApiError::message(StatusCode::BAD_REQUEST, message)
    }

    pub fn internal() -> Self {
        ApiError {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: json!({ "error": "内部错误" }),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}

impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        let display = e.to_string();
        match e {
            CoreError::NotFound(_) => ApiError::message(StatusCode::NOT_FOUND, display),
            CoreError::InvalidInput(_)
            | CoreError::Cycle
            | CoreError::Archive(_)
            | CoreError::SchemaTooNew { .. } => ApiError::message(StatusCode::BAD_REQUEST, display),
            CoreError::UnsupportedMedia => {
                ApiError::message(StatusCode::UNSUPPORTED_MEDIA_TYPE, display)
            }
            CoreError::Busy => ApiError::message(StatusCode::CONFLICT, display),
            CoreError::Conflict { current } => ApiError {
                status: StatusCode::CONFLICT,
                body: json!({ "error": display, "current_version": current }),
            },
            other => {
                tracing::error!("内部错误：{other}");
                ApiError::internal()
            }
        }
    }
}

/// 同步的数据库调用一律走 spawn_blocking；JoinError（含 panic）转 500。
pub async fn blocking<T, F>(store: Arc<Store>, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&Store) -> pure_note_core::Result<T> + Send + 'static,
{
    match tokio::task::spawn_blocking(move || f(store.as_ref())).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(ApiError::from(e)),
        Err(e) => {
            tracing::error!("阻塞任务失败：{e}");
            Err(ApiError::internal())
        }
    }
}

/// 写操作成功后发布变更事件。origin 取自 X-Pure-Note-Client。
pub fn publish(st: &AppState, headers: &HeaderMap, kind: pure_note_core::ChangeKind) {
    let origin = guard::client_id(headers);
    st.store.feed().publish(kind, origin);
}

// ---------- DTO ----------

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub schema_version: i64,
    pub can_restore: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PageDto {
    pub id: String,
    #[schema(required = true, nullable = true)]
    pub parent_id: Option<String>,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
    #[schema(required = true, nullable = true)]
    pub cover: Option<String>,
    pub is_favorite: bool,
    pub version: i64,
    pub content: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub has_board: bool,
    #[schema(required = true, nullable = true)]
    pub props: Option<String>,
}

impl From<pure_note_core::Page> for PageDto {
    fn from(p: pure_note_core::Page) -> Self {
        PageDto {
            id: p.id,
            parent_id: p.parent_id,
            title: p.title,
            icon: p.icon,
            cover: p.cover,
            is_favorite: p.is_favorite,
            version: p.version,
            content: p.content,
            created_at: p.created_at,
            updated_at: p.updated_at,
            has_board: p.has_board,
            props: p.props,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PageNodeDto {
    pub id: String,
    #[schema(required = true, nullable = true)]
    pub parent_id: Option<String>,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
    pub is_favorite: bool,
    pub has_board: bool,
}

impl From<pure_note_core::PageNode> for PageNodeDto {
    fn from(n: pure_note_core::PageNode) -> Self {
        PageNodeDto {
            id: n.id,
            parent_id: n.parent_id,
            title: n.title,
            icon: n.icon,
            is_favorite: n.is_favorite,
            has_board: n.has_board,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PageRefDto {
    pub id: String,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TimelineRowDto {
    pub id: String,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
    #[schema(required = true, nullable = true)]
    pub props: Option<String>,
    pub has_children: bool,
}

impl From<pure_note_core::TimelineRow> for TimelineRowDto {
    fn from(r: pure_note_core::TimelineRow) -> Self {
        TimelineRowDto {
            id: r.id,
            title: r.title,
            icon: r.icon,
            props: r.props,
            has_children: r.has_children,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TrashItemDto {
    pub id: String,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
    pub deleted_at: i64,
    pub page_count: i64,
}

impl From<pure_note_core::TrashItem> for TrashItemDto {
    fn from(t: pure_note_core::TrashItem) -> Self {
        TrashItemDto {
            id: t.id,
            title: t.title,
            icon: t.icon,
            deleted_at: t.deleted_at,
            page_count: t.page_count,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PieceDto {
    pub text: String,
    pub hit: bool,
}

impl From<pure_note_core::Piece> for PieceDto {
    fn from(p: pure_note_core::Piece) -> Self {
        PieceDto {
            text: p.text,
            hit: p.hit,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SearchHitDto {
    pub page_id: String,
    pub title: String,
    #[schema(required = true, nullable = true)]
    pub icon: Option<String>,
    pub updated_at: i64,
    pub path: Vec<String>,
    pub title_pieces: Vec<PieceDto>,
    pub snippet: Vec<PieceDto>,
}

impl From<pure_note_core::SearchHit> for SearchHitDto {
    fn from(h: pure_note_core::SearchHit) -> Self {
        SearchHitDto {
            page_id: h.page_id,
            title: h.title,
            icon: h.icon,
            updated_at: h.updated_at,
            path: h.path,
            title_pieces: h.title_pieces.into_iter().map(PieceDto::from).collect(),
            snippet: h.snippet.into_iter().map(PieceDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CountDto {
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AttachmentDto {
    pub hash: String,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub reference: String,
    pub url: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PreferencesDto {
    pub theme: String,
    pub accent: String,
}

/// PUT /preferences 的请求体：两个字段都可省略（只改其中一项）。
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(default)]
pub struct PutPreferencesRequest {
    pub theme: Option<String>,
    pub accent: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SidebarDto {
    pub width: u32,
    pub collapsed: bool,
}

impl From<SidebarPrefs> for SidebarDto {
    fn from(s: SidebarPrefs) -> Self {
        SidebarDto {
            width: s.width,
            collapsed: s.collapsed,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccessDto {
    pub available: bool,
    pub writable: bool,
    pub enabled: bool,
    pub port: u16,
    #[schema(required = true, nullable = true)]
    pub url: Option<String>,
    #[schema(required = true, nullable = true)]
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    pub error: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConflictBody {
    pub error: String,
    pub current_version: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct PlaceDto {
    pub first: bool,
    pub after: Option<String>,
    pub before: Option<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(default)]
pub struct CreatePageRequest {
    pub parent_id: Option<String>,
    pub title: String,
    pub content: String,
    pub plain_text: String,
    pub place: Option<PlaceDto>,
    pub props: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdatePageRequest {
    pub base_version: i64,
    pub title: Option<String>,
    pub icon: Option<String>,
    pub cover: Option<String>,
    pub content: Option<String>,
    pub plain_text: Option<String>,
    pub props: Option<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(default)]
pub struct MovePageRequest {
    pub parent_id: Option<String>,
    pub place: Option<PlaceDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FavoriteRequest {
    pub favorite: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAccessRequest {
    pub enabled: bool,
    pub port: Option<u16>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchParams {
    pub q: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone)]
enum PlaceSpec {
    Last,
    First,
    After(String),
    Before(String),
}

fn parse_place(place: &Option<PlaceDto>) -> Result<PlaceSpec, ApiError> {
    let Some(p) = place else {
        return Ok(PlaceSpec::Last);
    };
    let count = p.first as usize + p.after.is_some() as usize + p.before.is_some() as usize;
    if count > 1 {
        return Err(ApiError::raw_bad("first、after、before 只能指定其中一个"));
    }
    Ok(if p.first {
        PlaceSpec::First
    } else if let Some(a) = &p.after {
        PlaceSpec::After(a.clone())
    } else if let Some(b) = &p.before {
        PlaceSpec::Before(b.clone())
    } else {
        PlaceSpec::Last
    })
}

impl PlaceSpec {
    fn position(&self) -> Position<'_> {
        match self {
            PlaceSpec::Last => Position::Last,
            PlaceSpec::First => Position::First,
            PlaceSpec::After(id) => Position::After(id),
            PlaceSpec::Before(id) => Position::Before(id),
        }
    }
}

// ---------- 健康检查 ----------

#[utoipa::path(get, path = "/api/v1/health", responses((status = 200, body = HealthResponse)))]
pub async fn health(State(st): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: st.store.schema_version().unwrap_or(0),
        can_restore: st.manage_allowed,
    })
}

// ---------- 页面树与收藏 ----------

#[utoipa::path(get, path = "/api/v1/tree", responses((status = 200, body = Vec<PageNodeDto>)))]
pub async fn tree(State(st): State<AppState>) -> Result<Json<Vec<PageNodeDto>>, ApiError> {
    let nodes = blocking(st.store.clone(), |s| Ok(s.list_tree())).await?;
    Ok(Json(nodes.into_iter().map(PageNodeDto::from).collect()))
}

#[utoipa::path(get, path = "/api/v1/favorites", responses((status = 200, body = Vec<PageNodeDto>)))]
pub async fn favorites(State(st): State<AppState>) -> Result<Json<Vec<PageNodeDto>>, ApiError> {
    let nodes = blocking(st.store.clone(), |s| Ok(s.list_favorites())).await?;
    Ok(Json(nodes.into_iter().map(PageNodeDto::from).collect()))
}

// ---------- 页面 ----------

#[utoipa::path(post, path = "/api/v1/pages", request_body = CreatePageRequest,
    responses((status = 201, body = PageDto)))]
pub async fn create_page(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreatePageRequest>,
) -> Result<Response, ApiError> {
    let spec = parse_place(&req.place)?;
    let page = blocking(st.store.clone(), move |s| {
        s.create_page(&NewPage {
            parent_id: req.parent_id.as_deref(),
            title: &req.title,
            content: &req.content,
            plain_text: &req.plain_text,
            position: spec.position(),
            props: req.props.as_deref(),
            icon: req.icon.as_deref(),
        })
    })
    .await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree {
            id: Some(page.id.clone()),
        },
    );
    Ok((StatusCode::CREATED, Json(PageDto::from(page))).into_response())
}

#[utoipa::path(get, path = "/api/v1/pages/{id}", params(("id" = String, Path)),
    responses((status = 200, body = PageDto)))]
pub async fn get_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<PageDto>, ApiError> {
    let page = blocking(st.store.clone(), move |s| s.get_page(&id)).await?;
    Ok(Json(PageDto::from(page)))
}

#[utoipa::path(put, path = "/api/v1/pages/{id}", params(("id" = String, Path)),
    request_body = UpdatePageRequest, responses((status = 200, body = PageDto)))]
pub async fn update_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<UpdatePageRequest>,
) -> Result<Json<PageDto>, ApiError> {
    let tree_presence = req.title.is_some() || req.icon.is_some() || req.props.is_some();
    let (page, board_changed) = blocking(st.store.clone(), move |s| {
        s.update_page_tracked(
            &id,
            req.base_version,
            &PagePatch {
                title: req.title.as_deref(),
                icon: req.icon.as_deref(),
                cover: req.cover.as_deref(),
                content: req.content.as_deref(),
                plain_text: req.plain_text.as_deref(),
                props: req.props.as_deref(),
            },
        )
    })
    .await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Page {
            id: page.id.clone(),
            version: page.version,
            tree: tree_presence || board_changed,
        },
    );
    Ok(Json(PageDto::from(page)))
}

#[utoipa::path(delete, path = "/api/v1/pages/{id}", params(("id" = String, Path)),
    responses((status = 200, body = CountDto)))]
pub async fn delete_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CountDto>, ApiError> {
    let page_id = id.clone();
    let count = blocking(st.store.clone(), move |s| s.trash_page(&page_id)).await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree { id: Some(id) },
    );
    Ok(Json(CountDto {
        count: count as i64,
    }))
}

#[utoipa::path(post, path = "/api/v1/pages/{id}/move", params(("id" = String, Path)),
    request_body = MovePageRequest, responses((status = 200, body = PageNodeDto)))]
pub async fn move_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<MovePageRequest>,
) -> Result<Json<PageNodeDto>, ApiError> {
    let spec = parse_place(&req.place)?;
    let moved = blocking(st.store.clone(), move |s| {
        s.move_page(&id, req.parent_id.as_deref(), spec.position())
    })
    .await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree {
            id: Some(moved.id.clone()),
        },
    );
    Ok(Json(PageNodeDto::from(moved)))
}

#[utoipa::path(put, path = "/api/v1/pages/{id}/favorite", params(("id" = String, Path)),
    request_body = FavoriteRequest, responses((status = 200, body = PageNodeDto)))]
pub async fn favorite_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(req): Json<FavoriteRequest>,
) -> Result<Json<PageNodeDto>, ApiError> {
    let node = blocking(st.store.clone(), move |s| s.set_favorite(&id, req.favorite)).await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree {
            id: Some(node.id.clone()),
        },
    );
    Ok(Json(PageNodeDto::from(node)))
}

#[utoipa::path(get, path = "/api/v1/pages/{id}/breadcrumbs", params(("id" = String, Path)),
    responses((status = 200, body = Vec<PageRefDto>)))]
pub async fn breadcrumbs(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<PageRefDto>>, ApiError> {
    let crumbs = blocking(st.store.clone(), move |s| s.breadcrumbs(&id)).await?;
    Ok(Json(
        crumbs
            .into_iter()
            .map(|c| PageRefDto {
                id: c.id,
                title: c.title,
                icon: c.icon,
            })
            .collect(),
    ))
}

#[utoipa::path(get, path = "/api/v1/pages/{id}/rows", params(("id" = String, Path)),
    responses((status = 200, body = Vec<TimelineRowDto>)))]
pub async fn timeline_rows(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<TimelineRowDto>>, ApiError> {
    let rows = blocking(st.store.clone(), move |s| s.timeline_rows(&id)).await?;
    Ok(Json(rows.into_iter().map(TimelineRowDto::from).collect()))
}

#[utoipa::path(get, path = "/api/v1/pages/{id}/export", params(("id" = String, Path)),
    responses((status = 200, description = "zip 文件", content_type = "application/zip")))]
pub async fn export_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let export = blocking(st.store.clone(), move |s| s.export_page(&id)).await?;
    let mut res = Response::new(Body::from(export.bytes.clone()));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&export.bytes.len().to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    let cd = guard::content_disposition(&export.filename);
    if let Ok(v) = HeaderValue::from_str(&cd) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    Ok(res)
}

// ---------- 回收站 ----------

#[utoipa::path(get, path = "/api/v1/trash", responses((status = 200, body = Vec<TrashItemDto>)))]
pub async fn list_trash(State(st): State<AppState>) -> Result<Json<Vec<TrashItemDto>>, ApiError> {
    let items = blocking(st.store.clone(), |s| Ok(s.list_trash())).await?;
    Ok(Json(items.into_iter().map(TrashItemDto::from).collect()))
}

#[utoipa::path(delete, path = "/api/v1/trash", responses((status = 200, body = CountDto)))]
pub async fn empty_trash(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<CountDto>, ApiError> {
    let count = blocking(st.store.clone(), |s| s.empty_trash()).await?;
    publish(&st, &headers, pure_note_core::ChangeKind::Tree { id: None });
    Ok(Json(CountDto {
        count: count as i64,
    }))
}

#[utoipa::path(delete, path = "/api/v1/trash/{id}", params(("id" = String, Path)),
    responses((status = 200, body = CountDto)))]
pub async fn purge_trash_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CountDto>, ApiError> {
    let page_id = id.clone();
    let count = blocking(st.store.clone(), move |s| s.purge_page(&page_id)).await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree { id: Some(id) },
    );
    Ok(Json(CountDto {
        count: count as i64,
    }))
}

#[utoipa::path(post, path = "/api/v1/trash/{id}/restore", params(("id" = String, Path)),
    responses((status = 200, body = CountDto)))]
pub async fn restore_trash_page(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CountDto>, ApiError> {
    let page_id = id.clone();
    let count = blocking(st.store.clone(), move |s| s.restore_page(&page_id)).await?;
    publish(
        &st,
        &headers,
        pure_note_core::ChangeKind::Tree { id: Some(id) },
    );
    Ok(Json(CountDto {
        count: count as i64,
    }))
}

// ---------- 搜索 ----------

#[utoipa::path(get, path = "/api/v1/search", params(SearchParams),
    responses((status = 200, body = Vec<SearchHitDto>)))]
pub async fn search(
    State(st): State<AppState>,
    Query(params): Query<SearchParams>,
) -> Result<Json<Vec<SearchHitDto>>, ApiError> {
    let q = params.q.unwrap_or_default();
    let limit = params.limit.unwrap_or(20).clamp(1, 100) as usize;
    let hits = blocking(st.store.clone(), move |s| s.search(&q, limit)).await?;
    Ok(Json(hits.into_iter().map(SearchHitDto::from).collect()))
}

// ---------- 附件 ----------

#[utoipa::path(post, path = "/api/v1/attachments",
    request_body(content = String, content_type = "application/octet-stream"),
    responses((status = 201, body = AttachmentDto)))]
pub async fn upload_attachment(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let name = guard::filename_header(&headers);
    if body.is_empty() {
        return Err(ApiError::from(CoreError::InvalidInput("文件为空".into())));
    }
    let att = blocking(st.store.clone(), move |s| {
        s.save_image(&name, body.as_ref())
    })
    .await?;
    let dto = AttachmentDto {
        hash: att.hash.clone(),
        filename: att.filename,
        mime: att.mime,
        size: att.size,
        reference: format!("attachment://{}", att.hash),
        url: format!("/api/v1/attachments/{}", att.hash),
    };
    Ok((StatusCode::CREATED, Json(dto)).into_response())
}

#[utoipa::path(get, path = "/api/v1/attachments/{hash}", params(("hash" = String, Path)),
    responses((status = 200, description = "附件文件", content_type = "image/png")))]
pub async fn get_attachment(
    State(st): State<AppState>,
    Path(hash): Path<String>,
    req: Request,
) -> Result<Response, ApiError> {
    let h2 = hash.clone();
    let (rec, path) = blocking(st.store.clone(), move |s| {
        let (rec, path) = s.attachment(&h2)?;
        let exists = std::fs::metadata(&path)
            .map(|m| m.is_file())
            .unwrap_or(false);
        if !exists {
            return Err(CoreError::NotFound(format!("附件 {h2}")));
        }
        Ok((rec, path))
    })
    .await?;
    use tower::ServiceExt;
    let service = tower_http::services::ServeFile::new(path);
    let mut res = match service.oneshot(req).await {
        Ok(res) => res,
        Err(never) => match never {},
    };
    {
        let h = res.headers_mut();
        if let Ok(v) = HeaderValue::from_str(&rec.mime) {
            h.insert(header::CONTENT_TYPE, v);
        }
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
        h.insert(
            "x-content-type-options",
            HeaderValue::from_static("nosniff"),
        );
        h.insert(
            "content-security-policy",
            HeaderValue::from_static("sandbox; default-src 'none'; img-src 'self'"),
        );
    }
    Ok(res.map(Body::new))
}

// ---------- 外观 / 侧边栏偏好 ----------

#[utoipa::path(get, path = "/api/v1/preferences", responses((status = 200, body = PreferencesDto)))]
pub async fn get_preferences(State(st): State<AppState>) -> Json<PreferencesDto> {
    Json(PreferencesDto {
        theme: st.store.get_theme(),
        accent: st.store.get_accent(),
    })
}

#[utoipa::path(put, path = "/api/v1/preferences", request_body = PutPreferencesRequest,
    responses((status = 200, body = PreferencesDto)))]
pub async fn put_preferences(
    State(st): State<AppState>,
    Json(req): Json<PutPreferencesRequest>,
) -> Result<Json<PreferencesDto>, ApiError> {
    let theme = req.theme.clone();
    let accent = req.accent.clone();
    blocking(st.store.clone(), move |s| {
        s.set_preferences(theme.as_deref(), accent.as_deref())
    })
    .await?;
    Ok(Json(PreferencesDto {
        theme: st.store.get_theme(),
        accent: st.store.get_accent(),
    }))
}

#[utoipa::path(get, path = "/api/v1/preferences/sidebar", responses((status = 200, body = SidebarDto)))]
pub async fn get_sidebar(State(st): State<AppState>) -> Json<SidebarDto> {
    Json(st.store.get_sidebar().into())
}

#[utoipa::path(put, path = "/api/v1/preferences/sidebar", request_body = SidebarDto,
    responses((status = 200, body = SidebarDto)))]
pub async fn put_sidebar(
    State(st): State<AppState>,
    Json(req): Json<SidebarDto>,
) -> Result<Json<SidebarDto>, ApiError> {
    let prefs = SidebarPrefs {
        width: req.width,
        collapsed: req.collapsed,
    };
    blocking(st.store.clone(), move |s| s.set_sidebar(&prefs)).await?;
    Ok(Json(req))
}

// ---------- 本机浏览器访问 ----------

#[utoipa::path(get, path = "/api/v1/access", responses((status = 200, body = AccessDto)))]
pub async fn get_access(State(st): State<AppState>) -> Json<AccessDto> {
    match &st.access {
        None => Json(AccessDto {
            available: false,
            writable: false,
            enabled: false,
            port: 0,
            url: None,
            error: None,
        }),
        Some(access) => {
            let info = access.info();
            Json(AccessDto {
                available: true,
                writable: st.access_writable,
                enabled: info.enabled,
                port: info.port,
                url: info.url,
                error: info.error,
            })
        }
    }
}

#[utoipa::path(put, path = "/api/v1/access", request_body = SetAccessRequest,
    responses((status = 200, body = AccessDto)))]
pub async fn put_access(
    State(st): State<AppState>,
    Json(req): Json<SetAccessRequest>,
) -> Result<Json<AccessDto>, ApiError> {
    if !st.access_writable {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里修改浏览器访问设置",
        ));
    }
    let Some(access) = st.access.clone() else {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里修改浏览器访问设置",
        ));
    };
    if let Err(e) = access.set(req.enabled, req.port).await {
        let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        return Err(ApiError::message(status, e.message()));
    }
    Ok(get_access(State(st)).await)
}

// ---------- 事件流 ----------

#[utoipa::path(get, path = "/api/v1/events",
    responses((status = 200, description = "text/event-stream")))]
pub async fn events(State(st): State<AppState>) -> Response {
    let Some(sub) = st.store.feed().subscribe() else {
        return ApiError::message(
            StatusCode::SERVICE_UNAVAILABLE,
            "已打开的窗口太多，请关闭一些后再试",
        )
        .into_response();
    };
    let _seq = st.store.feed().seq();
    let hello = Event::default().event("hello").data(_seq.to_string());

    let rest = stream::unfold(sub, |mut sub: Subscription| async move {
        match sub.recv().await {
            Ok(change) => {
                let seq = change.seq.to_string();
                match serde_json::to_string(&change) {
                    Ok(data) => Some((
                        Ok::<_, Infallible>(Event::default().event("change").id(seq).data(data)),
                        sub,
                    )),
                    Err(_) => Some((Ok(Event::default().event("resync").data("")), sub)),
                }
            }
            Err(RecvError::Lagged(_)) => Some((Ok(Event::default().event("resync").data("")), sub)),
            Err(RecvError::Closed) => None,
        }
    });
    let stream = stream::once(async move { Ok::<_, Infallible>(hello) }).chain(rest);
    let sse = Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    );
    let mut res = sse.into_response();
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res.headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    res
}

// ---------- OpenAPI ----------

pub async fn openapi() -> Json<serde_json::Value> {
    Json(serde_json::to_value(ApiDoc::openapi()).unwrap_or(serde_json::Value::Null))
}

#[derive(OpenApi)]
#[openapi(
    info(title = "pure-note API", version = "1.0.0"),
    paths(
        health,
        tree,
        favorites,
        create_page,
        get_page,
        update_page,
        delete_page,
        move_page,
        favorite_page,
        breadcrumbs,
        timeline_rows,
        export_page,
        list_trash,
        empty_trash,
        purge_trash_page,
        restore_trash_page,
        search,
        upload_attachment,
        get_attachment,
        events,
        get_preferences,
        put_preferences,
        get_sidebar,
        put_sidebar,
        get_access,
        put_access,
        crate::api_transfer::import_file,
        crate::api_transfer::backup_download,
        crate::api_transfer::backup_restore,
        crate::api_transfer::get_auto_backup,
        crate::api_transfer::get_backup_auto,
        crate::api_transfer::auto_backup_now,
        crate::api_transfer::set_auto_backup,
        crate::api_transfer::get_unused_attachments,
        crate::api_transfer::clean_attachments,
    ),
    components(schemas(
        HealthResponse,
        PageDto,
        PageNodeDto,
        PageRefDto,
        TimelineRowDto,
        TrashItemDto,
        PieceDto,
        SearchHitDto,
        CountDto,
        AttachmentDto,
        PreferencesDto,
        PutPreferencesRequest,
        SidebarDto,
        AccessDto,
        ErrorBody,
        ConflictBody,
        PlaceDto,
        CreatePageRequest,
        UpdatePageRequest,
        MovePageRequest,
        FavoriteRequest,
        SetAccessRequest,
        ImportDto,
        RestoreDto,
        AutoBackupSettingsDto,
        AutoBackupStatusDto,
        UnusedAttachmentsDto,
        CleanupResultDto,
    ))
)]
pub struct ApiDoc;

// 供 api_transfer 使用：这些 DTO 定义在这里或那边都行，这里只是转发引用。

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportDto {
    pub pages: usize,
    pub images: usize,
    pub root_ids: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RestoreDto {
    pub pages: i64,
    pub attachments: usize,
    pub previous_backup: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AutoBackupSettingsDto {
    pub enabled: bool,
    pub interval_hours: u32,
    pub keep: u32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AutoBackupStatusDto {
    pub settings: AutoBackupSettingsDto,
    #[schema(required = true, nullable = true)]
    pub last_ok_ms: Option<i64>,
    #[schema(required = true, nullable = true)]
    pub last_file: Option<String>,
    #[schema(required = true, nullable = true)]
    pub last_error: Option<String>,
    pub count: usize,
    pub writable: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UnusedAttachmentsDto {
    pub total: usize,
    pub in_use: usize,
    pub unused: usize,
    pub unused_bytes: u64,
    pub orphan_files: usize,
    pub orphan_bytes: u64,
    pub protected: usize,
    pub writable: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CleanupResultDto {
    pub removed: usize,
    pub orphans_removed: usize,
    pub freed_bytes: u64,
    pub failed: usize,
}

impl From<pure_note_core::CleanupResult> for CleanupResultDto {
    fn from(c: pure_note_core::CleanupResult) -> Self {
        CleanupResultDto {
            removed: c.removed,
            orphans_removed: c.orphans_removed,
            freed_bytes: c.freed_bytes,
            failed: c.failed,
        }
    }
}

impl From<pure_note_core::ImportReport> for ImportDto {
    fn from(r: pure_note_core::ImportReport) -> Self {
        ImportDto {
            pages: r.pages,
            images: r.images,
            root_ids: r.root_ids,
            notes: r.notes,
        }
    }
}

impl From<pure_note_core::RestoreReport> for RestoreDto {
    fn from(r: pure_note_core::RestoreReport) -> Self {
        RestoreDto {
            pages: r.pages,
            attachments: r.attachments,
            previous_backup: r.previous_backup,
        }
    }
}

impl From<pure_note_core::UnusedAttachments> for UnusedAttachmentsDto {
    fn from(u: pure_note_core::UnusedAttachments) -> Self {
        UnusedAttachmentsDto {
            total: u.total,
            in_use: u.in_use,
            unused: u.unused,
            unused_bytes: u.unused_bytes,
            orphan_files: u.orphan_files,
            orphan_bytes: u.orphan_bytes,
            protected: u.protected,
            writable: true,
        }
    }
}
