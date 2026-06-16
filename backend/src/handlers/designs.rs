use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        design, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateDesignPayload {
    pub title: Option<String>,
    pub content_json: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateDesignPayload {
    pub title: Option<String>,
    pub content_json: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct ListDesignsQuery {
    pub q: Option<String>,
    pub author: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct DesignListItem {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub author_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct DesignDetail {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub content_json: JsonValue,
    pub thumbnail_url: Option<String>,
    pub author_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

fn thumb_url_for(m: &design::Model) -> Option<String> {
    m.thumbnail_path
        .as_ref()
        .map(|_| format!("/api/designs/{}/thumbnail", m.id))
}

impl From<design::Model> for DesignDetail {
    fn from(m: design::Model) -> Self {
        let thumbnail_url = thumb_url_for(&m);
        Self {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            content_json: m.content_json,
            thumbnail_url,
            author_id: m.author_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

// ============ Handlers ============

pub async fn create_design(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateDesignPayload>,
) -> ApiResult<Json<DesignDetail>> {
    ensure_role_in(
        &state.db,
        project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    let title = payload.title.unwrap_or_else(|| "未命名设计".to_string());
    if title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    let content = payload
        .content_json
        .unwrap_or_else(|| JsonValue::Object(Default::default()));

    let now = time::now();
    let txn = state.db.begin().await?;

    let proj = project::Entity::find_by_id(project_id)
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    let seq = proj.next_design_seq;
    let key = format!("{}-DSN-{}", proj.key, seq);
    let proj_id = proj.id;
    let org_id = proj.org_id;

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_design_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = design::ActiveModel {
        org_id: Set(org_id),
        project_id: Set(proj_id),
        key: Set(key),
        title: Set(title),
        content_json: Set(content),
        thumbnail_path: Set(None),
        author_id: Set(user.id),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_DESIGN_CREATE,
            target_type: audit::TARGET_DESIGN,
            target_id: inserted.id,
            project_id: Some(inserted.project_id),
            summary: format!("创建了设计 {}：{}", inserted.key, inserted.title),
            before: None,
            after: Some(serde_json::json!({
                "key": inserted.key,
                "title": inserted.title,
            })),
        },
    )
    .await;

    Ok(Json(DesignDetail::from(inserted)))
}

pub async fn list_designs(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    Query(q): Query<ListDesignsQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<DesignListItem>>> {
    ensure_member(&state.db, project_id, &user).await?;

    let mut sel = design::Entity::find()
        .filter(design::Column::ProjectId.eq(project_id))
        .filter(design::Column::DeletedAt.is_null());

    if let Some(kw) = q.q.as_deref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", kw.trim());
        sel = sel.filter(design::Column::Title.like(&like));
    }
    if let Some(author) = q.author {
        sel = sel.filter(design::Column::AuthorId.eq(author));
    }

    let rows = sel
        .order_by_desc(design::Column::UpdatedAt)
        .all(&state.db)
        .await?;

    let views: Vec<DesignListItem> = rows
        .into_iter()
        .map(|m| DesignListItem {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            thumbnail_url: m
                .thumbnail_path
                .as_ref()
                .map(|_| format!("/api/designs/{}/thumbnail", m.id)),
            author_id: m.author_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        })
        .collect();

    Ok(Json(views))
}

pub async fn get_design(
    State(state): State<AppState>,
    Path(dsn_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<DesignDetail>> {
    let row = design::Entity::find_by_id(dsn_id)
        .filter(design::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("设计"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(DesignDetail::from(row)))
}

pub async fn update_design(
    State(state): State<AppState>,
    Path(dsn_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<UpdateDesignPayload>,
) -> ApiResult<Json<DesignDetail>> {
    let row = design::Entity::find_by_id(dsn_id)
        .filter(design::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("设计"))?;
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    if let Some(title) = payload.title.as_ref() {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
    }

    let row_org = row.org_id;
    let row_pid = row.project_id;
    let row_key = row.key.clone();

    let mut am: design::ActiveModel = row.into();
    if let Some(t) = payload.title {
        am.title = Set(t);
    }
    if let Some(c) = payload.content_json {
        am.content_json = Set(c);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: row_org,
            actor_id: user.id,
            action: audit::ACTION_DESIGN_UPDATE,
            target_type: audit::TARGET_DESIGN,
            target_id: updated.id,
            project_id: Some(row_pid),
            summary: format!("更新了设计 {}：{}", row_key, updated.title),
            before: None,
            after: Some(serde_json::json!({
                "title": updated.title,
            })),
        },
    )
    .await;

    Ok(Json(DesignDetail::from(updated)))
}

pub async fn delete_design(
    State(state): State<AppState>,
    Path(dsn_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = design::Entity::find_by_id(dsn_id)
        .filter(design::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("设计"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let row_org = row.org_id;
    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let row_title = row.title.clone();

    let mut am: design::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: row_org,
            actor_id: user.id,
            action: audit::ACTION_DESIGN_DELETE,
            target_type: audit::TARGET_DESIGN,
            target_id: dsn_id,
            project_id: Some(row_pid),
            summary: format!("删除了设计 {}：{}", row_key, row_title),
            before: Some(serde_json::json!({ "key": row_key, "title": row_title })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ============ Thumbnail ============

use axum::body::Body;
use axum::extract::Multipart;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

pub async fn upload_thumbnail(
    State(state): State<AppState>,
    Path(dsn_id): Path<i64>,
    user: CurrentUser,
    mut multipart: Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    let row = design::Entity::find_by_id(dsn_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("设计"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("设计"));
    }
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    let mut bytes_opt: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::BadRequest("invalid multipart".into()))?
    {
        if field.name() == Some("file") {
            let data = field
                .bytes()
                .await
                .map_err(|_| ApiError::BadRequest("read bytes failed".into()))?;
            if data.len() > 10 * 1024 * 1024 {
                return Err(ApiError::BadRequest("缩略图过大,超过 10MB".into()));
            }
            bytes_opt = Some(data.to_vec());
        }
    }
    let bytes = bytes_opt.ok_or_else(|| ApiError::BadRequest("缺少 file 字段".into()))?;

    let rel_path = format!("design-thumbnails/dsn-{}.png", dsn_id);
    let abs_path = PathBuf::from(&state.config.upload_dir).join(&rel_path);
    let mut f = tokio::fs::File::create(&abs_path)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    f.write_all(&bytes)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    let mut am: design::ActiveModel = row.into();
    am.thumbnail_path = Set(Some(rel_path.clone()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    Ok(Json(serde_json::json!({"ok": true, "path": rel_path})))
}

pub async fn get_thumbnail(
    State(state): State<AppState>,
    Path(dsn_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    let row = design::Entity::find_by_id(dsn_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("设计"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("设计"));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let rel = row
        .thumbnail_path
        .ok_or(ApiError::NotFound("缩略图未生成"))?;
    let abs = PathBuf::from(&state.config.upload_dir).join(&rel);
    let f = tokio::fs::File::open(&abs)
        .await
        .map_err(|_| ApiError::NotFound("缩略图文件丢失"))?;
    let stream = ReaderStream::new(f);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    Ok((StatusCode::OK, headers, Body::from_stream(stream)).into_response())
}
