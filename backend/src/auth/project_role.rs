use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter};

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

/// 设计 AI（LLM 代理网关）可用人群门：super_admin 或 至少加入了一个项目的成员。
/// 代理是无 project_id 上下文的透明网关（OpenPencil 的 AI SDK 只发 chat 请求、不带项目），
/// 故以"组织内有项目归属"作粗粒度门槛，挡住孤儿/被移出所有项目的在册账号白嫖真实付费 LLM key——
/// 与其余 AI 入口的 ensure_member 项目维度门同精神（精确到具体 design 的门需前端透传 id，留待后续）。
pub async fn ensure_design_ai_access(
    db: &DatabaseConnection,
    user_id: i64,
    is_super_admin: bool,
) -> ApiResult<()> {
    if is_super_admin {
        return Ok(());
    }
    let memberships = project_member::Entity::find()
        .filter(project_member::Column::UserId.eq(user_id))
        .count(db)
        .await?;
    if memberships > 0 {
        Ok(())
    } else {
        Err(ApiError::ForbiddenMsg(
            "设计 AI 仅对项目成员开放：你尚未加入任何项目，请联系管理员".into(),
        ))
    }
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
