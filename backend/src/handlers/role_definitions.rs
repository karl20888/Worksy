use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Deserialize;

use crate::auth::middleware::CurrentUser;
use crate::entity::role_definition::{self, Entity as RdEntity};
use crate::error::ApiError;
use crate::state::AppState;
use crate::utils::time;

fn ensure_admin(user: &CurrentUser) -> Result<(), ApiError> {
    if user.is_super_admin() {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

#[derive(serde::Serialize)]
pub struct RoleDefinitionOut {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub permissions: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<role_definition::Model> for RoleDefinitionOut {
    fn from(m: role_definition::Model) -> Self {
        Self {
            id: m.id,
            org_id: m.org_id,
            name: m.name,
            description: m.description,
            is_default: m.is_default,
            permissions: serde_json::from_value(m.permissions).unwrap_or_default(),
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

/// GET /api/admin/role-definitions
/// 任何已登录用户均可读取角色定义模板（项目 owner/pm 配置角色覆盖时需要），
/// 仅 CUD 操作限制 super_admin。
pub async fn list_role_definitions(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<RoleDefinitionOut>>, ApiError> {
    let rows = RdEntity::find()
        .filter(role_definition::Column::OrgId.eq(user.org_id))
        .filter(role_definition::Column::DeletedAt.is_null())
        .order_by_asc(role_definition::Column::Id)
        .all(&state.db)
        .await?;

    let out: Vec<RoleDefinitionOut> = rows.into_iter().map(|r| r.into()).collect();
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct CreateRoleDefinitionInput {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub permissions: Vec<String>,
}

/// POST /api/admin/role-definitions
pub async fn create_role_definition(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<CreateRoleDefinitionInput>,
) -> Result<Json<RoleDefinitionOut>, ApiError> {
    ensure_admin(&user)?;

    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::BadRequest("名称不能为空".into()));
    }

    let now = time::now();
    let m = role_definition::ActiveModel {
        org_id: Set(user.org_id),
        name: Set(name),
        description: Set(input.description.unwrap_or_default()),
        is_default: Set(false),
        permissions: Set(serde_json::to_value(&input.permissions).unwrap_or_default()),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    Ok(Json(m.into()))
}

#[derive(Deserialize)]
pub struct UpdateRoleDefinitionInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub permissions: Option<Vec<String>>,
}

/// PATCH /api/admin/role-definitions/:id
/// is_default=true 的角色仅允许改权限，不允许改名称
pub async fn update_role_definition(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<UpdateRoleDefinitionInput>,
) -> Result<Json<RoleDefinitionOut>, ApiError> {
    ensure_admin(&user)?;

    let m = RdEntity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("角色定义不存在"))?;

    // is_default 保护：默认角色不可改名
    if m.is_default && input.name.is_some() {
        return Err(ApiError::ForbiddenMsg(
            "默认角色的名称不可修改".into(),
        ));
    }

    let mut am: role_definition::ActiveModel = m.into();

    if let Some(name) = input.name {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(ApiError::BadRequest("名称不能为空".into()));
        }
        am.name = Set(name);
    }

    if let Some(desc) = input.description {
        am.description = Set(desc);
    }

    if let Some(perms) = input.permissions {
        am.permissions = Set(serde_json::to_value(&perms).unwrap_or_default());
    }

    am.updated_at = Set(time::now());
    let m = am.update(&state.db).await?;

    Ok(Json(m.into()))
}

/// DELETE /api/admin/role-definitions/:id
/// is_default=true 的角色禁止删除
pub async fn delete_role_definition(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;

    let m = RdEntity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError::NotFound("角色定义不存在"))?;

    if m.is_default {
        return Err(ApiError::ForbiddenMsg("默认角色不可删除".into()));
    }

    let mut am: role_definition::ActiveModel = m.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}
