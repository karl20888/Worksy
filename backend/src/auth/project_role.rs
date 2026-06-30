use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter};

use crate::{
    auth::middleware::CurrentUser,
    entity::{project_member, project_role_override, role_definition},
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

/// 检查当前用户是否拥有指定权限点。
///
/// super_admin 直接放行。否则查 project_members → role_definition_id →
/// 合并 project_role_overrides（覆盖完全替换模板权限，非合并）→ 检查
/// permission 是否在最终权限集合中。
///
/// 向后兼容：若 member.role_definition_id 为 None（迁移前的旧数据），
/// 以 member.role 字符串匹配 role_definitions 表中 is_default=true 的记录。
pub async fn ensure_perm(
    db: &DatabaseConnection,
    project_id: i64,
    user: &CurrentUser,
    permission: &str,
) -> ApiResult<()> {
    // super_admin 穿透
    if user.is_super_admin() {
        return Ok(());
    }

    // 查成员记录
    let member = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(user.id))
        .one(db)
        .await?;

    let member = match member {
        Some(m) => m,
        None => return Err(ApiError::ForbiddenMsg("你不是项目成员".into())),
    };

    // 从 role_definition_id 获取模板权限；兼容旧 role 字符串
    let role_def_id = match member.role_definition_id {
        Some(id) => id,
        None => {
            // 兼容旧数据：从 role 字符串推断默认角色
            // 旧 role 是英文 key（owner/pm/dev/qa/po/guest），需要翻译成 DB 中的中文 name
            let role_key = member.role.clone();
            let display_name = role_definition::DEFAULT_ROLES
                .iter()
                .find(|(k, _)| *k == role_key)
                .map(|(_, d)| *d)
                .unwrap_or(&role_key); // 不是已知默认角色就用原串
            let rd = role_definition::Entity::find()
                .filter(role_definition::Column::OrgId.eq(user.org_id))
                .filter(role_definition::Column::Name.eq(display_name))
                .filter(role_definition::Column::IsDefault.eq(true))
                .filter(role_definition::Column::DeletedAt.is_null())
                .one(db)
                .await?;
            match rd {
                Some(r) => r.id,
                None => return Err(ApiError::ForbiddenMsg("角色定义不存在".into())),
            }
        }
    };

    // 查模板权限（排除已软删的角色定义）
    let template = role_definition::Entity::find()
        .filter(role_definition::Column::Id.eq(role_def_id))
        .filter(role_definition::Column::DeletedAt.is_null())
        .one(db)
        .await?
        .ok_or_else(|| ApiError::ForbiddenMsg("角色定义不存在".into()))?;

    // 查项目级覆盖
    let override_row = project_role_override::Entity::find()
        .filter(project_role_override::Column::ProjectId.eq(project_id))
        .filter(project_role_override::Column::RoleDefinitionId.eq(role_def_id))
        .one(db)
        .await?;

    // 合并权限集：覆盖的 permissions 完全替换模板权限，非合并
    let perms: Vec<String> = if let Some(ov) = override_row {
        serde_json::from_value(ov.permissions).unwrap_or_default()
    } else {
        serde_json::from_value(template.permissions).unwrap_or_default()
    };

    if perms.iter().any(|p| p == permission) {
        Ok(())
    } else {
        Err(ApiError::ForbiddenMsg(format!("缺少权限: {}", permission)))
    }
}
