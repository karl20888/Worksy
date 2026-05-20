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
        iteration::{self, is_valid_status, STATUS_PLANNED},
        project,
        project_member::{ROLE_OWNER, ROLE_PM},
    },
    error::{ApiError, ApiResult},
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

#[derive(Debug, Serialize)]
pub struct IterationView {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub goal: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

impl From<iteration::Model> for IterationView {
    fn from(m: iteration::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            name: m.name,
            goal: m.goal,
            start_date: m.start_date,
            end_date: m.end_date,
            status: m.status,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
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
    Ok(Json(rows.into_iter().map(IterationView::from).collect()))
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
    Ok(Json(IterationView::from(inserted)))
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
    Ok(Json(IterationView::from(row)))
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
    Ok(Json(IterationView::from(updated)))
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

    iteration::Entity::delete_by_id(id).exec(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
