use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::ensure_perm,
    },
    entity::{
        project,
        project_role_override::{self, Entity as ProEntity},
        role_definition::{self, Entity as RdEntity},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

// ── View ──

#[derive(Debug, Serialize)]
pub struct OverrideView {
    pub id: i64,
    pub project_id: i64,
    pub role_definition_id: i64,
    /// 角色定义名称（join 自 role_definitions）
    pub role_name: String,
    /// 角色定义描述
    pub role_description: String,
    /// 是否为默认角色
    pub is_default: bool,
    /// 模板权限（role_definitions.permissions 原值）
    pub template_permissions: Vec<String>,
    /// 覆盖后的权限（project_role_overrides.permissions；无覆盖则为 null）
    pub overridden_permissions: Option<Vec<String>>,
    pub created_at: String,
    pub updated_at: String,
}

// ── Payload ──

#[derive(Debug, Deserialize)]
pub struct UpsertOverridePayload {
    /// 权限点列表（完全替换模板权限，非合并）
    pub permissions: Vec<String>,
}

// ── Handlers ──

/// GET /api/projects/:id/role-overrides
/// 列出该项目下所有角色覆盖（含角色定义信息）。未覆盖的角色不会出现在列表中。
pub async fn list_overrides(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<OverrideView>>> {
    // 项目存在性检查
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_perm(&state.db, project_id, &user, "project.manage_roles").await?;

    // 查出该项目所有角色覆盖
    let overrides = ProEntity::find()
        .filter(project_role_override::Column::ProjectId.eq(project_id))
        .all(&state.db)
        .await?;

    // 收集对应的 role_definition_id
    let rd_ids: Vec<i64> = overrides.iter().map(|o| o.role_definition_id).collect();
    let role_defs = if rd_ids.is_empty() {
        Vec::new()
    } else {
        RdEntity::find()
            .filter(role_definition::Column::Id.is_in(rd_ids))
            .filter(role_definition::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
    };
    let rd_map: std::collections::HashMap<i64, role_definition::Model> =
        role_defs.into_iter().map(|r| (r.id, r)).collect();

    let result = overrides
        .into_iter()
        .map(|ov| {
            let rd = rd_map.get(&ov.role_definition_id);
            OverrideView {
                id: ov.id,
                project_id: ov.project_id,
                role_definition_id: ov.role_definition_id,
                role_name: rd.map(|r| r.name.clone()).unwrap_or_default(),
                role_description: rd
                    .map(|r| r.description.clone())
                    .unwrap_or_default(),
                is_default: rd.map(|r| r.is_default).unwrap_or(false),
                template_permissions: rd
                    .and_then(|r| serde_json::from_value(r.permissions.clone()).ok())
                    .unwrap_or_default(),
                overridden_permissions: serde_json::from_value(ov.permissions).ok(),
                created_at: ov.created_at.to_rfc3339(),
                updated_at: ov.updated_at.to_rfc3339(),
            }
        })
        .collect();

    Ok(Json(result))
}

/// PUT /api/projects/:id/role-overrides/:role_def_id
/// 创建或更新项目角色覆盖（权限完全替换，非合并）
pub async fn upsert_override(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((project_id, role_def_id)): Path<(i64, i64)>,
    Json(payload): Json<UpsertOverridePayload>,
) -> ApiResult<Json<OverrideView>> {
    // 项目存在性检查
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_perm(&state.db, project_id, &user, "project.manage_roles").await?;

    // 角色定义存在性检查
    let rd = RdEntity::find_by_id(role_def_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("角色定义不存在"))?;

    if payload.permissions.is_empty() {
        return Err(ApiError::BadRequest("权限列表不能为空".into()));
    }

    let now = time::now();
    let permissions_json = serde_json::to_value(&payload.permissions).unwrap_or_default();

    // upsert：先查是否存在，有则更新，无则插入
    let existing = ProEntity::find()
        .filter(project_role_override::Column::ProjectId.eq(project_id))
        .filter(project_role_override::Column::RoleDefinitionId.eq(role_def_id))
        .one(&state.db)
        .await?;

    let ov = if let Some(row) = existing {
        let mut am: project_role_override::ActiveModel = row.into();
        am.permissions = Set(permissions_json);
        am.updated_at = Set(now);
        am.update(&state.db).await?
    } else {
        project_role_override::ActiveModel {
            project_id: Set(project_id),
            role_definition_id: Set(role_def_id),
            permissions: Set(permissions_json),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }
        .insert(&state.db)
        .await?
    };

    let template_permissions: Vec<String> =
        serde_json::from_value(rd.permissions).unwrap_or_default();
    let overridden_permissions: Option<Vec<String>> =
        serde_json::from_value(ov.permissions.clone()).ok();

    Ok(Json(OverrideView {
        id: ov.id,
        project_id: ov.project_id,
        role_definition_id: ov.role_definition_id,
        role_name: rd.name,
        role_description: rd.description,
        is_default: rd.is_default,
        template_permissions,
        overridden_permissions,
        created_at: ov.created_at.to_rfc3339(),
        updated_at: ov.updated_at.to_rfc3339(),
    }))
}

/// DELETE /api/projects/:id/role-overrides/:role_def_id
/// 删除项目角色覆盖，重置为模板权限
pub async fn delete_override(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((project_id, role_def_id)): Path<(i64, i64)>,
) -> ApiResult<Json<serde_json::Value>> {
    // 项目存在性检查
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_perm(&state.db, project_id, &user, "project.manage_roles").await?;

    let ov = ProEntity::find()
        .filter(project_role_override::Column::ProjectId.eq(project_id))
        .filter(project_role_override::Column::RoleDefinitionId.eq(role_def_id))
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError::NotFound("角色覆盖不存在"))?;

    // 硬删除（project_role_overrides 表无软删字段）
    ProEntity::delete_by_id(ov.id).exec(&state.db).await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}
