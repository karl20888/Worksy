use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::NaiveDate;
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
        iteration, notification, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
        work_item::{
            self, is_valid_priority, is_valid_status, is_valid_type, TYPE_BUG, TYPE_REQUIREMENT,
            TYPE_TASK,
        },
    },
    error::{ApiError, ApiResult},
    services::notify::lookup_email,
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateWorkItemPayload {
    pub r#type: String,
    pub title: String,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub assignee_id: Option<i64>,
    pub iteration_id: Option<i64>,
    pub estimate_hours: Option<f32>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWorkItemPayload {
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub assignee_id: Option<Option<i64>>,
    pub iteration_id: Option<Option<i64>>,
    pub estimate_hours: Option<Option<f32>>,
    pub start_date: Option<Option<NaiveDate>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct ListWorkItemsQuery {
    pub r#type: Option<String>,
    pub status: Option<String>,
    pub iteration_id: Option<i64>,
    pub assignee: Option<String>, // "me" 或 user_id
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkItemView {
    pub id: i64,
    pub project_id: i64,
    pub iteration_id: Option<i64>,
    pub key: String,
    pub r#type: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub assignee_id: Option<i64>,
    pub reporter_id: i64,
    pub estimate_hours: Option<f32>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub extras: JsonValue,
    pub created_at: String,
    pub updated_at: String,
}

impl From<work_item::Model> for WorkItemView {
    fn from(m: work_item::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            iteration_id: m.iteration_id,
            key: m.key,
            r#type: m.r#type,
            title: m.title,
            description: m.description,
            status: m.status,
            priority: m.priority,
            assignee_id: m.assignee_id,
            reporter_id: m.reporter_id,
            estimate_hours: m.estimate_hours,
            start_date: m.start_date,
            due_date: m.due_date,
            extras: m.extras,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

// ============ Handlers ============

pub async fn list_work_items(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Query(query): Query<ListWorkItemsQuery>,
) -> ApiResult<Json<Vec<WorkItemView>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let mut find = work_item::Entity::find()
        .filter(work_item::Column::ProjectId.eq(project_id))
        .filter(work_item::Column::DeletedAt.is_null());

    if let Some(t) = query.r#type {
        if !is_valid_type(&t) {
            return Err(ApiError::BadRequest("非法的类型".into()));
        }
        find = find.filter(work_item::Column::Type.eq(t));
    }
    if let Some(s) = query.status {
        if !is_valid_status(&s) {
            return Err(ApiError::BadRequest("非法的状态".into()));
        }
        find = find.filter(work_item::Column::Status.eq(s));
    }
    if let Some(iter_id) = query.iteration_id {
        find = find.filter(work_item::Column::IterationId.eq(iter_id));
    }
    if let Some(assignee) = query.assignee {
        let user_id = if assignee == "me" {
            Some(user.id)
        } else if assignee == "unassigned" {
            None
        } else {
            assignee.parse::<i64>().ok()
        };
        match user_id {
            Some(uid) => find = find.filter(work_item::Column::AssigneeId.eq(uid)),
            None if assignee == "unassigned" => {
                find = find.filter(work_item::Column::AssigneeId.is_null())
            }
            _ => {}
        }
    }
    if let Some(q) = query.q.as_ref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", q.trim());
        find = find.filter(
            work_item::Column::Title
                .like(&like)
                .or(work_item::Column::Key.like(&like)),
        );
    }

    let rows = find
        .order_by_desc(work_item::Column::UpdatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(WorkItemView::from).collect()))
}

pub async fn create_work_item(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateWorkItemPayload>,
) -> ApiResult<Json<WorkItemView>> {
    let proj = project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    if !is_valid_type(&payload.r#type) {
        return Err(ApiError::BadRequest("非法的工作项类型".into()));
    }
    let allowed_roles: &[&str] = match payload.r#type.as_str() {
        TYPE_REQUIREMENT => &[ROLE_OWNER, ROLE_PM, ROLE_PO],
        TYPE_TASK => &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
        TYPE_BUG => &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA],
        _ => unreachable!(),
    };
    ensure_role_in(&state.db, project_id, &user, allowed_roles).await?;

    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }

    let priority = payload.priority.unwrap_or_else(|| "p2".to_string());
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("非法的优先级".into()));
    }

    if let Some(iter_id) = payload.iteration_id {
        let iter = iteration::Entity::find_by_id(iter_id)
            .one(&state.db)
            .await?
            .ok_or(ApiError::NotFound("迭代"))?;
        if iter.project_id != project_id {
            return Err(ApiError::BadRequest("迭代不属于本项目".into()));
        }
    }

    let now = time::now();
    let txn = state.db.begin().await?;

    // 原子分配 seq：在事务内 SELECT 当前值，再 UPDATE +1
    let seq = proj.next_work_item_seq;
    let key = format!("{}-{}", proj.key, seq);
    let proj_id = proj.id;
    let proj_key = proj.key.clone();

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_work_item_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = work_item::ActiveModel {
        project_id: Set(proj_id),
        iteration_id: Set(payload.iteration_id),
        key: Set(key),
        r#type: Set(payload.r#type),
        title: Set(payload.title),
        description: Set(payload.description),
        status: Set(work_item::STATUS_BACKLOG.to_string()),
        priority: Set(priority),
        assignee_id: Set(payload.assignee_id),
        reporter_id: Set(user.id),
        estimate_hours: Set(payload.estimate_hours),
        start_date: Set(payload.start_date),
        due_date: Set(payload.due_date),
        extras: Set(payload.extras.unwrap_or_else(|| JsonValue::Object(Default::default()))),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    // 通知：被指派人收到 work_item.assigned（自派给自己不通知）
    if let Some(assignee_id) = inserted.assignee_id {
        if assignee_id != user.id {
            let email = lookup_email(&state.db, assignee_id).await;
            let payload_json = serde_json::json!({
                "project_id": inserted.project_id,
                "project_key": proj_key,
                "work_item_id": inserted.id,
                "key": inserted.key,
                "actor_id": user.id,
                "actor_name": user.username,
            });
            let _ = state
                .notifier
                .emit(
                    &state.db,
                    assignee_id,
                    notification::KIND_WORK_ITEM_ASSIGNED,
                    &format!("{} 把 {} 指派给了你", user.username, inserted.key),
                    Some(&inserted.title),
                    payload_json,
                    email.as_deref(),
                )
                .await;
        }
    }

    Ok(Json(WorkItemView::from(inserted)))
}

pub async fn get_work_item(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<WorkItemView>> {
    let row = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(WorkItemView::from(row)))
}

pub async fn update_work_item(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateWorkItemPayload>,
) -> ApiResult<Json<WorkItemView>> {
    let row = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;

    // 所有非 guest 项目角色可编辑（含状态拖拽）
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA, ROLE_PO],
    )
    .await?;

    // 记录改动前的关键字段，用于后续 emit 通知
    let old_status = row.status.clone();
    let old_assignee_id = row.assignee_id;
    let project_id_snap = row.project_id;
    let key_snap = row.key.clone();
    let title_snap = row.title.clone();

    let mut am: work_item::ActiveModel = row.into();
    if let Some(title) = payload.title {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
        am.title = Set(title);
    }
    if let Some(desc) = payload.description {
        am.description = Set(Some(desc));
    }
    if let Some(status) = payload.status {
        if !is_valid_status(&status) {
            return Err(ApiError::BadRequest("非法的状态".into()));
        }
        am.status = Set(status);
    }
    if let Some(priority) = payload.priority {
        if !is_valid_priority(&priority) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
        am.priority = Set(priority);
    }
    if let Some(a) = payload.assignee_id {
        am.assignee_id = Set(a);
    }
    if let Some(i) = payload.iteration_id {
        am.iteration_id = Set(i);
    }
    if let Some(e) = payload.estimate_hours {
        am.estimate_hours = Set(e);
    }
    if let Some(s) = payload.start_date {
        am.start_date = Set(s);
    }
    if let Some(d) = payload.due_date {
        am.due_date = Set(d);
    }
    if let Some(ex) = payload.extras {
        am.extras = Set(ex);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    // 取项目 key（用于通知 payload）
    let proj_key = project::Entity::find_by_id(project_id_snap)
        .one(&state.db)
        .await
        .ok()
        .flatten()
        .map(|p| p.key)
        .unwrap_or_default();

    // 1) 经办人变了 → 给新经办人发"被指派"
    if updated.assignee_id != old_assignee_id {
        if let Some(new_assignee) = updated.assignee_id {
            if new_assignee != user.id {
                let email = lookup_email(&state.db, new_assignee).await;
                let payload_json = serde_json::json!({
                    "project_id": project_id_snap,
                    "project_key": proj_key,
                    "work_item_id": updated.id,
                    "key": updated.key,
                    "actor_id": user.id,
                    "actor_name": user.username,
                    "old_assignee_id": old_assignee_id,
                });
                let _ = state
                    .notifier
                    .emit(
                        &state.db,
                        new_assignee,
                        notification::KIND_WORK_ITEM_ASSIGNED,
                        &format!("{} 把 {} 指派给了你", user.username, updated.key),
                        Some(&updated.title),
                        payload_json,
                        email.as_deref(),
                    )
                    .await;
            }
        }
    }

    // 2) 状态变了 → 通知当前经办人（动手的不是他自己时）
    if updated.status != old_status {
        if let Some(assignee_id) = updated.assignee_id {
            if assignee_id != user.id {
                let email = lookup_email(&state.db, assignee_id).await;
                let payload_json = serde_json::json!({
                    "project_id": project_id_snap,
                    "project_key": proj_key,
                    "work_item_id": updated.id,
                    "key": updated.key,
                    "actor_id": user.id,
                    "actor_name": user.username,
                    "old_status": old_status,
                    "new_status": updated.status,
                });
                let title_msg = format!(
                    "{} 把 {} 的状态从 {} 改为 {}",
                    user.username, updated.key, old_status, updated.status
                );
                let _ = state
                    .notifier
                    .emit(
                        &state.db,
                        assignee_id,
                        notification::KIND_WORK_ITEM_STATUS_CHANGED,
                        &title_msg,
                        Some(&title_snap),
                        payload_json,
                        email.as_deref(),
                    )
                    .await;
            }
        }
    }

    let _ = (key_snap, title_snap);
    Ok(Json(WorkItemView::from(updated)))
}

pub async fn delete_work_item(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let mut am: work_item::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
