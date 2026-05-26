use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        drawing, drawing_link, drawing_revision, notification, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
        requirement, wiki_page, work_item,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
    state::AppState,
    utils::time,
};

use drawing_link::{is_valid_target_type, TARGET_REQUIREMENT, TARGET_WIKI_PAGE, TARGET_WORK_ITEM};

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

// ============ Snapshot / Revisions ============

#[derive(Debug, Deserialize)]
pub struct SnapshotPayload {
    pub note: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RevisionListItem {
    pub id: i64,
    pub title_snap: String,
    pub note: Option<String>,
    pub snapshotted_by: i64,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct RevisionDetail {
    pub id: i64,
    pub drawing_id: i64,
    pub title_snap: String,
    pub content_json_snap: JsonValue,
    pub note: Option<String>,
    pub snapshotted_by: i64,
    pub created_at: String,
}

pub async fn snapshot_drawing(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<SnapshotPayload>,
) -> ApiResult<Json<RevisionDetail>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    let am = drawing_revision::ActiveModel {
        org_id: Set(row.org_id),
        drawing_id: Set(drw_id),
        title_snap: Set(row.title.clone()),
        content_json_snap: Set(row.content_json.clone()),
        snapshotted_by: Set(user.id),
        note: Set(payload.note),
        created_at: Set(time::now()),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: row.org_id,
            actor_id: user.id,
            action: audit::ACTION_DRAWING_SNAPSHOT,
            target_type: audit::TARGET_DRAWING,
            target_id: drw_id,
            project_id: Some(row.project_id),
            summary: format!("为画板 {} 创建版本快照 #{}", row.key, inserted.id),
            before: None,
            after: None,
        },
    )
    .await;

    // 通知作者（自己改自己不通知）
    if row.author_id != user.id {
        let email = lookup_email(&state.db, row.author_id).await.unwrap_or_default();
        let title = format!("[{}] 新增版本快照", row.key);
        let body = inserted.note.clone();
        let _ = state
            .notifier
            .emit(
                &state.db,
                row.author_id,
                notification::KIND_DRAWING_SNAPSHOT_CREATED,
                &title,
                body.as_deref(),
                json!({"drawing_id": drw_id, "revision_id": inserted.id}),
                Some(&email),
            )
            .await;
    }

    Ok(Json(RevisionDetail {
        id: inserted.id,
        drawing_id: inserted.drawing_id,
        title_snap: inserted.title_snap,
        content_json_snap: inserted.content_json_snap,
        note: inserted.note,
        snapshotted_by: inserted.snapshotted_by,
        created_at: inserted.created_at.to_rfc3339(),
    }))
}

pub async fn list_revisions(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<RevisionListItem>>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let revs = drawing_revision::Entity::find()
        .filter(drawing_revision::Column::DrawingId.eq(drw_id))
        .order_by_desc(drawing_revision::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(
        revs.into_iter()
            .map(|r| RevisionListItem {
                id: r.id,
                title_snap: r.title_snap,
                note: r.note,
                snapshotted_by: r.snapshotted_by,
                created_at: r.created_at.to_rfc3339(),
            })
            .collect(),
    ))
}

pub async fn get_revision(
    State(state): State<AppState>,
    Path(rid): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<RevisionDetail>> {
    let rev = drawing_revision::Entity::find_by_id(rid)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("快照"))?;
    let drw = drawing::Entity::find_by_id(rev.drawing_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    ensure_member(&state.db, drw.project_id, &user).await?;
    Ok(Json(RevisionDetail {
        id: rev.id,
        drawing_id: rev.drawing_id,
        title_snap: rev.title_snap,
        content_json_snap: rev.content_json_snap,
        note: rev.note,
        snapshotted_by: rev.snapshotted_by,
        created_at: rev.created_at.to_rfc3339(),
    }))
}

// ============ Links (多态关联) ============

#[derive(Debug, Deserialize)]
pub struct AddDrawingLinkPayload {
    pub target_type: String,
    pub target_id: i64,
}

#[derive(Debug, Serialize)]
pub struct DrawingLinkItem {
    pub target_type: String,
    pub target_id: i64,
    pub target_key: String,
    pub target_title: String,
    pub linked_by: i64,
    pub linked_at: String,
}

#[derive(Debug, Serialize)]
pub struct LinkedDrawing {
    pub drawing_id: i64,
    pub key: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub linked_by: i64,
    pub linked_at: String,
}

/// 返回 (project_id, key/slug, title)
async fn target_info(
    db: &sea_orm::DatabaseConnection,
    target_type: &str,
    target_id: i64,
) -> ApiResult<(i64, String, String)> {
    match target_type {
        TARGET_REQUIREMENT => {
            let r = requirement::Entity::find_by_id(target_id)
                .one(db)
                .await?
                .ok_or(ApiError::NotFound("需求"))?;
            if r.deleted_at.is_some() {
                return Err(ApiError::NotFound("需求"));
            }
            Ok((r.project_id, r.key, r.title))
        }
        TARGET_WORK_ITEM => {
            let w = work_item::Entity::find_by_id(target_id)
                .one(db)
                .await?
                .ok_or(ApiError::NotFound("工作项"))?;
            if w.deleted_at.is_some() {
                return Err(ApiError::NotFound("工作项"));
            }
            Ok((w.project_id, w.key, w.title))
        }
        TARGET_WIKI_PAGE => {
            let p = wiki_page::Entity::find_by_id(target_id)
                .one(db)
                .await?
                .ok_or(ApiError::NotFound("Wiki 页"))?;
            if p.deleted_at.is_some() {
                return Err(ApiError::NotFound("Wiki 页"));
            }
            Ok((p.project_id, p.slug.clone(), p.title))
        }
        _ => Err(ApiError::BadRequest("非法的 target_type".into())),
    }
}

pub async fn add_drawing_link(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<AddDrawingLinkPayload>,
) -> ApiResult<Json<JsonValue>> {
    let drw = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if drw.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }

    if !is_valid_target_type(&payload.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    let (target_project_id, target_key, _) =
        target_info(&state.db, &payload.target_type, payload.target_id).await?;
    if target_project_id != drw.project_id {
        return Err(ApiError::BadRequest("画板与目标不在同一项目".into()));
    }
    ensure_role_in(
        &state.db,
        drw.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    let now = time::now();
    let am = drawing_link::ActiveModel {
        drawing_id: Set(drw_id),
        target_type: Set(payload.target_type.clone()),
        target_id: Set(payload.target_id),
        org_id: Set(drw.org_id),
        linked_by: Set(user.id),
        created_at: Set(now),
    };
    let was_new = match am.insert(&state.db).await {
        Ok(_) => true,
        Err(err) => {
            let exists = drawing_link::Entity::find_by_id((
                drw_id,
                payload.target_type.clone(),
                payload.target_id,
            ))
            .one(&state.db)
            .await?
            .is_some();
            if !exists {
                return Err(ApiError::Internal(anyhow::anyhow!(err)));
            }
            false
        }
    };

    if was_new {
        audit::log(
            &state.db,
            AuditEntry {
                org_id: drw.org_id,
                actor_id: user.id,
                action: audit::ACTION_DRAWING_LINK,
                target_type: audit::TARGET_DRAWING,
                target_id: drw_id,
                project_id: Some(drw.project_id),
                summary: format!(
                    "将画板 {} 挂到 {} {}",
                    drw.key, payload.target_type, target_key
                ),
                before: None,
                after: None,
            },
        )
        .await;
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn remove_drawing_link(
    State(state): State<AppState>,
    Path((drw_id, target_type, target_id)): Path<(i64, String, i64)>,
    user: CurrentUser,
) -> ApiResult<Json<JsonValue>> {
    let drw = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if drw.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }
    ensure_role_in(
        &state.db,
        drw.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_DEV, ROLE_QA],
    )
    .await?;

    drawing_link::Entity::delete_by_id((drw_id, target_type.clone(), target_id))
        .exec(&state.db)
        .await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: drw.org_id,
            actor_id: user.id,
            action: audit::ACTION_DRAWING_UNLINK,
            target_type: audit::TARGET_DRAWING,
            target_id: drw_id,
            project_id: Some(drw.project_id),
            summary: format!("解除画板 {} 与 {} #{} 的关联", drw.key, target_type, target_id),
            before: None,
            after: None,
        },
    )
    .await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn list_drawing_links(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<DrawingLinkItem>>> {
    let drw = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if drw.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }
    ensure_member(&state.db, drw.project_id, &user).await?;

    let links = drawing_link::Entity::find()
        .filter(drawing_link::Column::DrawingId.eq(drw_id))
        .all(&state.db)
        .await?;

    let mut items = Vec::with_capacity(links.len());
    for l in links {
        if let Ok((_, target_key, target_title)) =
            target_info(&state.db, &l.target_type, l.target_id).await
        {
            items.push(DrawingLinkItem {
                target_type: l.target_type,
                target_id: l.target_id,
                target_key,
                target_title,
                linked_by: l.linked_by,
                linked_at: l.created_at.to_rfc3339(),
            });
        }
    }
    Ok(Json(items))
}

async fn list_drawings_for_target(
    state: &AppState,
    user: &CurrentUser,
    target_type: &str,
    target_id: i64,
) -> ApiResult<Vec<LinkedDrawing>> {
    let (project_id, _, _) = target_info(&state.db, target_type, target_id).await?;
    ensure_member(&state.db, project_id, user).await?;

    let links = drawing_link::Entity::find()
        .filter(drawing_link::Column::TargetType.eq(target_type))
        .filter(drawing_link::Column::TargetId.eq(target_id))
        .all(&state.db)
        .await?;
    if links.is_empty() {
        return Ok(vec![]);
    }

    let ids: Vec<i64> = links.iter().map(|l| l.drawing_id).collect();
    let drws = drawing::Entity::find()
        .filter(drawing::Column::Id.is_in(ids))
        .filter(drawing::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;
    let drw_map: HashMap<i64, drawing::Model> = drws.into_iter().map(|d| (d.id, d)).collect();

    Ok(links
        .into_iter()
        .filter_map(|l| {
            drw_map.get(&l.drawing_id).map(|d| LinkedDrawing {
                drawing_id: d.id,
                key: d.key.clone(),
                title: d.title.clone(),
                thumbnail_url: d
                    .thumbnail_path
                    .as_ref()
                    .map(|_| format!("/api/drawings/{}/thumbnail", d.id)),
                linked_by: l.linked_by,
                linked_at: l.created_at.to_rfc3339(),
            })
        })
        .collect())
}

pub async fn list_requirement_drawings(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedDrawing>>> {
    Ok(Json(
        list_drawings_for_target(&state, &user, TARGET_REQUIREMENT, req_id).await?,
    ))
}

pub async fn list_work_item_drawings(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedDrawing>>> {
    Ok(Json(
        list_drawings_for_target(&state, &user, TARGET_WORK_ITEM, wi_id).await?,
    ))
}

pub async fn list_wiki_page_drawings(
    State(state): State<AppState>,
    Path(wp_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedDrawing>>> {
    Ok(Json(
        list_drawings_for_target(&state, &user, TARGET_WIKI_PAGE, wp_id).await?,
    ))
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
    Path(drw_id): Path<i64>,
    user: CurrentUser,
    mut multipart: Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    let row = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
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

    let rel_path = format!("drawing-thumbnails/drw-{}.png", drw_id);
    let abs_path = PathBuf::from(&state.config.upload_dir).join(&rel_path);
    let mut f = tokio::fs::File::create(&abs_path)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    f.write_all(&bytes)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    let mut am: drawing::ActiveModel = row.into();
    am.thumbnail_path = Set(Some(rel_path.clone()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    Ok(Json(serde_json::json!({"ok": true, "path": rel_path})))
}

pub async fn get_thumbnail(
    State(state): State<AppState>,
    Path(drw_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    let row = drawing::Entity::find_by_id(drw_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("画板"))?;
    if row.deleted_at.is_some() {
        return Err(ApiError::NotFound("画板"));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let rel = row.thumbnail_path.ok_or(ApiError::NotFound("缩略图未生成"))?;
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
