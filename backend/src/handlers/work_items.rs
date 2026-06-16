use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::NaiveDate;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        commit_link, iteration, notification, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
        repository, test_case,
        work_item::{
            self, is_valid_parent_type, is_valid_priority, is_valid_status, is_valid_type,
            TYPE_BUG, TYPE_STORY, TYPE_TASK,
        },
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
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
    pub parent_id: Option<i64>,
    pub estimate_hours: Option<f32>,
    pub story_point: Option<i32>,
    pub acceptance_criteria: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub extras: Option<JsonValue>,
    pub origin_test_case_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWorkItemPayload {
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub assignee_id: Option<Option<i64>>,
    pub iteration_id: Option<Option<i64>>,
    pub parent_id: Option<Option<i64>>,
    pub estimate_hours: Option<Option<f32>>,
    pub story_point: Option<Option<i32>>,
    pub acceptance_criteria: Option<Option<String>>,
    pub dod_checklist: Option<JsonValue>,
    pub start_date: Option<Option<NaiveDate>>,
    pub due_date: Option<Option<NaiveDate>>,
    pub extras: Option<JsonValue>,
    pub origin_test_case_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ListWorkItemsQuery {
    pub r#type: Option<String>,
    pub status: Option<String>,
    pub iteration_id: Option<i64>,
    pub assignee: Option<String>, // "me" 或 user_id
    pub q: Option<String>,
    /// 父节点过滤：传 0 或 "null" 表示只取顶层；传具体 id 表示该父下的直接子。
    pub parent_id: Option<i64>,
    /// 只取无父节点的项（顶层 epic / 游离 story / 游离 task / bug）。
    pub root_only: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct WorkItemView {
    pub id: i64,
    pub project_id: i64,
    pub iteration_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub key: String,
    pub r#type: String,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub priority: String,
    pub assignee_id: Option<i64>,
    pub reporter_id: i64,
    pub estimate_hours: Option<f32>,
    pub story_point: Option<i32>,
    pub acceptance_criteria: Option<String>,
    pub dod_checklist: Option<JsonValue>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub extras: JsonValue,
    pub bug_status: Option<String>,
    pub review_status: Option<String>,
    pub origin_test_case_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<work_item::Model> for WorkItemView {
    fn from(m: work_item::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            iteration_id: m.iteration_id,
            parent_id: m.parent_id,
            key: m.key,
            r#type: m.r#type,
            title: m.title,
            description: m.description,
            status: m.status,
            priority: m.priority,
            assignee_id: m.assignee_id,
            reporter_id: m.reporter_id,
            estimate_hours: m.estimate_hours,
            story_point: m.story_point,
            acceptance_criteria: m.acceptance_criteria,
            dod_checklist: m.dod_checklist,
            start_date: m.start_date,
            due_date: m.due_date,
            extras: m.extras,
            bug_status: m.bug_status,
            review_status: m.review_status,
            origin_test_case_id: m.origin_test_case_id,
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
    if query.root_only.unwrap_or(false) {
        find = find.filter(work_item::Column::ParentId.is_null());
    } else if let Some(pid) = query.parent_id {
        if pid == 0 {
            find = find.filter(work_item::Column::ParentId.is_null());
        } else {
            find = find.filter(work_item::Column::ParentId.eq(pid));
        }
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
    // 先确认项目存在且未删（轻查询提前 404；取号在事务内加锁后重读）
    project::Entity::find_by_id(project_id)
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    if !is_valid_type(&payload.r#type) {
        return Err(ApiError::BadRequest("非法的工作项类型".into()));
    }
    let allowed_roles: &[&str] = match payload.r#type.as_str() {
        TYPE_STORY => &[ROLE_OWNER, ROLE_PM, ROLE_PO],
        TYPE_TASK => &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
        TYPE_BUG => &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA],
        _ => unreachable!(),
    };
    ensure_role_in(&state.db, project_id, &user, allowed_roles).await?;

    // 父子层级校验：epic 不可有父；story 父可为 epic；task/bug 父可为 epic 或 story。
    if let Some(pid) = payload.parent_id {
        let parent = work_item::Entity::find_by_id(pid)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .ok_or(ApiError::NotFound("父工作项"))?;
        if parent.project_id != project_id {
            return Err(ApiError::BadRequest("父工作项不属于本项目".into()));
        }
        if !is_valid_parent_type(&payload.r#type, Some(parent.r#type.as_str())) {
            return Err(ApiError::BadRequest(format!(
                "{} 不能挂到 {} 下",
                payload.r#type, parent.r#type
            )));
        }
    } else if !is_valid_parent_type(&payload.r#type, None) {
        return Err(ApiError::BadRequest(format!(
            "{} 必须挂在合法的父工作项下",
            payload.r#type
        )));
    }

    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }

    let priority = payload.priority.unwrap_or_else(|| "p2".to_string());
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("非法的优先级".into()));
    }

    if let Some(sp) = payload.story_point {
        if !work_item::is_valid_story_point(sp) {
            return Err(ApiError::BadRequest(
                "故事点取值需为 1/2/3/5/8/13/21".into(),
            ));
        }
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

    if let Some(tc_id) = payload.origin_test_case_id {
        if payload.r#type != work_item::TYPE_BUG {
            return Err(ApiError::BadRequest(
                "origin_test_case_id 仅 type='bug' 可设置".into(),
            ));
        }
        let tc = test_case::Entity::find_by_id(tc_id)
            .filter(test_case::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .ok_or_else(|| ApiError::BadRequest("origin_test_case_id 不存在或已删除".into()))?;
        if tc.project_id != project_id {
            return Err(ApiError::BadRequest(
                "origin_test_case_id 不属于本项目".into(),
            ));
        }
    }

    let now = time::now();
    let txn = state.db.begin().await?;

    // 事务内锁 project 行原子取号（对齐 batch_create_children，避免与并发创建撞 key/回退计数）
    let proj = project::Entity::find_by_id(project_id)
        .filter(project::Column::DeletedAt.is_null())
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let seq = proj.next_work_item_seq;
    let key = format!("{}-{}", proj.key, seq);
    let proj_id = proj.id;
    let proj_key = proj.key.clone();

    // 从项目 DoD 模板初始化工作项的检查清单。
    let dod_init = build_dod_from_template(proj.dod_template.as_ref());

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_work_item_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = work_item::ActiveModel {
        project_id: Set(proj_id),
        iteration_id: Set(payload.iteration_id),
        parent_id: Set(payload.parent_id),
        key: Set(key),
        r#type: Set(payload.r#type),
        title: Set(payload.title),
        description: Set(payload.description),
        status: Set(work_item::STATUS_BACKLOG.to_string()),
        priority: Set(priority),
        assignee_id: Set(payload.assignee_id),
        reporter_id: Set(user.id),
        estimate_hours: Set(payload.estimate_hours),
        story_point: Set(payload.story_point),
        acceptance_criteria: Set(payload.acceptance_criteria),
        dod_checklist: Set(dod_init),
        start_date: Set(payload.start_date),
        due_date: Set(payload.due_date),
        extras: Set(payload
            .extras
            .unwrap_or_else(|| JsonValue::Object(Default::default()))),
        origin_test_case_id: Set(payload.origin_test_case_id),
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

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_WORK_ITEM_CREATE,
            target_type: audit::TARGET_WORK_ITEM,
            target_id: inserted.id,
            project_id: Some(inserted.project_id),
            summary: format!(
                "创建了 {} [{}]：{}",
                inserted.key, inserted.r#type, inserted.title
            ),
            before: None,
            after: Some(serde_json::json!({
                "type": inserted.r#type,
                "title": inserted.title,
                "priority": inserted.priority,
                "assignee_id": inserted.assignee_id,
            })),
        },
    )
    .await;

    // 统一 @ 引用：描述 + 验收标准里的 worksy: token 同步入库并通知
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        inserted.project_id,
        crate::entity::entity_reference::SOURCE_WORK_ITEM,
        inserted.id,
        &inserted.key,
        &format!(
            "{}\n{}",
            inserted.description.as_deref().unwrap_or(""),
            inserted.acceptance_criteria.as_deref().unwrap_or("")
        ),
    )
    .await;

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

    // 记录改动前的关键字段，用于后续 emit 通知 + diff 审计
    let old_status = row.status.clone();
    let old_assignee_id = row.assignee_id;
    let project_id_snap = row.project_id;
    let key_snap = row.key.clone();
    let title_snap = row.title.clone();
    let snap = row.clone();

    // DoD 校验：若状态从非 done 推到 done，未勾完的 DoD 项要拦截。
    if let Some(new_status) = payload.status.as_deref() {
        if new_status == work_item::STATUS_DONE && old_status != work_item::STATUS_DONE {
            // 新提交的 dod_checklist 优先；否则用 DB 里的现状。
            let checklist = payload
                .dod_checklist
                .as_ref()
                .or(row.dod_checklist.as_ref())
                .cloned();
            if let Some(unchecked) = first_unchecked_dod_item(checklist.as_ref()) {
                return Err(ApiError::BadRequest(format!(
                    "DoD 未全部满足：未完成「{}」",
                    unchecked
                )));
            }
        }
    }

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
    if let Some(p) = payload.parent_id {
        let parent_type_str: Option<String> = match p {
            Some(pid) => {
                if pid == snap.id {
                    return Err(ApiError::BadRequest("不能把自己设为父节点".into()));
                }
                let parent = work_item::Entity::find_by_id(pid)
                    .filter(work_item::Column::DeletedAt.is_null())
                    .one(&state.db)
                    .await?
                    .ok_or(ApiError::NotFound("父工作项"))?;
                if parent.project_id != snap.project_id {
                    return Err(ApiError::BadRequest("父工作项不属于本项目".into()));
                }
                Some(parent.r#type)
            }
            None => None,
        };
        if !is_valid_parent_type(snap.r#type.as_str(), parent_type_str.as_deref()) {
            return Err(ApiError::BadRequest(format!(
                "{} 不能挂到 {} 下",
                snap.r#type,
                parent_type_str.as_deref().unwrap_or("顶层"),
            )));
        }
        am.parent_id = Set(p);
    }
    if let Some(e) = payload.estimate_hours {
        am.estimate_hours = Set(e);
    }
    if let Some(sp) = payload.story_point {
        if let Some(v) = sp {
            if !work_item::is_valid_story_point(v) {
                return Err(ApiError::BadRequest(
                    "故事点取值需为 1/2/3/5/8/13/21".into(),
                ));
            }
        }
        am.story_point = Set(sp);
    }
    if let Some(ac) = payload.acceptance_criteria {
        am.acceptance_criteria = Set(ac);
    }
    if let Some(cl) = payload.dod_checklist {
        am.dod_checklist = Set(Some(cl));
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
    // payload 约定：origin_test_case_id == Some(0) 表示清空，Some(正值) 校验后写入，None 不动。
    if let Some(tc_id) = payload.origin_test_case_id {
        if tc_id == 0 {
            am.origin_test_case_id = Set(None);
        } else {
            if snap.r#type != work_item::TYPE_BUG {
                return Err(ApiError::BadRequest(
                    "origin_test_case_id 仅 type='bug' 可设置".into(),
                ));
            }
            let tc = test_case::Entity::find_by_id(tc_id)
                .filter(test_case::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or_else(|| ApiError::BadRequest("origin_test_case_id 不存在或已删除".into()))?;
            if tc.project_id != snap.project_id {
                return Err(ApiError::BadRequest(
                    "origin_test_case_id 不属于本项目".into(),
                ));
            }
            am.origin_test_case_id = Set(Some(tc_id));
        }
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

    // 2) 状态变了 → 通知当前经办人（动手的不是他自己时） + 写 audit
    if updated.status != old_status {
        audit::log(
            &state.db,
            AuditEntry {
                org_id: user.org_id,
                actor_id: user.id,
                action: audit::ACTION_WORK_ITEM_STATUS_CHANGE,
                target_type: audit::TARGET_WORK_ITEM,
                target_id: updated.id,
                project_id: Some(project_id_snap),
                summary: format!(
                    "把 {} 从「{}」推到「{}」",
                    updated.key, old_status, updated.status
                ),
                before: Some(serde_json::json!({ "status": old_status })),
                after: Some(serde_json::json!({ "status": updated.status })),
            },
        )
        .await;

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

    // 3) 非 status 字段的变更 → 一条 work_item.update（status 已单独走 STATUS_CHANGE）
    let mut before_map = serde_json::Map::new();
    let mut after_map = serde_json::Map::new();
    let mut changed_labels: Vec<&'static str> = Vec::new();

    macro_rules! diff {
        ($key:literal, $label:literal, $old:expr, $new:expr) => {
            if $old != $new {
                before_map.insert(
                    $key.to_string(),
                    serde_json::to_value(&$old).unwrap_or(JsonValue::Null),
                );
                after_map.insert(
                    $key.to_string(),
                    serde_json::to_value(&$new).unwrap_or(JsonValue::Null),
                );
                changed_labels.push($label);
            }
        };
    }

    diff!("title", "标题", snap.title, updated.title);
    diff!("description", "描述", snap.description, updated.description);
    diff!("priority", "优先级", snap.priority, updated.priority);
    diff!(
        "assignee_id",
        "经办人",
        snap.assignee_id,
        updated.assignee_id
    );
    diff!(
        "iteration_id",
        "所属迭代",
        snap.iteration_id,
        updated.iteration_id
    );
    diff!("parent_id", "父节点", snap.parent_id, updated.parent_id);
    diff!(
        "estimate_hours",
        "估时",
        snap.estimate_hours,
        updated.estimate_hours
    );
    diff!(
        "story_point",
        "故事点",
        snap.story_point,
        updated.story_point
    );
    diff!(
        "acceptance_criteria",
        "验收标准",
        snap.acceptance_criteria,
        updated.acceptance_criteria
    );
    diff!(
        "dod_checklist",
        "DoD",
        snap.dod_checklist,
        updated.dod_checklist
    );
    diff!("start_date", "起始日", snap.start_date, updated.start_date);
    diff!("due_date", "截止日", snap.due_date, updated.due_date);
    diff!("extras", "扩展字段", snap.extras, updated.extras);

    if !changed_labels.is_empty() {
        audit::log(
            &state.db,
            AuditEntry {
                org_id: user.org_id,
                actor_id: user.id,
                action: audit::ACTION_WORK_ITEM_UPDATE,
                target_type: audit::TARGET_WORK_ITEM,
                target_id: updated.id,
                project_id: Some(project_id_snap),
                summary: format!("更新 {}：{}", updated.key, changed_labels.join("、")),
                before: Some(JsonValue::Object(before_map)),
                after: Some(JsonValue::Object(after_map)),
            },
        )
        .await;
    }

    // 统一 @ 引用：描述 + 验收标准里的 worksy: token 同步入库并通知
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        project_id_snap,
        crate::entity::entity_reference::SOURCE_WORK_ITEM,
        updated.id,
        &updated.key,
        &format!(
            "{}\n{}",
            updated.description.as_deref().unwrap_or(""),
            updated.acceptance_criteria.as_deref().unwrap_or("")
        ),
    )
    .await;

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

    let wi_key = row.key.clone();
    let wi_title = row.title.clone();
    let wi_project_id = row.project_id;
    let mut am: work_item::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_WORK_ITEM_DELETE,
            target_type: audit::TARGET_WORK_ITEM,
            target_id: id,
            project_id: Some(wi_project_id),
            summary: format!("删除了 {}：{}", wi_key, wi_title),
            before: Some(serde_json::json!({ "key": wi_key, "title": wi_title })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ============ DoD helpers ============

/// 从项目模板（字符串数组）构造一个工作项级的 DoD 检查清单。
/// 模板缺失或解析失败时返回 None，表示该工作项暂无 DoD 约束。
fn build_dod_from_template(template: Option<&JsonValue>) -> Option<JsonValue> {
    let arr = template.and_then(|v| v.as_array())?;
    let items: Vec<JsonValue> = arr
        .iter()
        .filter_map(|v| v.as_str())
        .map(|text| {
            let id = uuid::Uuid::new_v4().to_string();
            serde_json::json!({
                "id": id,
                "text": text,
                "checked": false,
                "checked_by": null,
                "checked_at": null,
            })
        })
        .collect();
    if items.is_empty() {
        None
    } else {
        Some(JsonValue::Array(items))
    }
}

/// 找到第一个未勾选的 DoD 项的文本。None 表示全部完成或无清单。
fn first_unchecked_dod_item(checklist: Option<&JsonValue>) -> Option<String> {
    let arr = checklist.and_then(|v| v.as_array())?;
    for item in arr {
        let checked = item
            .get("checked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !checked {
            return Some(
                item.get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("(未命名 DoD 项)")
                    .to_string(),
            );
        }
    }
    None
}

// ============ 关联提交反查（iter/7 M3） ============

#[derive(Debug, Serialize)]
pub struct LinkedCommitView {
    pub repo_id: i64,
    pub repo_slug: String,
    pub commit_sha: String,
    pub short_sha: String,
    pub message: String,
    pub summary: String,
    pub author_name: String,
    /// commit 时间，+08:00 展示（外部既有事实，非业务时间戳）
    pub committed_at: Option<String>,
    /// commit_links.created_at（关联建立时间）
    pub linked_at: String,
}

/// 同步读取单个 commit 摘要（git2 非 Send，须在 spawn_blocking 内）。
/// 返回 (message, summary, author_name, committed_at_rfc3339)。commit 不存在 → None。
fn read_commit_summary(
    repo_path: &str,
    sha: &str,
) -> Option<(String, String, String, Option<String>)> {
    use chrono::{FixedOffset, TimeZone};
    let repo = git2::Repository::open(repo_path).ok()?;
    let oid = git2::Oid::from_str(sha).ok()?;
    let commit = repo.find_commit(oid).ok()?;
    let message = commit.message().unwrap_or("").to_string();
    let summary = commit.summary().unwrap_or("").to_string();
    let author = commit.author();
    let author_name = author.name().unwrap_or("(unknown)").to_string();
    // +08:00 展示
    let offset = FixedOffset::east_opt(8 * 3600).unwrap();
    let committed_at = offset
        .timestamp_opt(commit.time().seconds(), 0)
        .single()
        .map(|dt| dt.to_rfc3339());
    Some((message, summary, author_name, committed_at))
}

pub async fn list_work_item_commits(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedCommitView>>> {
    // 1) 取工作项 + 权限（任意成员）
    let wi = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    // 2) 反查 commit_links（按建立时间倒序）
    let links = commit_link::Entity::find()
        .filter(commit_link::Column::WorkItemId.eq(id))
        .order_by_desc(commit_link::Column::CreatedAt)
        .all(&state.db)
        .await?;
    if links.is_empty() {
        return Ok(Json(vec![]));
    }

    // 3) 收集涉及的仓库（disk_path + slug），缓存避免重复查
    let mut repo_cache: std::collections::HashMap<i64, repository::Model> =
        std::collections::HashMap::new();
    for l in &links {
        if let std::collections::hash_map::Entry::Vacant(slot) = repo_cache.entry(l.repo_id) {
            if let Some(r) = repository::Entity::find_by_id(l.repo_id)
                .one(&state.db)
                .await?
            {
                slot.insert(r);
            }
        }
    }

    // 4) git2 回填摘要（spawn_blocking）
    let mut views: Vec<LinkedCommitView> = Vec::with_capacity(links.len());
    for l in links {
        let Some(repo) = repo_cache.get(&l.repo_id) else {
            continue; // 仓库已物理缺失，跳过
        };
        let path = repo.disk_path.clone();
        let sha = l.commit_sha.clone();
        let summary_opt = tokio::task::spawn_blocking(move || read_commit_summary(&path, &sha))
            .await
            .ok()
            .flatten();
        let short_sha = l.commit_sha.chars().take(8).collect::<String>();
        let (message, summary, author_name, committed_at) = match summary_opt {
            Some(t) => t,
            None => (String::new(), String::new(), "(unknown)".to_string(), None),
        };
        views.push(LinkedCommitView {
            repo_id: l.repo_id,
            repo_slug: repo.slug.clone(),
            commit_sha: l.commit_sha,
            short_sha,
            message,
            summary,
            author_name,
            committed_at,
            linked_at: l.created_at.to_rfc3339(),
        });
    }
    Ok(Json(views))
}

#[derive(Deserialize, Clone)]
pub struct BatchItem {
    pub r#type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub story_point: Option<i32>,
    /// 仅 bug：{"severity": ...} 等附加字段，原样落 extras（非对象忽略）
    #[serde(default)]
    pub extras: Option<JsonValue>,
}

#[derive(Deserialize)]
pub struct BatchCreateRequest {
    pub parent_id: i64,
    pub items: Vec<BatchItem>,
}

/// 事务内把多条 task/bug 子项挂到父 Story 下：lock project 行连续取号 + 建项。
/// 调用方负责鉴权 + 已取/校验父为 Story。
pub async fn batch_create_children<C: TransactionTrait>(
    db: &C,
    parent: &work_item::Model,
    items: &[BatchItem],
    reporter_id: i64,
) -> ApiResult<Vec<work_item::Model>> {
    for it in items {
        if it.r#type != work_item::TYPE_TASK && it.r#type != work_item::TYPE_BUG {
            return Err(ApiError::BadRequest("子项类型只能是 task 或 bug".into()));
        }
        if !is_valid_parent_type(&it.r#type, Some(parent.r#type.as_str())) {
            return Err(ApiError::BadRequest(format!(
                "{} 不能挂到 {} 下",
                it.r#type, parent.r#type
            )));
        }
        if it.title.trim().is_empty() {
            return Err(ApiError::BadRequest("子项标题不能为空".into()));
        }
        let pr = it.priority.clone().unwrap_or_else(|| "p2".to_string());
        if !is_valid_priority(&pr) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
        if let Some(sp) = it.story_point {
            if !work_item::is_valid_story_point(sp) {
                return Err(ApiError::BadRequest(
                    "故事点取值需为 1/2/3/5/8/13/21".into(),
                ));
            }
        }
    }

    let now = time::now();
    let txn = db.begin().await?;
    // lock project 行，避免并发取号撞 key；软删项目不收子项
    let proj = project::Entity::find_by_id(parent.project_id)
        .filter(project::Column::DeletedAt.is_null())
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let base = proj.next_work_item_seq;
    let proj_key = proj.key.clone();
    let dod_init = build_dod_from_template(proj.dod_template.as_ref());

    let mut created = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let seq = base + i as i64;
        let am = work_item::ActiveModel {
            project_id: Set(parent.project_id),
            parent_id: Set(Some(parent.id)),
            key: Set(format!("{}-{}", proj_key, seq)),
            r#type: Set(it.r#type.clone()),
            title: Set(it.title.clone()),
            description: Set(it.description.clone()),
            status: Set(work_item::STATUS_BACKLOG.to_string()),
            priority: Set(it.priority.clone().unwrap_or_else(|| "p2".to_string())),
            reporter_id: Set(reporter_id),
            story_point: Set(it.story_point),
            dod_checklist: Set(dod_init.clone()),
            extras: Set(it
                .extras
                .clone()
                .filter(|v| v.is_object())
                .unwrap_or_else(|| JsonValue::Object(Default::default()))),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        created.push(am.insert(&txn).await?);
    }

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_work_item_seq = Set(base + items.len() as i64);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;
    txn.commit().await?;
    Ok(created)
}

/// 单批子项上限：prompt 约定 3-8 条，留余量防巨批长事务持锁阻塞全项目取号。
const MAX_BATCH_ITEMS: usize = 50;

pub async fn batch_create_work_items(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<BatchCreateRequest>,
) -> ApiResult<Json<Vec<work_item::Model>>> {
    if body.items.is_empty() {
        return Err(ApiError::BadRequest("items 不能为空".into()));
    }
    if body.items.len() > MAX_BATCH_ITEMS {
        return Err(ApiError::BadRequest(format!(
            "一次最多创建 {MAX_BATCH_ITEMS} 个子项"
        )));
    }
    let parent = work_item::Entity::find_by_id(body.parent_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("父 Story"))?;
    if parent.r#type != work_item::TYPE_STORY {
        return Err(ApiError::BadRequest("只能批量挂到 Story 下".into()));
    }
    ensure_role_in(
        &state.db,
        parent.project_id,
        &user,
        batch_allowed_roles(&body.items),
    )
    .await?;
    let created = batch_create_children(&state.db, &parent, &body.items, user.id).await?;
    // fire-and-forget 审计：一批记一条
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: "work_item_breakdown_batch",
            target_type: audit::TARGET_WORK_ITEM,
            target_id: parent.id,
            project_id: Some(parent.project_id),
            summary: format!(
                "AI 拆解批量创建 {} 个子项挂到 {}",
                created.len(),
                parent.key
            ),
            before: None,
            after: Some(serde_json::json!({
                "keys": created.iter().map(|w| w.key.as_str()).collect::<Vec<_>>(),
            })),
        },
    )
    .await;
    Ok(Json(created))
}

/// 批量建子项的角色门槛对齐单条 create：批内全是 bug 时放行 QA，含 task 则需 DEV 及以上。
fn batch_allowed_roles(items: &[BatchItem]) -> &'static [&'static str] {
    if !items.is_empty() && items.iter().all(|it| it.r#type == work_item::TYPE_BUG) {
        &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA]
    } else {
        &[ROLE_OWNER, ROLE_PM, ROLE_DEV]
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set, Database, DatabaseConnection};
    use serial_test::serial;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn batch_creates_children_with_consecutive_seq() {
        let db = db().await;
        // 全程事务 + 回滚：不在 dev 库留任何测试数据
        let txn = db.begin().await.unwrap();
        let now = time::now();
        let uid: i64 = 1; // boss

        // seed project
        let proj = project::ActiveModel {
            org_id: Set(1),
            key: Set(
                format!("BD{}", &uuid::Uuid::new_v4().simple().to_string()[..4]).to_uppercase(),
            ),
            name: Set("批量拆解测试".into()),
            status: Set("active".into()),
            owner_id: Set(uid),
            next_work_item_seq: Set(1),
            next_test_case_seq: Set(1),
            next_drawing_seq: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .unwrap();
        // seed 父 story
        let story = work_item::ActiveModel {
            project_id: Set(proj.id),
            key: Set(format!("{}-{}", proj.key, 0)),
            r#type: Set("story".into()),
            title: Set("作为用户我要登录".into()),
            status: Set("backlog".into()),
            priority: Set("p2".into()),
            reporter_id: Set(uid),
            extras: Set(serde_json::json!({})),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .unwrap();

        let items = vec![
            BatchItem {
                r#type: "task".into(),
                title: "后端登录接口".into(),
                description: None,
                priority: Some("p1".into()),
                story_point: Some(3),
                extras: None,
            },
            BatchItem {
                r#type: "bug".into(),
                title: "修复验证码过期".into(),
                description: None,
                priority: None,
                story_point: None,
                extras: Some(serde_json::json!({"severity":"high"})),
            },
        ];
        let created = batch_create_children(&txn, &story, &items, uid)
            .await
            .unwrap();
        assert_eq!(created.len(), 2);
        // 都挂在 story 下
        assert!(created.iter().all(|w| w.parent_id == Some(story.id)));
        // key 连续(seq 自父 story 创建后的 next 起算)
        let seqs: Vec<i64> = created
            .iter()
            .map(|w| w.key.rsplit('-').next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(seqs[1] - seqs[0], 1, "取号应连续");
        assert_eq!(created[0].r#type, "task");
        assert_eq!(created[1].r#type, "bug");
        // bug extras 透传 severity
        assert_eq!(
            created[1].extras.get("severity").and_then(|s| s.as_str()),
            Some("high")
        );
        // project.next_work_item_seq 应推进 2
        let p2 = project::Entity::find_by_id(proj.id)
            .one(&txn)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(p2.next_work_item_seq, story_seq_base(&proj) + 2);
        txn.rollback().await.unwrap();
    }

    // 父 story 用固定 key 占位(不走取号)，子项从 proj 初始 next_work_item_seq(=1) 起连续
    fn story_seq_base(_p: &project::Model) -> i64 {
        1
    }

    #[test]
    fn allowed_roles_follow_item_types() {
        let it = |t: &str| BatchItem {
            r#type: t.into(),
            title: "x".into(),
            description: None,
            priority: None,
            story_point: None,
            extras: None,
        };
        // 纯 bug 批 → 放行 QA（对齐单条建 bug）
        assert!(batch_allowed_roles(&[it("bug"), it("bug")]).contains(&ROLE_QA));
        // 含 task → 不放 QA（对齐单条建 task）
        assert!(!batch_allowed_roles(&[it("bug"), it("task")]).contains(&ROLE_QA));
        // 空批（handler 已前置拦截，这里防御性收紧）
        assert!(!batch_allowed_roles(&[]).contains(&ROLE_QA));
    }
}
