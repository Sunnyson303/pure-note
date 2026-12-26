//! 导入导出、整库备份下载、恢复、自动备份设置、附件清理接口。

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::StreamExt;
use serde::Deserialize;
use tokio_util::io::ReaderStream;
use utoipa::IntoParams;

use pure_note_core::{AutoBackup, Settings, Store};

use crate::api::{
    blocking, publish, ApiError, AutoBackupSettingsDto, AutoBackupStatusDto, CleanupResultDto,
    ImportDto, RestoreDto, UnusedAttachmentsDto,
};
use crate::guard;
use crate::{AppState, MAX_IMPORT_BYTES, MAX_RESTORE_BYTES};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ImportQuery {
    pub parent: Option<String>,
}

/// 把请求体边收边写到数据目录下的 .upload-* 暂存文件；不进内存。
async fn spool(
    store: Arc<Store>,
    body: Body,
    limit: u64,
    limit_error: &str,
) -> Result<(pure_note_core::Scratch, u64), ApiError> {
    let scratch = blocking(store, |s| s.scratch_file()).await?;
    let path = scratch.path().to_path_buf();
    let mut out = tokio::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&path)
        .await
        .map_err(|_| ApiError::internal())?;
    use tokio::io::AsyncWriteExt;
    let mut stream = body.into_data_stream();
    let mut total: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(_) => return Err(ApiError::message(StatusCode::BAD_REQUEST, "上传中断")),
        };
        total += chunk.len() as u64;
        if total > limit {
            return Err(ApiError::message(
                StatusCode::PAYLOAD_TOO_LARGE,
                limit_error,
            ));
        }
        out.write_all(&chunk)
            .await
            .map_err(|_| ApiError::internal())?;
    }
    out.flush().await.map_err(|_| ApiError::internal())?;
    drop(out);
    Ok((scratch, total))
}

#[utoipa::path(post, path = "/api/v1/import", params(ImportQuery),
    request_body(content = String, content_type = "application/octet-stream"),
    responses((status = 201, body = ImportDto)))]
pub async fn import_file(
    State(st): State<AppState>,
    Query(query): Query<ImportQuery>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    match import_inner(st.clone(), query, headers.clone(), body).await {
        Ok(res) => res,
        Err(e) => e.into_response(),
    }
}

async fn import_inner(
    st: AppState,
    query: ImportQuery,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, ApiError> {
    let (scratch, size) = spool(st.store.clone(), body, MAX_IMPORT_BYTES, "文件超过 4 GB").await?;
    if size == 0 {
        return Err(ApiError::message(StatusCode::BAD_REQUEST, "文件为空"));
    }
    let filename = guard::filename_header(&headers);
    let parent = query.parent.clone();
    let path = scratch.path().to_path_buf();
    let report = blocking(st.store.clone(), move |s| {
        let mut file = std::fs::File::open(&path)?;
        s.import_file(&mut file, &filename, parent.as_deref())
    })
    .await?;
    publish(&st, &headers, pure_note_core::ChangeKind::Tree { id: None });
    Ok((StatusCode::CREATED, Json(ImportDto::from(report))).into_response())
}

#[utoipa::path(get, path = "/api/v1/backup",
    responses((status = 200, description = "整库备份 zip", content_type = "application/zip")))]
pub async fn backup_download(State(st): State<AppState>) -> Result<Response, ApiError> {
    let dl = blocking(st.store.clone(), |s| s.backup_for_download()).await?;
    let len = dl.len;
    let filename = dl.filename.clone();
    let file = tokio::fs::File::from_std(dl.file);
    let stream = ReaderStream::with_capacity(file, 64 * 1024);
    let mut res = Response::new(Body::from_stream(stream));
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    h.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&len.to_string()).unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    if let Ok(v) = HeaderValue::from_str(&guard::content_disposition(&filename)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    Ok(res)
}

#[utoipa::path(post, path = "/api/v1/backup/restore",
    request_body(content = String, content_type = "application/octet-stream"),
    responses((status = 200, body = RestoreDto)))]
pub async fn backup_restore(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    match restore_inner(st, headers, body).await {
        Ok(res) => res,
        Err(e) => e.into_response(),
    }
}

async fn restore_inner(st: AppState, headers: HeaderMap, body: Body) -> Result<Response, ApiError> {
    if !st.manage_allowed {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里恢复备份",
        ));
    }
    let (scratch, size) =
        spool(st.store.clone(), body, MAX_RESTORE_BYTES, "文件超过 64 GB").await?;
    if size == 0 {
        return Err(ApiError::message(StatusCode::BAD_REQUEST, "文件为空"));
    }
    let path = scratch.path().to_path_buf();
    let report = blocking(st.store.clone(), move |s| s.restore_from(&path)).await?;
    publish(&st, &headers, pure_note_core::ChangeKind::Reset);
    Ok(Json(RestoreDto::from(report)).into_response())
}

fn auto_backup_status_dto(st: &AppState) -> Result<AutoBackupStatusDto, ApiError> {
    let dir = st.store.data_dir().map_err(ApiError::from)?.to_path_buf();
    let settings = Settings::load(&dir).map_err(ApiError::from)?;
    let status = st.store.auto_backup_status();
    Ok(AutoBackupStatusDto {
        settings: AutoBackupSettingsDto {
            enabled: settings.auto_backup.enabled,
            interval_hours: settings.auto_backup.interval_hours,
            keep: settings.auto_backup.keep,
        },
        last_ok_ms: status.last_ok_ms,
        last_file: status.last_file,
        last_error: status.last_error,
        count: st.store.auto_backup_count(),
        writable: st.manage_allowed,
    })
}

#[utoipa::path(get, path = "/api/v1/settings/auto-backup",
    responses((status = 200, body = AutoBackupStatusDto)))]
pub async fn get_auto_backup(
    State(st): State<AppState>,
) -> Result<Json<AutoBackupStatusDto>, ApiError> {
    Ok(Json(auto_backup_status_dto(&st)?))
}

#[utoipa::path(get, path = "/api/v1/backup/auto",
    responses((status = 200, body = AutoBackupStatusDto)))]
pub async fn get_backup_auto(
    State(st): State<AppState>,
) -> Result<Json<AutoBackupStatusDto>, ApiError> {
    Ok(Json(auto_backup_status_dto(&st)?))
}

#[utoipa::path(put, path = "/api/v1/settings/auto-backup",
    request_body = AutoBackupSettingsDto,
    responses((status = 200, body = AutoBackupStatusDto)))]
pub async fn set_auto_backup(
    State(st): State<AppState>,
    Json(req): Json<AutoBackupSettingsDto>,
) -> Result<Json<AutoBackupStatusDto>, ApiError> {
    if !st.manage_allowed {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里修改备份设置",
        ));
    }
    let dir = st.store.data_dir().map_err(ApiError::from)?.to_path_buf();
    let result = Settings::update(&dir, |s| {
        s.auto_backup = AutoBackup {
            enabled: req.enabled,
            interval_hours: req.interval_hours,
            keep: req.keep,
        };
    });
    if let Err(e) = result {
        return Err(match e {
            pure_note_core::Error::InvalidInput(message) => {
                ApiError::message(StatusCode::BAD_REQUEST, message)
            }
            other => ApiError::from(other),
        });
    }
    Ok(Json(auto_backup_status_dto(&st)?))
}

#[utoipa::path(post, path = "/api/v1/backup/auto",
    responses((status = 200, body = AutoBackupStatusDto)))]
pub async fn auto_backup_now(
    State(st): State<AppState>,
) -> Result<Json<AutoBackupStatusDto>, ApiError> {
    if !st.manage_allowed {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里修改备份设置",
        ));
    }
    let dir = st.store.data_dir().map_err(ApiError::from)?.to_path_buf();
    let settings = Settings::load(&dir).map_err(ApiError::from)?;
    crate::scheduler::run_now(st.store.clone(), settings.auto_backup.keep)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(auto_backup_status_dto(&st)?))
}

#[utoipa::path(get, path = "/api/v1/maintenance/attachments",
    responses((status = 200, body = UnusedAttachmentsDto)))]
pub async fn get_unused_attachments(
    State(st): State<AppState>,
) -> Result<Json<UnusedAttachmentsDto>, ApiError> {
    let preview = blocking(st.store.clone(), |s| s.unused_attachments()).await?;
    let mut dto = UnusedAttachmentsDto::from(preview);
    dto.writable = st.manage_allowed;
    Ok(Json(dto))
}

#[utoipa::path(post, path = "/api/v1/maintenance/attachments",
    responses((status = 200, body = CleanupResultDto)))]
pub async fn clean_attachments(
    State(st): State<AppState>,
) -> Result<Json<CleanupResultDto>, ApiError> {
    if !st.manage_allowed {
        return Err(ApiError::message(
            StatusCode::FORBIDDEN,
            "只能在桌面应用的窗口里清理附件",
        ));
    }
    let result = blocking(st.store.clone(), |s| s.remove_unused_attachments()).await?;
    Ok(Json(CleanupResultDto::from(result)))
}
