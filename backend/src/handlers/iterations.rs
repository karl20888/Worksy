use axum::{
    extract::{Path, State},
    Json,
};
use chrono::NaiveDate;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        iteration::{
            self, is_valid_status, STATUS_ACTIVE, STATUS_CLOSED, STATUS_PLANNED,
        },
        project,
        project_member::{ROLE_OWNER, ROLE_PM},
        work_item,
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateIterationPayload {
    pub name: String,
    pub goal: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

#[derive(Debug, Deserialize)]
pub struct UpdateIterationPayload {
    pub name: Option<String>,
    pub goal: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize, Default, Clone, Copy)]
pub struct IterationStats {
    pub total_count: u64,
    pub done_count: u64,
    pub total_points: i64,
    pub done_points: i64,
    /// 完成度按故事点；总点数为 0 时回退到工作项数。
    pub progress: f32,
}

#[derive(Debug, Serialize)]
pub struct IterationView {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub status: String,
    pub committed_points_snapshot: Option<i32>,
    pub stats: IterationStats,
    pub created_at: String,
    pub updated_at: String,
}

impl IterationView {
    fn from_model(m: iteration::Model, stats: IterationStats) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            name: m.name,
            goal: m.goal,
            start_date: m.start_date,
            end_date: m.end_date,
            status: m.status,
            committed_points_snapshot: m.committed_points_snapshot,
            stats,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

/// 汇总单个迭代的工作项统计（数量 + 故事点）。
async fn compute_iteration_stats(
    db: &sea_orm::DatabaseConnection,
    iteration_id: i64,
) -> ApiResult<IterationStats> {
    let items = work_item::Entity::find()
        .filter(work_item::Column::IterationId.eq(iteration_id))
        .filter(work_item::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    let mut s = IterationStats::default();
    for it in &items {
        s.total_count += 1;
        let sp = it.story_point.unwrap_or(0) as i64;
        s.total_points += sp;
        if it.status == work_item::STATUS_DONE {
            s.done_count += 1;
            s.done_points += sp;
        }
    }
    s.progress = if s.total_points > 0 {
        (s.done_points as f32) * 100.0 / (s.total_points as f32)
    } else if s.total_count > 0 {
        (s.done_count as f32) * 100.0 / (s.total_count as f32)
    } else {
        0.0
    };
    Ok(s)
}

pub async fn list_iterations(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<IterationView>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let rows = iteration::Entity::find()
        .filter(iteration::Column::ProjectId.eq(project_id))
        .order_by_desc(iteration::Column::StartDate)
        .all(&state.db)
        .await?;
    let mut views = Vec::with_capacity(rows.len());
    for r in rows {
        let stats = compute_iteration_stats(&state.db, r.id).await?;
        views.push(IterationView::from_model(r, stats));
    }
    Ok(Json(views))
}

pub async fn create_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateIterationPayload>,
) -> ApiResult<Json<IterationView>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    if payload.end_date < payload.start_date {
        return Err(ApiError::BadRequest(
            "结束日期不能早于开始日期".into(),
        ));
    }
    if payload.name.trim().is_empty() {
        return Err(ApiError::BadRequest("名称不能为空".into()));
    }

    let now = time::now();
    let am = iteration::ActiveModel {
        project_id: Set(project_id),
        name: Set(payload.name),
        goal: Set(payload.goal),
        start_date: Set(payload.start_date),
        end_date: Set(payload.end_date),
        status: Set(STATUS_PLANNED.to_string()),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ITERATION_CREATE,
            target_type: audit::TARGET_ITERATION,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!(
                "新建迭代「{}」（{} → {}）",
                inserted.name, inserted.start_date, inserted.end_date
            ),
            before: None,
            after: Some(serde_json::json!({
                "name": inserted.name,
                "start": inserted.start_date.to_string(),
                "end": inserted.end_date.to_string(),
            })),
        },
    )
    .await;

    Ok(Json(IterationView::from_model(
        inserted,
        IterationStats::default(),
    )))
}

pub async fn get_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<IterationView>> {
    let row = iteration::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    let stats = compute_iteration_stats(&state.db, row.id).await?;
    Ok(Json(IterationView::from_model(row, stats)))
}

pub async fn update_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateIterationPayload>,
) -> ApiResult<Json<IterationView>> {
    let row = iteration::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let iter_project_id = row.project_id;
    let old_name = row.name.clone();
    let old_status = row.status.clone();
    let mut am: iteration::ActiveModel = row.into();
    if let Some(name) = payload.name {
        if name.trim().is_empty() {
            return Err(ApiError::BadRequest("名称不能为空".into()));
        }
        am.name = Set(name);
    }
    if let Some(goal) = payload.goal {
        am.goal = Set(Some(goal));
    }
    if let Some(start) = payload.start_date {
        am.start_date = Set(start);
    }
    if let Some(end) = payload.end_date {
        am.end_date = Set(end);
    }
    if let Some(status) = payload.status {
        if !is_valid_status(&status) {
            return Err(ApiError::BadRequest("非法的迭代状态".into()));
        }
        am.status = Set(status);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    let summary = if updated.status != old_status {
        format!(
            "把迭代「{}」状态从「{}」改为「{}」",
            updated.name, old_status, updated.status
        )
    } else {
        format!("更新了迭代「{}」", updated.name)
    };
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ITERATION_UPDATE,
            target_type: audit::TARGET_ITERATION,
            target_id: updated.id,
            project_id: Some(iter_project_id),
            summary,
            before: Some(serde_json::json!({
                "name": old_name,
                "status": old_status,
            })),
            after: Some(serde_json::json!({
                "name": updated.name,
                "status": updated.status,
            })),
        },
    )
    .await;

    let stats = compute_iteration_stats(&state.db, updated.id).await?;
    Ok(Json(IterationView::from_model(updated, stats)))
}

/// 显式仪式：把迭代从 planned 推到 active，并回填承诺点数快照（Velocity 用）。
pub async fn start_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<IterationView>> {
    let row = iteration::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    if row.status != STATUS_PLANNED {
        return Err(ApiError::BadRequest(
            "只有处于「规划中」的迭代可以开始".into(),
        ));
    }
    let stats = compute_iteration_stats(&state.db, row.id).await?;
    let snapshot = stats.total_points as i32;
    let iter_project_id = row.project_id;
    let iter_name = row.name.clone();
    let mut am: iteration::ActiveModel = row.into();
    am.status = Set(STATUS_ACTIVE.to_string());
    am.committed_points_snapshot = Set(Some(snapshot));
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ITERATION_UPDATE,
            target_type: audit::TARGET_ITERATION,
            target_id: updated.id,
            project_id: Some(iter_project_id),
            summary: format!(
                "开始迭代「{}」（承诺 {} 故事点）",
                iter_name, snapshot
            ),
            before: Some(serde_json::json!({ "status": "planned" })),
            after: Some(serde_json::json!({
                "status": "active",
                "committed_points_snapshot": snapshot,
            })),
        },
    )
    .await;

    Ok(Json(IterationView::from_model(updated, stats)))
}

/// 显式仪式：关闭迭代（active → closed）。返回未完成工作项数，前端用于提示。
#[derive(Debug, Serialize)]
pub struct CloseIterationResponse {
    pub iteration: IterationView,
    pub unfinished_count: u64,
}

pub async fn close_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<CloseIterationResponse>> {
    let row = iteration::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    if row.status != STATUS_ACTIVE {
        return Err(ApiError::BadRequest(
            "只有处于「进行中」的迭代可以关闭".into(),
        ));
    }
    let stats = compute_iteration_stats(&state.db, row.id).await?;
    let unfinished = stats.total_count.saturating_sub(stats.done_count);
    let iter_project_id = row.project_id;
    let iter_name = row.name.clone();
    let mut am: iteration::ActiveModel = row.into();
    am.status = Set(STATUS_CLOSED.to_string());
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ITERATION_UPDATE,
            target_type: audit::TARGET_ITERATION,
            target_id: updated.id,
            project_id: Some(iter_project_id),
            summary: format!(
                "关闭迭代「{}」（{}/{} 项完成）",
                iter_name, stats.done_count, stats.total_count
            ),
            before: Some(serde_json::json!({ "status": "active" })),
            after: Some(serde_json::json!({
                "status": "closed",
                "done_count": stats.done_count,
                "total_count": stats.total_count,
            })),
        },
    )
    .await;

    Ok(Json(CloseIterationResponse {
        iteration: IterationView::from_model(updated, stats),
        unfinished_count: unfinished,
    }))
}

pub async fn delete_iteration(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = iteration::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let iter_name = row.name.clone();
    let iter_project_id = row.project_id;
    iteration::Entity::delete_by_id(id).exec(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_ITERATION_DELETE,
            target_type: audit::TARGET_ITERATION,
            target_id: id,
            project_id: Some(iter_project_id),
            summary: format!("删除了迭代「{}」", iter_name),
            before: Some(serde_json::json!({ "name": iter_name })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}
