use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::Datelike;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in, load_role},
    },
    entity::{
        attachment::{
            self, is_valid_target_type, TARGET_DOCUMENT, TARGET_RELEASE, TARGET_TEST_CASE,
            TARGET_WORK_ITEM,
        },
        document,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_QA},
        release, repository, test_case, work_item,
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

/// 危险 MIME 黑名单（前缀匹配,大小写不敏感）
const BLOCKED_MIME: &[&str] = &[
    "application/x-msdownload",
    "application/x-sh",
    "application/x-executable",
    "text/javascript",
    "application/javascript",
];

/// 危险扩展名黑名单（小写比较）
const BLOCKED_EXT: &[&str] = &[".bat", ".cmd", ".dll", ".exe", ".js", ".ps1", ".sh", ".so"];

fn is_blocked(mime: &str, filename: &str) -> bool {
    let m = mime.to_ascii_lowercase();
    if BLOCKED_MIME.iter().any(|x| m.starts_with(x)) {
        return true;
    }
    let n = filename.to_ascii_lowercase();
    BLOCKED_EXT.iter().any(|ext| n.ends_with(ext))
}

/// 按扩展名猜常见资料类型 MIME：浏览器没给或给了泛型 octet-stream 时兜底，
/// 让前端能按 mime 分流预览（Office / PDF / 图片 / Markdown 等）。
pub(crate) fn guess_mime_by_ext(filename: &str) -> String {
    let lower = filename.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "md" | "markdown" => "text/markdown",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// 上传落盘后的文件元信息（供工作项 / 文档资料库等各类上传复用）。
pub(crate) struct StoredFile {
    pub filename: String,
    pub mime: String,
    pub size_bytes: i64,
    pub storage_path: String,
}

/// 读取 multipart 的 `file` 字段：黑名单前置 + 大小校验 + sanitize，
/// 落盘到 `storage/uploads/{yyyy}/{mm}/{uid12}-{name}`，返回元信息。
/// 注意：仅落盘 + 返回，不写库；DB 行由各调用方按自身语义插入。
pub(crate) async fn store_multipart_file(
    state: &AppState,
    mut multipart: Multipart,
) -> ApiResult<StoredFile> {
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
            let fname = field.file_name().map(|s| s.to_string()).unwrap_or_default();
            let ctype = field
                .content_type()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "application/octet-stream".to_string());

            // 黑名单前置:在读取 bytes 之前先拒绝,避免攻击者用超大恶意文件耗尽内存
            if is_blocked(&ctype, &fname) {
                return Err(ApiError::BadRequest(format!(
                    "不允许上传此类型文件: {} ({})",
                    fname, ctype
                )));
            }

            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::BadRequest(format!("读取文件失败: {e}")))?;
            if bytes.len() > max_bytes {
                return Err(ApiError::BadRequest(format!(
                    "文件 {} 字节,超过限额 {} 字节",
                    bytes.len(),
                    max_bytes
                )));
            }
            filename = Some(fname);
            mime = ctype;
            payload = bytes.to_vec();
        }
    }

    let original_name = filename.ok_or(ApiError::BadRequest("缺少 file 字段".into()))?;
    if original_name.trim().is_empty() {
        return Err(ApiError::BadRequest("文件名不能为空".into()));
    }
    if payload.is_empty() {
        return Err(ApiError::BadRequest("不允许空文件".into()));
    }

    // mime 兜底：浏览器没给或给了泛型 octet-stream 时按扩展名猜
    if mime.trim().is_empty() || mime.eq_ignore_ascii_case("application/octet-stream") {
        mime = guess_mime_by_ext(&original_name);
    }

    let now = time::now();
    let safe_name = sanitize_filename(&original_name);
    let rel_dir = format!("{:04}/{:02}", now.year(), now.month());
    let uid = uuid::Uuid::new_v4().simple().to_string();
    let stored_name = format!("{}-{}", &uid[..12], safe_name);
    let rel_path = format!("{rel_dir}/{stored_name}");

    let abs_dir: PathBuf = PathBuf::from(&state.config.upload_dir).join(&rel_dir);
    tokio::fs::create_dir_all(&abs_dir)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("无法创建上传目录: {e}")))?;
    let abs_path = abs_dir.join(&stored_name);
    let mut f = tokio::fs::File::create(&abs_path)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("写文件失败: {e}")))?;
    f.write_all(&payload)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("写文件失败: {e}")))?;
    f.flush().await.ok();

    Ok(StoredFile {
        filename: original_name,
        mime,
        size_bytes: payload.len() as i64,
        storage_path: rel_path,
    })
}

/// 硬删 attachment 行 + 物理文件（best-effort，调用方自行完成权限校验）。
/// 用于文档资料库 file 节点删除时连带清理其唯一附件。
pub(crate) async fn purge_attachment(state: &AppState, attachment_id: i64) {
    if let Ok(Some(row)) = attachment::Entity::find_by_id(attachment_id)
        .one(&state.db)
        .await
    {
        let abs_path = PathBuf::from(&state.config.upload_dir).join(&row.storage_path);
        let _ = attachment::Entity::delete_by_id(attachment_id)
            .exec(&state.db)
            .await;
        if let Err(e) = tokio::fs::remove_file(&abs_path).await {
            tracing::warn!("删除附件物理文件失败 {:?}: {}", abs_path, e);
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct AttachmentTargetQuery {
    pub target_type: String,
    pub target_id: i64,
}

#[derive(Debug, Serialize)]
pub struct AttachmentView {
    pub id: i64,
    pub project_id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub filename: String,
    pub mime: String,
    pub size_bytes: i64,
    pub uploader_id: i64,
    pub created_at: String,
}

impl From<attachment::Model> for AttachmentView {
    fn from(m: attachment::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            target_type: m.target_type,
            target_id: m.target_id,
            filename: m.filename,
            mime: m.mime,
            size_bytes: m.size_bytes,
            uploader_id: m.uploader_id,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

async fn resolve_project_id(state: &AppState, target_type: &str, target_id: i64) -> ApiResult<i64> {
    match target_type {
        TARGET_WORK_ITEM => {
            let wi = work_item::Entity::find_by_id(target_id)
                .filter(work_item::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("工作项"))?;
            Ok(wi.project_id)
        }
        TARGET_DOCUMENT => {
            let doc = document::Entity::find_by_id(target_id)
                .filter(document::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("文档"))?;
            Ok(doc.project_id)
        }
        TARGET_TEST_CASE => {
            let tc = test_case::Entity::find_by_id(target_id)
                .filter(test_case::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("测试用例"))?;
            Ok(tc.project_id)
        }
        TARGET_RELEASE => {
            // 发布的归属项目 = 仓库的归属项目
            let rel = release::Entity::find_by_id(target_id)
                .filter(release::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("发布"))?;
            let repo = repository::Entity::find_by_id(rel.repo_id)
                .filter(repository::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("仓库"))?;
            Ok(repo.project_id)
        }
        _ => Err(ApiError::BadRequest("非法的 target_type".into())),
    }
}

/// 鉴权:判断当前用户是否能读取该附件。
/// 附件行已经把 project_id 持久化了,所以直接走项目成员判断即可。
pub async fn ensure_can_read(
    state: &AppState,
    user: &CurrentUser,
    att: &attachment::Model,
) -> ApiResult<()> {
    if !is_valid_target_type(&att.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    ensure_member(&state.db, att.project_id, user).await?;
    Ok(())
}

pub async fn list_attachments(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<AttachmentTargetQuery>,
) -> ApiResult<Json<Vec<AttachmentView>>> {
    if !is_valid_target_type(&q.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    let project_id = resolve_project_id(&state, &q.target_type, q.target_id).await?;
    ensure_member(&state.db, project_id, &user).await?;

    let rows = attachment::Entity::find()
        .filter(attachment::Column::TargetType.eq(q.target_type))
        .filter(attachment::Column::TargetId.eq(q.target_id))
        .order_by_desc(attachment::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(AttachmentView::from).collect()))
}

pub async fn upload_attachment(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<AttachmentTargetQuery>,
    multipart: Multipart,
) -> ApiResult<Json<AttachmentView>> {
    if !is_valid_target_type(&q.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    let project_id = resolve_project_id(&state, &q.target_type, q.target_id).await?;
    ensure_member(&state.db, project_id, &user).await?;

    // 对测试类目(测试用例)额外做角色门槛
    if q.target_type.as_str() == TARGET_TEST_CASE {
        ensure_role_in(
            &state.db,
            project_id,
            &user,
            &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV],
        )
        .await?;
    }
    // Release 产物只允许有代码写权限的人上传（与建发布同门槛 owner/pm/dev）
    if q.target_type.as_str() == TARGET_RELEASE {
        ensure_role_in(
            &state.db,
            project_id,
            &user,
            &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
        )
        .await?;
    }

    let stored = store_multipart_file(&state, multipart).await?;

    let now = time::now();
    let target_type_for_audit = q.target_type.clone();
    let target_id_for_audit = q.target_id;
    let am = attachment::ActiveModel {
        project_id: Set(project_id),
        target_type: Set(q.target_type),
        target_id: Set(q.target_id),
        filename: Set(stored.filename),
        mime: Set(stored.mime),
        size_bytes: Set(stored.size_bytes),
        storage_path: Set(stored.storage_path),
        uploader_id: Set(user.id),
        created_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ATTACHMENT_UPLOAD,
            target_type: audit::TARGET_ATTACHMENT,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!(
                "上传了附件「{}」（{} 字节）到 {}#{}",
                inserted.filename, inserted.size_bytes, target_type_for_audit, target_id_for_audit
            ),
            before: None,
            after: Some(serde_json::json!({
                "filename": inserted.filename,
                "mime": inserted.mime,
                "size_bytes": inserted.size_bytes,
            })),
        },
    )
    .await;

    Ok(Json(AttachmentView::from(inserted)))
}

pub async fn download_attachment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<axum::response::Response> {
    let row = attachment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("附件"))?;
    ensure_can_read(&state, &user, &row).await?;

    let abs_path = PathBuf::from(&state.config.upload_dir).join(&row.storage_path);
    let file = tokio::fs::File::open(&abs_path)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("打开附件失败: {e}")))?;

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&row.mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    let disposition = format!(
        "attachment; filename*=UTF-8''{}",
        percent_encoding(&row.filename)
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition)
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    headers.insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&row.size_bytes.to_string()).unwrap(),
    );

    Ok((StatusCode::OK, headers, body).into_response())
}

pub async fn delete_attachment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = attachment::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("附件"))?;
    let project_id = row.project_id;

    let is_uploader = row.uploader_id == user.id;
    let can_manage = if user.is_super_admin() {
        true
    } else {
        matches!(
            load_role(&state.db, project_id, user.id).await?.as_deref(),
            Some("owner") | Some("pm")
        )
    };
    if !is_uploader && !can_manage {
        return Err(ApiError::Forbidden);
    }
    // 防止从未加入项目却恰好是 uploader（不应发生，但兜底）
    let _ = ensure_role_in(
        &state.db,
        project_id,
        &user,
        &["owner", "pm", "dev", "qa", "po"],
    )
    .await
    .or(if is_uploader {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    });

    let abs_path = PathBuf::from(&state.config.upload_dir).join(&row.storage_path);
    let storage_path = abs_path.clone();
    let id_to_delete = row.id;

    attachment::Entity::delete_by_id(id_to_delete)
        .exec(&state.db)
        .await?;

    if let Err(e) = tokio::fs::remove_file(&storage_path).await {
        tracing::warn!("删除附件物理文件失败 {:?}: {}", storage_path, e);
    }

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ATTACHMENT_DELETE,
            target_type: audit::TARGET_ATTACHMENT,
            target_id: id_to_delete,
            project_id: Some(project_id),
            summary: format!(
                "删除了附件「{}」（来自 {}#{}）",
                row.filename, row.target_type, row.target_id
            ),
            before: Some(serde_json::json!({ "filename": row.filename })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

fn percent_encoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        let c = *b;
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~') {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{:02X}", c));
        }
    }
    out
}
