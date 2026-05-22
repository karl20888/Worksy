use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
        work_item, work_item_link,
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

const EDITOR_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA, ROLE_PO];

#[derive(Debug, Deserialize)]
pub struct AddLinkPayload {
    pub to_id: i64,
    pub kind: String,
}

#[derive(Debug, Serialize)]
pub struct LinkPeer {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub r#type: String,
    pub status: String,
    pub priority: String,
}

#[derive(Debug, Serialize)]
pub struct LinkView {
    pub id: i64,
    /// 站在请求工作项视角看，关系的"方向标签"（如 blocks / blocked_by）
    pub kind: String,
    pub peer: LinkPeer,
    pub created_by: i64,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct LinksResponse {
    pub outgoing: Vec<LinkView>,
    pub incoming: Vec<LinkView>,
}

async fn peer_map(
    state: &AppState,
    ids: Vec<i64>,
) -> ApiResult<HashMap<i64, LinkPeer>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = work_item::Entity::find()
        .filter(work_item::Column::Id.is_in(ids))
        .all(&state.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|w| {
            (
                w.id,
                LinkPeer {
                    id: w.id,
                    key: w.key,
                    title: w.title,
                    r#type: w.r#type,
                    status: w.status,
                    priority: w.priority,
                },
            )
        })
        .collect())
}

/// GET /api/work-items/:id/links
pub async fn list_links(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<LinksResponse>> {
    let wi = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    let outgoing_rows = work_item_link::Entity::find()
        .filter(work_item_link::Column::FromId.eq(id))
        .all(&state.db)
        .await?;
    let incoming_rows = work_item_link::Entity::find()
        .filter(work_item_link::Column::ToId.eq(id))
        .all(&state.db)
        .await?;

    // 收集 peer ids
    let mut peer_ids: Vec<i64> = outgoing_rows.iter().map(|l| l.to_id).collect();
    peer_ids.extend(incoming_rows.iter().map(|l| l.from_id));
    peer_ids.sort();
    peer_ids.dedup();
    let peers = peer_map(&state, peer_ids).await?;

    let outgoing: Vec<LinkView> = outgoing_rows
        .into_iter()
        .filter_map(|l| {
            peers.get(&l.to_id).cloned_view().map(|p| LinkView {
                id: l.id,
                kind: l.kind,
                peer: p,
                created_by: l.created_by,
                created_at: l.created_at.to_rfc3339(),
            })
        })
        .collect();

    let incoming: Vec<LinkView> = incoming_rows
        .into_iter()
        .filter_map(|l| {
            peers.get(&l.from_id).cloned_view().map(|p| LinkView {
                id: l.id,
                kind: work_item_link::inverse_label(&l.kind).to_string(),
                peer: p,
                created_by: l.created_by,
                created_at: l.created_at.to_rfc3339(),
            })
        })
        .collect();

    Ok(Json(LinksResponse { outgoing, incoming }))
}

// 一个把 &LinkPeer 转 LinkPeer 的小工具
trait ClonedView {
    fn cloned_view(self) -> Option<LinkPeer>;
}
impl ClonedView for Option<&LinkPeer> {
    fn cloned_view(self) -> Option<LinkPeer> {
        self.map(|p| LinkPeer {
            id: p.id,
            key: p.key.clone(),
            title: p.title.clone(),
            r#type: p.r#type.clone(),
            status: p.status.clone(),
            priority: p.priority.clone(),
        })
    }
}

/// POST /api/work-items/:id/links
pub async fn add_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(from_id): Path<i64>,
    Json(payload): Json<AddLinkPayload>,
) -> ApiResult<Json<LinkView>> {
    if !work_item_link::is_valid_kind(&payload.kind) {
        return Err(ApiError::BadRequest("非法的关联类型".into()));
    }
    if payload.to_id == from_id {
        return Err(ApiError::BadRequest("不能关联到自己".into()));
    }

    let from = work_item::Entity::find_by_id(from_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("源工作项"))?;
    let to = work_item::Entity::find_by_id(payload.to_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("目标工作项"))?;
    if from.project_id != to.project_id {
        return Err(ApiError::BadRequest("仅支持同项目内的工作项关联".into()));
    }
    ensure_role_in(&state.db, from.project_id, &user, EDITOR_ROLES).await?;

    // 去重：同方向、同 kind 不能重复
    let dup = work_item_link::Entity::find()
        .filter(work_item_link::Column::FromId.eq(from_id))
        .filter(work_item_link::Column::ToId.eq(payload.to_id))
        .filter(work_item_link::Column::Kind.eq(payload.kind.clone()))
        .count(&state.db)
        .await?;
    if dup > 0 {
        return Err(ApiError::Conflict("这条关联已经存在"));
    }

    // parent_of 检查直接反向闭环：不能 A.parent_of B 时再加 B.parent_of A
    if payload.kind == work_item_link::KIND_PARENT_OF {
        let reverse = work_item_link::Entity::find()
            .filter(work_item_link::Column::FromId.eq(payload.to_id))
            .filter(work_item_link::Column::ToId.eq(from_id))
            .filter(work_item_link::Column::Kind.eq(work_item_link::KIND_PARENT_OF))
            .count(&state.db)
            .await?;
        if reverse > 0 {
            return Err(ApiError::BadRequest(
                "父子关系不能形成闭环".into(),
            ));
        }
    }

    let now = time::now();
    let am = work_item_link::ActiveModel {
        from_id: Set(from_id),
        to_id: Set(payload.to_id),
        kind: Set(payload.kind.clone()),
        project_id: Set(from.project_id),
        created_by: Set(user.id),
        created_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    let peer = LinkPeer {
        id: to.id,
        key: to.key,
        title: to.title,
        r#type: to.r#type,
        status: to.status,
        priority: to.priority,
    };
    Ok(Json(LinkView {
        id: inserted.id,
        kind: inserted.kind,
        peer,
        created_by: inserted.created_by,
        created_at: inserted.created_at.to_rfc3339(),
    }))
}

/// DELETE /api/work-item-links/:link_id
pub async fn delete_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(link_id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item_link::Entity::find_by_id(link_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("关联"))?;
    ensure_role_in(&state.db, row.project_id, &user, EDITOR_ROLES).await?;

    work_item_link::Entity::delete_by_id(link_id)
        .exec(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
