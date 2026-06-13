use axum::{
    body::Body,
    extract::{Multipart, Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::Datelike;
use sea_orm::EntityTrait;
use serde::Serialize;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use crate::{
    auth::middleware::CurrentUser,
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

#[derive(Debug, Serialize)]
pub struct InlineUploadResp {
    pub url: String,
    pub filename: String,
    pub mime: String,
    pub size_bytes: i64,
}

/// 允许的图片 MIME（白名单，杜绝把可执行文件当图片塞进来）
const ALLOWED_IMAGE_MIME: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
    "image/bmp",
    "image/x-icon",
];

fn sanitize_segment(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.').trim_matches('_').to_string();
    if trimmed.is_empty() {
        "image".to_string()
    } else {
        trimmed
    }
}

/// 把上传的图片落到 {upload_dir}/inline/yyyy/mm/{uid}-{filename}，返回公开 URL。
/// 必须登录才能调用，避免被滥用做免费图床。
pub async fn upload_inline_image(
    State(state): State<AppState>,
    _user: CurrentUser,
    mut multipart: Multipart,
) -> ApiResult<Json<InlineUploadResp>> {
    let max_bytes = state.config.max_upload_bytes;

    let mut filename: Option<String> = None;
    let mut mime: String = "application/octet-stream".to_string();
    let mut payload: Vec<u8> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::BadRequest(format!("multipart 解析失败: {e}")))?
    {
        if field.name() == Some("file") {
            filename = field.file_name().map(|s| s.to_string());
            if let Some(ct) = field.content_type() {
                mime = ct.to_string();
            }
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::BadRequest(format!("读取文件失败: {e}")))?;
            if bytes.len() > max_bytes {
                return Err(ApiError::BadRequest(format!(
                    "图片超过限额 {} 字节",
                    max_bytes
                )));
            }
            payload = bytes.to_vec();
        }
    }

    let original_name = filename.unwrap_or_else(|| "image".to_string());
    if payload.is_empty() {
        return Err(ApiError::BadRequest("不允许空文件".into()));
    }
    if !ALLOWED_IMAGE_MIME.contains(&mime.as_str()) {
        return Err(ApiError::BadRequest(format!("不支持的图片类型: {mime}")));
    }

    let now = time::now();
    let safe = sanitize_segment(&original_name);
    let dir_segs = format!("{:04}/{:02}", now.year(), now.month());
    let uid = uuid::Uuid::new_v4().simple().to_string();
    let stored = format!("{}-{}", &uid[..12], safe);
    let url_path = format!("{dir_segs}/{stored}");

    let abs_dir: PathBuf = PathBuf::from(&state.config.upload_dir)
        .join("inline")
        .join(&dir_segs);
    tokio::fs::create_dir_all(&abs_dir)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("无法创建上传目录: {e}")))?;
    let abs_path = abs_dir.join(&stored);
    let mut f = tokio::fs::File::create(&abs_path)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("写文件失败: {e}")))?;
    f.write_all(&payload)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("写文件失败: {e}")))?;
    f.flush().await.ok();

    Ok(Json(InlineUploadResp {
        url: format!("/api/uploads/inline/{url_path}"),
        filename: original_name,
        mime,
        size_bytes: payload.len() as i64,
    }))
}

/// 公开读取 inline 图片：不要求登录，因为 <img src="/api/uploads/inline/..."> 无法带 Bearer。
/// 路径里含 uuid 前缀，难以枚举；MVP 接受这种"半隐藏"。
pub async fn serve_inline_image(
    State(state): State<AppState>,
    Path(rel_path): Path<String>,
) -> ApiResult<axum::response::Response> {
    if rel_path.contains("..") || rel_path.starts_with('/') {
        return Err(ApiError::BadRequest("非法路径".into()));
    }

    let abs_path = PathBuf::from(&state.config.upload_dir)
        .join("inline")
        .join(&rel_path);
    let file = tokio::fs::File::open(&abs_path)
        .await
        .map_err(|_| ApiError::NotFound("图片"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("读取文件属性失败: {e}")))?;

    let mime = guess_mime_from_path(&abs_path);
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&metadata.len().to_string()).unwrap(),
    );
    // SVG 等可执行内容的 XSS 防线：CSP 禁脚本 + 禁 MIME 嗅探
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:",
        ),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );

    Ok((StatusCode::OK, headers, body).into_response())
}

/// 流式预览附件供 `<img>` / `<embed>` / `<video>` / `<audio>` 内联展示。
/// 不下发 `Content-Disposition: attachment`,让浏览器原地渲染。
pub async fn preview_attachment(
    State(state): State<AppState>,
    Path(att_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    let row = crate::entity::attachment::Entity::find_by_id(att_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("附件"))?;

    crate::handlers::attachments::ensure_can_read(&state, &user, &row).await?;

    let abs_path = PathBuf::from(&state.config.upload_dir).join(&row.storage_path);
    let file = tokio::fs::File::open(&abs_path)
        .await
        .map_err(|_| ApiError::NotFound("文件"))?;
    let metadata = file
        .metadata()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("读取文件属性失败: {e}")))?;

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&row.mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&metadata.len().to_string()).unwrap(),
    );
    headers.insert("X-Frame-Options", HeaderValue::from_static("SAMEORIGIN"));
    // SVG 等可执行内容的 XSS 防线：CSP 禁脚本 + 禁 MIME 嗅探
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:",
        ),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // 不设 Content-Disposition: attachment —— 让浏览器内联渲染

    Ok((StatusCode::OK, headers, body).into_response())
}

fn guess_mime_from_path(p: &std::path::Path) -> String {
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png".into(),
        "jpg" | "jpeg" => "image/jpeg".into(),
        "gif" => "image/gif".into(),
        "webp" => "image/webp".into(),
        "svg" => "image/svg+xml".into(),
        "bmp" => "image/bmp".into(),
        "ico" => "image/x-icon".into(),
        _ => "application/octet-stream".into(),
    }
}
