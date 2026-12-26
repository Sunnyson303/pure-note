//! pure-note-server：axum HTTP 接口、静态资源、安全校验、后台任务。

pub mod access;
pub mod api;
pub mod api_transfer;
pub mod assets;
pub mod guard;
pub mod scheduler;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{delete, get, post, put};
use axum::Router;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::compression::CompressionLayer;

use pure_note_core::Store;

use crate::access::BrowserAccess;

pub const DEFAULT_MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
pub const MAX_IMPORT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub const MAX_RESTORE_BYTES: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    /// 当前监听端口：Host 校验按它比对。
    pub port: u16,
    pub access: Option<Arc<BrowserAccess>>,
    /// 能否 PUT /api/v1/access（只有桌面窗口端口）。
    pub access_writable: bool,
    /// 能否恢复备份、改自动备份、立即备份、清理附件。
    pub manage_allowed: bool,
    pub max_upload_bytes: usize,
}

impl AppState {
    pub fn new(store: Arc<Store>, port: u16) -> Self {
        AppState {
            store,
            port,
            access: None,
            access_writable: false,
            manage_allowed: true,
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
        }
    }

    pub fn with_access(mut self, access: Arc<BrowserAccess>) -> Self {
        self.access = Some(access);
        self.access_writable = true;
        self.manage_allowed = true;
        self
    }

    pub fn with_readonly_access(mut self, access: Arc<BrowserAccess>) -> Self {
        self.access = Some(access);
        self.access_writable = false;
        self.manage_allowed = false;
        self
    }

    pub fn with_max_upload_bytes(mut self, bytes: usize) -> Self {
        self.max_upload_bytes = bytes;
        self
    }
}

pub fn build_router(state: AppState) -> Router {
    let max_upload_bytes = state.max_upload_bytes;
    let api = Router::new()
        .route("/health", get(api::health))
        .route("/tree", get(api::tree))
        .route("/favorites", get(api::favorites))
        .route("/pages", post(api::create_page))
        .route(
            "/pages/{id}",
            get(api::get_page)
                .put(api::update_page)
                .delete(api::delete_page),
        )
        .route("/pages/{id}/move", post(api::move_page))
        .route("/pages/{id}/favorite", put(api::favorite_page))
        .route("/pages/{id}/breadcrumbs", get(api::breadcrumbs))
        .route("/pages/{id}/rows", get(api::timeline_rows))
        .route("/pages/{id}/export", get(api::export_page))
        .route("/trash", get(api::list_trash).delete(api::empty_trash))
        .route("/trash/{id}", delete(api::purge_trash_page))
        .route("/trash/{id}/restore", post(api::restore_trash_page))
        .route("/search", get(api::search))
        .route(
            "/attachments",
            post(api::upload_attachment).layer(DefaultBodyLimit::max(max_upload_bytes)),
        )
        .route("/attachments/{hash}", get(api::get_attachment))
        .route("/events", get(api::events))
        .route(
            "/preferences",
            get(api::get_preferences).put(api::put_preferences),
        )
        .route(
            "/preferences/sidebar",
            get(api::get_sidebar).put(api::put_sidebar),
        )
        .route("/access", get(api::get_access).put(api::put_access))
        .route("/import", post(api_transfer::import_file))
        .route("/backup", get(api_transfer::backup_download))
        .route("/backup/restore", post(api_transfer::backup_restore))
        .route(
            "/backup/auto",
            get(api_transfer::get_backup_auto).post(api_transfer::auto_backup_now),
        )
        .route(
            "/settings/auto-backup",
            get(api_transfer::get_auto_backup).put(api_transfer::set_auto_backup),
        )
        .route(
            "/maintenance/attachments",
            get(api_transfer::get_unused_attachments).post(api_transfer::clean_attachments),
        )
        .route("/openapi.json", get(api::openapi))
        .layer(middleware::from_fn(guard::authenticate));

    let compression = CompressionLayer::new()
        .compress_when(DefaultPredicate::new().and(NotForContentType::new("application/zip")));

    Router::new()
        .nest("/api/v1", api)
        .fallback(assets::serve)
        .layer(middleware::from_fn(guard::check_write_origin))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard::check_host,
        ))
        .layer(middleware::from_fn(guard::security_headers))
        .layer(compression)
        .with_state(state)
}

pub fn openapi_json() -> String {
    use utoipa::OpenApi;
    api::ApiDoc::openapi()
        .to_pretty_json()
        .expect("OpenAPI 序列化失败")
}

/// 后台清理 30 天前的回收站：启动时立即一次，之后每 6 小时一次。不发事件。
pub fn spawn_trash_cleanup(store: Arc<Store>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
        loop {
            interval.tick().await;
            let st = store.clone();
            let res = tokio::task::spawn_blocking(move || {
                st.purge_expired_trash(pure_note_core::store::now_ms())
            })
            .await;
            match res {
                Ok(Ok(n)) if n > 0 => tracing::info!("已清理 {n} 个过期回收站页面"),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => tracing::warn!("清理过期回收站失败：{e}"),
                Err(_) => tracing::warn!("清理过期回收站的阻塞任务异常"),
            }
        }
    });
}
