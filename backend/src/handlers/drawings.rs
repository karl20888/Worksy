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
        drawing, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateDrawingPayload {
    pub title: Option<String>,
    pub content_json: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateDrawingPayload {
    pub title: Option<String>,
    pub content_json: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct ListDrawingsQuery {
    pub q: Option<String>,
    pub author: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct DrawingListItem {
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
pub struct DrawingDetail {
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

fn thumb_url_for(m: &drawing::Model) -> Option<String> {
    m.thumbnail_path
        .as_ref()
        .map(|_| format!("/api/drawings/{}/thumbnail", m.id))
}

impl From<drawing::Model> for DrawingDetail {
    fn from(m: drawing::Model) -> Self {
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

pub async fn create_drawing(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateDrawingPayload>,
) -> ApiResult<Json<DrawingDetail>> {
    ensure_role_in(
        &state.db,
        project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    let title = payload
        .title
        .unwrap_or_else(|| "未命名画板".to_string());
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

    let seq = proj.next_drawing_seq;
    let key = format!("{}-DRW-{}", proj.key, seq);
    let proj_id = proj.id;
    let org_id = proj.org_id;

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_drawing_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = drawing::ActiveModel {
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
            action: audit::ACTION_DRAWING_CREATE,
            target_type: audit::TARGET_DRAWING,
            target_id: inserted.id,
            project_id: Some(inserted.project_id),
            summary: format!("创建了画板 {}：{}", inserted.key, inserted.title),
            before: None,
            after: Some(serde_json::json!({
                "key": inserted.key,
                "title": inserted.title,
            })),
        },
    )
    .await;

    Ok(Json(DrawingDetail::from(inserted)))
}

pub async fn list_drawings(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    Query(q): Query<ListDrawingsQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<DrawingListItem>>> {
    ensure_member(&state.db, project_id, &user).await?;

    let mut sel = drawing::Entity::find()
        .filter(drawing::Column::ProjectId.eq(project_id))
        .filter(drawing::Column::DeletedAt.is_null());

    if let Some(kw) = q.q.as_deref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", kw.trim());
        sel = sel.filter(drawing::Column::Title.like(&like));
    }
    if let Some(author) = q.author {
        sel = sel.filter(drawing::Column::AuthorId.eq(author));
    }

    let rows = sel
        .order_by_desc(drawing::Column::UpdatedAt)
        .all(&state.db)
        .await?;

    let views: Vec<DrawingListItem> = rows
        .into_iter()
        .map(|m| DrawingListItem {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            thumbnail_url: m
                .thumbnail_path
                .as_ref()
                .map(|_| format!("/api/drawings/{}/thumbnail", m.id)),
            author_id: m.author_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        })
        .collect();

    Ok(Json(views))
}

pub async fn get_drawing(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<DrawingDetail>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .filter(drawing::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(DrawingDetail::from(row)))
}

pub async fn update_drawing(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<UpdateDrawingPayload>,
) -> ApiResult<Json<DrawingDetail>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .filter(drawing::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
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

    let mut am: drawing::ActiveModel = row.into();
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
            action: audit::ACTION_DRAWING_UPDATE,
            target_type: audit::TARGET_DRAWING,
            target_id: updated.id,
            project_id: Some(row_pid),
            summary: format!("更新了画板 {}：{}", row_key, updated.title),
            before: None,
            after: Some(serde_json::json!({
                "title": updated.title,
            })),
        },
    )
    .await;

    Ok(Json(DrawingDetail::from(updated)))
}

pub async fn delete_drawing(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .filter(drawing::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let row_org = row.org_id;
    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let row_title = row.title.clone();

    let mut am: drawing::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: row_org,
            actor_id: user.id,
            action: audit::ACTION_DRAWING_DELETE,
            target_type: audit::TARGET_DRAWING,
            target_id: drw_id,
            project_id: Some(row_pid),
            summary: format!("删除了画板 {}：{}", row_key, row_title),
            before: Some(serde_json::json!({ "key": row_key, "title": row_title })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}
