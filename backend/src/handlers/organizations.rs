//! 组织管理：CRUD + 成员 + 邀请码。
//! 权限：org_admin 可管理成员和邀请；普通成员仅可查看自身所属组织。

use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde::{Deserialize, Serialize};

use crate::{
    auth::middleware::CurrentUser,
    entity::{organization, organization_invite, organization_member},
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

// ── 组织公开视图 ──

#[derive(Debug, Serialize)]
pub struct OrgView {
    pub id: i64,
    pub name: String,
    pub slug: String,
    pub description: String,
    pub join_policy: String,
    pub org_role: String,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
}

/// 开放组织精简视图（注册页展示用，无需登录）
#[derive(Debug, Serialize)]
pub struct OpenOrgView {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub member_count: u64,
}

// ── 成员视图 ──

#[derive(Debug, Serialize)]
pub struct OrgMemberView {
    pub user_id: i64,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub org_role: String,
    pub joined_at: chrono::DateTime<chrono::FixedOffset>,
}

// ── 邀请码视图 ──

#[derive(Debug, Serialize)]
pub struct InviteView {
    pub id: i64,
    pub code: String,
    pub created_by: i64,
    pub expires_at: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub max_uses: Option<i32>,
    pub use_count: i32,
    pub created_at: chrono::DateTime<chrono::FixedOffset>,
}

// ── 请求体 ──

#[derive(Debug, Deserialize)]
pub struct CreateOrgInput {
    pub name: String,
    #[serde(default)]
    pub join_policy: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOrgInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub join_policy: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateInviteInput {
    /// 过期天数（None = 永不过期）
    pub expires_in_days: Option<i32>,
    /// 最大使用次数（None = 无限）
    pub max_uses: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct JoinByInviteInput {
    pub code: String,
}

// ══════════════════════════════════════════════════════════════════════════════
// 组织 CRUD
// ══════════════════════════════════════════════════════════════════════════════

/// GET /organizations —— 当前用户所属的组织列表
pub async fn list_my_orgs(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<OrgView>>> {
    let memberships = organization_member::Entity::find()
        .filter(organization_member::Column::UserId.eq(user.id))
        .all(&state.db)
        .await?;

    let mut orgs = Vec::new();
    for m in memberships {
        if let Some(org) = organization::Entity::find_by_id(m.org_id)
            .one(&state.db)
            .await?
        {
            orgs.push(OrgView {
                id: org.id,
                name: org.name,
                slug: org.slug,
                description: org.description.clone(),
                join_policy: org.join_policy,
                org_role: m.org_role,
                created_at: org.created_at,
            });
        }
    }
    Ok(Json(orgs))
}

/// POST /organizations —— 创建组织（用户自动成为 org_admin）
pub async fn create_org(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<CreateOrgInput>,
) -> ApiResult<Json<OrgView>> {
    if input.name.trim().is_empty() {
        return Err(ApiError::BadRequest("组织名称不能为空".into()));
    }
    let slug = input
        .name
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let slug = if slug.is_empty() {
        format!("org-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
    } else {
        slug
    };

    let now = time::now();
    let join_policy = input
        .join_policy
        .as_deref()
        .unwrap_or("invite")
        .to_string();

    // 创建组织
    let org = organization::ActiveModel {
        name: Set(input.name.clone()),
        slug: Set(slug.clone()),
        join_policy: Set(join_policy.clone()),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    let org = org.insert(&state.db).await?;

    // 创建者自动成为 org_admin
    organization_member::ActiveModel {
        org_id: Set(org.id),
        user_id: Set(user.id),
        org_role: Set(organization_member::ORG_ROLE_ADMIN.to_string()),
        joined_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 种子默认角色
    super::auth::seed_org_roles(&state.db, org.id).await?;

    // "仅邀请"策略：自动生成一个邀请码
    if join_policy == "invite" {
        let code = uuid::Uuid::new_v4().simple().to_string()[..8].to_uppercase();
        organization_invite::ActiveModel {
            org_id: Set(org.id),
            code: Set(code),
            created_by: Set(user.id),
            expires_at: Set(None),  // 永不过期
            max_uses: Set(None),    // 无限使用
            use_count: Set(0),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&state.db)
        .await?;
    }

    Ok(Json(OrgView {
        id: org.id,
        name: org.name,
        slug: org.slug,
        description: org.description,
        join_policy: org.join_policy,
        org_role: organization_member::ORG_ROLE_ADMIN.to_string(),
        created_at: org.created_at,
    }))
}

/// PATCH /organizations/:id —— 更新组织设置（org_admin）
pub async fn update_org(
    State(state): State<AppState>,
    Path(org_id): Path<i64>,
    user: CurrentUser,
    Json(input): Json<UpdateOrgInput>,
) -> ApiResult<Json<OrgView>> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    let org = organization::Entity::find_by_id(org_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("组织"))?;

    let mut am: organization::ActiveModel = org.into();
    if let Some(name) = &input.name {
        if name.trim().is_empty() {
            return Err(ApiError::BadRequest("组织名称不能为空".into()));
        }
        am.name = Set(name.clone());
    }
    if let Some(jp) = &input.join_policy {
        am.join_policy = Set(jp.clone());
    }
    if let Some(desc) = &input.description {
        am.description = Set(desc.clone());
    }
    am.updated_at = Set(time::now());
    let org = am.update(&state.db).await?;

    // 查当前用户在组织中的角色
    let role = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user.id))
        .one(&state.db)
        .await?
        .map(|m| m.org_role)
        .unwrap_or_default();

    Ok(Json(OrgView {
        id: org.id,
        name: org.name,
        slug: org.slug,
        description: org.description,
        join_policy: org.join_policy,
        org_role: role,
        created_at: org.created_at,
    }))
}

// ══════════════════════════════════════════════════════════════════════════════
// 成员管理
// ══════════════════════════════════════════════════════════════════════════════

/// GET /organizations/:id/members —— 成员列表（org_admin）
pub async fn list_members(
    State(state): State<AppState>,
    Path(org_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<OrgMemberView>>> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    let members = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .all(&state.db)
        .await?;

    let mut views = Vec::new();
    for m in members {
        if let Some(u) = crate::entity::user::Entity::find_by_id(m.user_id)
            .one(&state.db)
            .await?
        {
            views.push(OrgMemberView {
                user_id: u.id,
                username: u.username,
                display_name: u.display_name,
                email: u.email,
                org_role: m.org_role,
                joined_at: m.joined_at,
            });
        }
    }
    Ok(Json(views))
}

/// DELETE /organizations/:id/members/:user_id —— 移除成员（org_admin）
pub async fn remove_member(
    State(state): State<AppState>,
    Path((org_id, user_id)): Path<(i64, i64)>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    // 不能移除自己
    if user_id == user.id {
        return Err(ApiError::BadRequest("不能移除自己".into()));
    }

    let target = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("成员"))?;

    organization_member::Entity::delete_by_id(target.id)
        .exec(&state.db)
        .await?;

    Ok(axum::http::StatusCode::OK)
}

#[derive(Debug, Deserialize)]
pub struct UpdateMemberRoleInput {
    pub org_role: String,
}

/// PATCH /organizations/:id/members/:user_id —— 修改成员角色（org_admin）
pub async fn update_member_role(
    State(state): State<AppState>,
    Path((org_id, user_id)): Path<(i64, i64)>,
    user: CurrentUser,
    Json(input): Json<UpdateMemberRoleInput>,
) -> ApiResult<impl IntoResponse> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    if !organization_member::is_valid_org_role(&input.org_role) {
        return Err(ApiError::BadRequest(format!("无效角色: {}", input.org_role)));
    }

    // 不能改自己的角色
    if user_id == user.id {
        return Err(ApiError::BadRequest("不能修改自己的角色".into()));
    }

    let target = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("成员"))?;

    let mut am: organization_member::ActiveModel = target.into();
    am.org_role = Set(input.org_role.clone());
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    Ok(axum::http::StatusCode::OK)
}

// ══════════════════════════════════════════════════════════════════════════════
// 邀请码
// ══════════════════════════════════════════════════════════════════════════════

/// POST /organizations/:id/invites —— 创建邀请码（org_admin）
pub async fn create_invite(
    State(state): State<AppState>,
    Path(org_id): Path<i64>,
    user: CurrentUser,
    Json(input): Json<CreateInviteInput>,
) -> ApiResult<Json<InviteView>> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    let code = format!("INV-{}", uuid::Uuid::new_v4().simple().to_string().to_uppercase());
    let now = time::now();
    let expires_at = input.expires_in_days.map(|d| {
        now + chrono::Duration::days(d as i64)
    });

    let invite = organization_invite::ActiveModel {
        org_id: Set(org_id),
        code: Set(code.clone()),
        created_by: Set(user.id),
        expires_at: Set(expires_at),
        max_uses: Set(input.max_uses),
        use_count: Set(0),
        created_at: Set(now),
        ..Default::default()
    };
    let invite = invite.insert(&state.db).await?;

    Ok(Json(InviteView {
        id: invite.id,
        code: invite.code,
        created_by: invite.created_by,
        expires_at: invite.expires_at,
        max_uses: invite.max_uses,
        use_count: invite.use_count,
        created_at: invite.created_at,
    }))
}

/// GET /organizations/:id/invites —— 列出邀请码（org_admin）
pub async fn list_invites(
    State(state): State<AppState>,
    Path(org_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<InviteView>>> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    let invites = organization_invite::Entity::find()
        .filter(organization_invite::Column::OrgId.eq(org_id))
        .all(&state.db)
        .await?;

    Ok(Json(
        invites
            .into_iter()
            .map(|i| InviteView {
                id: i.id,
                code: i.code,
                created_by: i.created_by,
                expires_at: i.expires_at,
                max_uses: i.max_uses,
                use_count: i.use_count,
                created_at: i.created_at,
            })
            .collect(),
    ))
}

/// DELETE /organizations/:id/invites/:invite_id —— 吊销邀请码（org_admin）
pub async fn delete_invite(
    State(state): State<AppState>,
    Path((org_id, invite_id)): Path<(i64, i64)>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    ensure_org_admin(&state.db, org_id, &user).await?;

    let invite = organization_invite::Entity::find_by_id(invite_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("邀请码"))?;

    if invite.org_id != org_id {
        return Err(ApiError::ForbiddenMsg("邀请码不属于该组织".into()));
    }

    organization_invite::Entity::delete_by_id(invite_id)
        .exec(&state.db)
        .await?;

    Ok(axum::http::StatusCode::OK)
}

/// POST /organizations/join —— 凭邀请码加入组织（已登录用户）
pub async fn join_by_invite(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<JoinByInviteInput>,
) -> ApiResult<impl IntoResponse> {
    let invite = organization_invite::Entity::find()
        .filter(organization_invite::Column::Code.eq(&input.code))
        .one(&state.db)
        .await?
        .ok_or(ApiError::BadRequest("邀请码无效或已失效".into()))?;

    // 检查是否过期
    if let Some(expires_at) = invite.expires_at {
        if expires_at < time::now() {
            return Err(ApiError::BadRequest("邀请码已过期".into()));
        }
    }
    // 检查使用次数
    if let Some(max_uses) = invite.max_uses {
        if invite.use_count >= max_uses {
            return Err(ApiError::BadRequest("邀请码已用完".into()));
        }
    }

    let org_id = invite.org_id;

    // 检查是否已是该组织成员
    let already = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user.id))
        .count(&state.db)
        .await?;
    if already > 0 {
        return Err(ApiError::Conflict("你已是该组织成员"));
    }

    let now = time::now();
    // 加入组织
    organization_member::ActiveModel {
        org_id: Set(org_id),
        user_id: Set(user.id),
        org_role: Set(organization_member::ORG_ROLE_MEMBER.to_string()),
        joined_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 增加使用次数
    let mut inv_am: organization_invite::ActiveModel = invite.into();
    inv_am.use_count = Set(inv_am.use_count.unwrap() + 1);
    inv_am.update(&state.db).await?;

    Ok(Json(serde_json::json!({ "ok": true, "org_id": org_id })))
}

// ══════════════════════════════════════════════════════════════════════════════
// 开放组织（无需邀请码）
// ══════════════════════════════════════════════════════════════════════════════

/// GET /organizations/open —— 列出所有开放加入的组织（公开接口，无需登录）
pub async fn list_open_orgs(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<OpenOrgView>>> {
    let orgs = organization::Entity::find()
        .filter(organization::Column::JoinPolicy.eq("open"))
        .all(&state.db)
        .await?;

    let mut result = Vec::with_capacity(orgs.len());
    for org in orgs {
        let member_count = organization_member::Entity::find()
            .filter(organization_member::Column::OrgId.eq(org.id))
            .count(&state.db)
            .await?;
        result.push(OpenOrgView {
            id: org.id,
            name: org.name,
            description: org.description,
            member_count,
        });
    }

    Ok(Json(result))
}

/// POST /organizations/:id/join-open —— 已登录用户加入开放组织
pub async fn join_open_org(
    State(state): State<AppState>,
    Path(org_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    let org = organization::Entity::find_by_id(org_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::BadRequest("组织不存在".into()))?;

    if org.join_policy != "open" {
        return Err(ApiError::BadRequest(
            "该组织未开放加入，请使用邀请链接".into(),
        ));
    }

    // 检查是否已是该组织成员
    let already = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user.id))
        .count(&state.db)
        .await?;
    if already > 0 {
        return Err(ApiError::Conflict("你已是该组织成员"));
    }

    let now = time::now();
    organization_member::ActiveModel {
        org_id: Set(org_id),
        user_id: Set(user.id),
        org_role: Set(organization_member::ORG_ROLE_MEMBER.to_string()),
        joined_at: Set(now),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true, "org_id": org_id })))
}

/// 邀请信息视图（AcceptInvite 页面展示用，无需登录）
#[derive(Debug, Serialize)]
pub struct InviteInfo {
    pub valid: bool,
    pub org_name: String,
    pub org_id: i64,
    /// 如果无效，说明原因
    pub reason: Option<String>,
}

/// GET /organizations/invite-info?code=XXX —— 查询邀请码信息（公开接口，不消耗邀请码）
pub async fn invite_info(
    State(state): State<AppState>,
    axum::extract::Query(params): axum::extract::Query<InviteInfoParams>,
) -> ApiResult<Json<InviteInfo>> {
    let code = &params.code;
    let now = time::now();

    let invite = match organization_invite::Entity::find()
        .filter(organization_invite::Column::Code.eq(code))
        .one(&state.db)
        .await?
    {
        Some(inv) => inv,
        None => {
            return Ok(Json(InviteInfo {
                valid: false,
                org_name: String::new(),
                org_id: 0,
                reason: Some("邀请码无效或已失效".into()),
            }));
        }
    };

    // 检查过期
    if let Some(expires_at) = invite.expires_at {
        if expires_at < now {
            return Ok(Json(InviteInfo {
                valid: false,
                org_name: String::new(),
                org_id: 0,
                reason: Some("邀请码已过期".into()),
            }));
        }
    }

    // 检查使用次数
    if let Some(max_uses) = invite.max_uses {
        if invite.use_count >= max_uses {
            return Ok(Json(InviteInfo {
                valid: false,
                org_name: String::new(),
                org_id: 0,
                reason: Some("邀请码已用完".into()),
            }));
        }
    }

    // 查组织名
    let org = organization::Entity::find_by_id(invite.org_id)
        .one(&state.db)
        .await?
        .map(|o| o.name)
        .unwrap_or_default();

    Ok(Json(InviteInfo {
        valid: true,
        org_name: org,
        org_id: invite.org_id,
        reason: None,
    }))
}

#[derive(Debug, Deserialize)]
pub struct InviteInfoParams {
    code: String,
}

// ══════════════════════════════════════════════════════════════════════════════
// 内部辅助
// ══════════════════════════════════════════════════════════════════════════════

/// 确保当前用户在指定组织中是 org_admin；super_admin 直接放行。
async fn ensure_org_admin(
    db: &sea_orm::DatabaseConnection,
    org_id: i64,
    user: &CurrentUser,
) -> Result<(), ApiError> {
    if user.is_super_admin() {
        return Ok(());
    }

    let m = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(org_id))
        .filter(organization_member::Column::UserId.eq(user.id))
        .one(db)
        .await?
        .ok_or(ApiError::ForbiddenMsg("不属于该组织".into()))?;

    if m.org_role != organization_member::ORG_ROLE_ADMIN {
        return Err(ApiError::ForbiddenMsg("需要组织管理员权限".into()));
    }
    Ok(())
}
