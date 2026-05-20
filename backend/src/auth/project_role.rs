use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use crate::{
    auth::middleware::CurrentUser,
    entity::project_member,
    error::{ApiError, ApiResult},
};

/// 加载某用户在某项目的角色字符串；非成员返回 None。
pub async fn load_role(
    db: &DatabaseConnection,
    project_id: i64,
    user_id: i64,
) -> ApiResult<Option<String>> {
    let row = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(user_id))
        .one(db)
        .await?;
    Ok(row.map(|m| m.role))
}

/// 仅要求"是成员或 super_admin"，返回成员角色（super_admin 非成员时返回 None）。
pub async fn ensure_member(
    db: &DatabaseConnection,
    project_id: i64,
    user: &CurrentUser,
) -> ApiResult<Option<String>> {
    let role = load_role(db, project_id, user.id).await?;
    if role.is_none() && !user.is_super_admin() {
        return Err(ApiError::Forbidden);
    }
    Ok(role)
}

/// 要求成员角色在 allowed 列表内；super_admin 直接放行。
pub async fn ensure_role_in(
    db: &DatabaseConnection,
    project_id: i64,
    user: &CurrentUser,
    allowed: &[&str],
) -> ApiResult<()> {
    if user.is_super_admin() {
        return Ok(());
    }
    let role = load_role(db, project_id, user.id).await?;
    match role {
        Some(r) if allowed.contains(&r.as_str()) => Ok(()),
        _ => Err(ApiError::Forbidden),
    }
}
