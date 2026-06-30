use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
};
use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::{
    auth::{
        jwt,
        middleware::CurrentUser,
        password::{hash_password, verify_password},
    },
    entity::{
        organization, organization_invite, organization_member,
        user::{self, PublicUser, ROLE_MEMBER},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize, Validate)]
pub struct RegisterPayload {
    #[validate(length(min = 3, max = 32))]
    pub username: String,

    #[validate(email)]
    pub email: String,

    #[validate(length(min = 6, max = 64))]
    pub password: String,

    #[validate(length(min = 1, max = 64))]
    pub display_name: String,

    /// "create" 创建组织 | "join" 凭邀请码/开放组织加入 | "personal" 个人使用
    #[serde(default = "default_org_mode")]
    pub org_mode: String,

    /// org_mode="create" 时选填：新组织名称（缺省用用户名）
    #[serde(default)]
    pub org_name: Option<String>,

    /// org_mode="join" 时可选：邀请码（与 org_id 二选一）
    #[serde(default)]
    pub invite_code: Option<String>,

    /// org_mode="join" 时可选：要加入的开放组织 ID（与 invite_code 二选一）
    #[serde(default)]
    pub org_id: Option<i64>,
}

fn default_org_mode() -> String {
    "create".to_string()
}

#[derive(Debug, Deserialize, Validate)]
pub struct LoginPayload {
    /// 用户名或邮箱
    #[validate(length(min = 1))]
    pub account: String,

    #[validate(length(min = 1))]
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: PublicUser,
}

#[derive(Debug, Deserialize)]
pub struct SwitchOrgInput {
    pub org_id: i64,
}

/// 注册开关：查询指定组织的设置；None 表示不检查（create 模式无目标组织，默认放行）。
async fn registration_enabled(state: &AppState, org_id: Option<i64>) -> Result<bool, ApiError> {
    use crate::entity::system_setting;
    let target = match org_id {
        Some(id) => id,
        None => return Ok(true), // create 模式：无目标组织，默认允许
    };
    Ok(system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(target))
        .filter(system_setting::Column::Key.eq(system_setting::KEY_REGISTRATION_ENABLED))
        .one(&state.db)
        .await?
        .and_then(|s| s.value.as_bool())
        .unwrap_or(true))
}

pub async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterPayload>,
) -> ApiResult<Json<AuthResponse>> {
    validate(&payload)?;

    let email = payload.email.trim().to_lowercase();
    let hash =
        hash_password(&payload.password).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();

    match payload.org_mode.as_str() {
        "create" => {
            // create 模式：不需要检查 registration_enabled（新组织，注册应允许）
            let org_name = payload
                .org_name
                .as_deref()
                .unwrap_or(&payload.username); // 缺省用用户名作为组织名
            let org_slug = org_name
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-')
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let org_slug = if org_slug.is_empty() {
                format!("org-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
            } else {
                org_slug
            };

            // 唯一性检查
            let dup_username = user::Entity::find()
                .filter(user::Column::Username.eq(&payload.username))
                .count(&state.db)
                .await?;
            if dup_username > 0 {
                return Err(ApiError::Conflict("用户名已被占用"));
            }
            let dup_email = user::Entity::find()
                .filter(user::Column::Email.eq(&email))
                .count(&state.db)
                .await?;
            if dup_email > 0 {
                return Err(ApiError::Conflict("邮箱已被注册"));
            }

            // 1) 创建组织
            let org = organization::ActiveModel {
                name: Set(org_name.to_string()),
                slug: Set(org_slug),
                join_policy: Set("invite".to_string()),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            let org = org.insert(&state.db).await?;
            let org_id = org.id;

            // 2) 创建用户（org_id 指向新组织）
            let new_user = user::ActiveModel {
                org_id: Set(org_id),
                username: Set(payload.username.clone()),
                email: Set(email.clone()),
                password_hash: Set(hash),
                display_name: Set(payload.display_name.clone()),
                avatar_url: Set(None),
                system_role: Set(ROLE_MEMBER.to_string()),
                is_active: Set(true),
                last_login_at: Set(Some(now)),
                created_at: Set(now),
                updated_at: Set(now),
                deleted_at: Set(None),
                ..Default::default()
            };
            let inserted = new_user.insert(&state.db).await?;

            // 3) organization_members(org_admin)
            organization_member::ActiveModel {
                org_id: Set(org_id),
                user_id: Set(inserted.id),
                org_role: Set(organization_member::ORG_ROLE_ADMIN.to_string()),
                joined_at: Set(now),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;

            // 4) seed 6 个默认角色
            seed_org_roles(&state.db, org_id).await?;

            // 5) 签发 JWT
            let token = jwt::issue(
                inserted.id,
                &inserted.username,
                org_id,
                &state.config.jwt_secret,
                state.config.jwt_expiry_hours,
            )
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

            Ok(Json(AuthResponse {
                token,
                user: PublicUser::from(inserted),
            }))
        }
        "join" => {
            // join 模式：invite_code 与 org_id 二选一
            let invite_code = payload.invite_code.as_deref();
            let org_id_from_payload = payload.org_id;

            if invite_code.is_none() && org_id_from_payload.is_none() {
                return Err(ApiError::BadRequest(
                    "join 模式需提供 invite_code 或 org_id".into(),
                ));
            }

            let org_id: i64;

            // 若提供了 invite_code，优先走邀请码流程
            if let Some(code) = invite_code {
                if code.is_empty() {
                    return Err(ApiError::BadRequest("邀请码不能为空".into()));
                }
                let invite = organization_invite::Entity::find()
                    .filter(organization_invite::Column::Code.eq(code))
                    .one(&state.db)
                    .await?
                    .ok_or(ApiError::BadRequest("邀请码无效或已失效".into()))?;

                // 检查是否过期
                if let Some(expires_at) = invite.expires_at {
                    if expires_at < now {
                        return Err(ApiError::BadRequest("邀请码已过期".into()));
                    }
                }
                // 检查使用次数
                if let Some(max_uses) = invite.max_uses {
                    if invite.use_count >= max_uses {
                        return Err(ApiError::BadRequest("邀请码已用完".into()));
                    }
                }

                org_id = invite.org_id;

                // 检查注册开关
                if !registration_enabled(&state, Some(org_id)).await? {
                    return Err(ApiError::ForbiddenMsg(
                        "该组织的注册功能已关闭，请联系管理员开通账号".into(),
                    ));
                }
            } else {
                // 走 org_id 路径：加入开放组织
                org_id = org_id_from_payload.unwrap();

                let org = organization::Entity::find_by_id(org_id)
                    .one(&state.db)
                    .await?
                    .ok_or(ApiError::BadRequest("组织不存在".into()))?;

                if org.join_policy != "open" {
                    return Err(ApiError::BadRequest(
                        "该组织未开放加入，请使用邀请链接".into(),
                    ));
                }

                // 检查注册开关
                if !registration_enabled(&state, Some(org_id)).await? {
                    return Err(ApiError::ForbiddenMsg(
                        "该组织的注册功能已关闭，请联系管理员开通账号".into(),
                    ));
                }
            }

            // 唯一性检查
            let dup_username = user::Entity::find()
                .filter(user::Column::Username.eq(&payload.username))
                .count(&state.db)
                .await?;
            if dup_username > 0 {
                return Err(ApiError::Conflict("用户名已被占用"));
            }
            let dup_email = user::Entity::find()
                .filter(user::Column::Email.eq(&email))
                .count(&state.db)
                .await?;
            if dup_email > 0 {
                return Err(ApiError::Conflict("邮箱已被注册"));
            }

            // 创建用户
            let new_user = user::ActiveModel {
                org_id: Set(org_id),
                username: Set(payload.username.clone()),
                email: Set(email.clone()),
                password_hash: Set(hash),
                display_name: Set(payload.display_name.clone()),
                avatar_url: Set(None),
                system_role: Set(ROLE_MEMBER.to_string()),
                is_active: Set(true),
                last_login_at: Set(Some(now)),
                created_at: Set(now),
                updated_at: Set(now),
                deleted_at: Set(None),
                ..Default::default()
            };
            let inserted = new_user.insert(&state.db).await?;

            // organization_members(member)
            organization_member::ActiveModel {
                org_id: Set(org_id),
                user_id: Set(inserted.id),
                org_role: Set(organization_member::ORG_ROLE_MEMBER.to_string()),
                joined_at: Set(now),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;

            // 仅邀请码路径需要增加使用次数
            if let Some(code) = invite_code {
                if let Some(invite) = organization_invite::Entity::find()
                    .filter(organization_invite::Column::Code.eq(code))
                    .one(&state.db)
                    .await?
                {
                    let mut inv_am: organization_invite::ActiveModel = invite.into();
                    inv_am.use_count = Set(inv_am.use_count.unwrap() + 1);
                    inv_am.update(&state.db).await?;
                }
            }

            // 签发 JWT
            let token = jwt::issue(
                inserted.id,
                &inserted.username,
                org_id,
                &state.config.jwt_secret,
                state.config.jwt_expiry_hours,
            )
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

            Ok(Json(AuthResponse {
                token,
                user: PublicUser::from(inserted),
            }))
        }
        "personal" => {
            // 个人模式：自动创建 "{display_name}的个人空间"
            let org_name = format!("{}的个人空间", payload.display_name);
            let org_slug = payload
                .display_name
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-')
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let org_slug = if org_slug.is_empty() {
                format!("personal-{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
            } else {
                format!("personal-{}", org_slug)
            };

            // 唯一性检查
            let dup_username = user::Entity::find()
                .filter(user::Column::Username.eq(&payload.username))
                .count(&state.db)
                .await?;
            if dup_username > 0 {
                return Err(ApiError::Conflict("用户名已被占用"));
            }
            let dup_email = user::Entity::find()
                .filter(user::Column::Email.eq(&email))
                .count(&state.db)
                .await?;
            if dup_email > 0 {
                return Err(ApiError::Conflict("邮箱已被注册"));
            }

            // 创建个人组织
            let org = organization::ActiveModel {
                name: Set(org_name),
                slug: Set(org_slug),
                join_policy: Set("invite".to_string()),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            let org = org.insert(&state.db).await?;
            let org_id = org.id;

            // 创建用户（org_id 指向个人组织）
            let new_user = user::ActiveModel {
                org_id: Set(org_id),
                username: Set(payload.username.clone()),
                email: Set(email.clone()),
                password_hash: Set(hash),
                display_name: Set(payload.display_name.clone()),
                avatar_url: Set(None),
                system_role: Set(ROLE_MEMBER.to_string()),
                is_active: Set(true),
                last_login_at: Set(Some(now)),
                created_at: Set(now),
                updated_at: Set(now),
                deleted_at: Set(None),
                ..Default::default()
            };
            let inserted = new_user.insert(&state.db).await?;

            // organization_members(org_admin)
            organization_member::ActiveModel {
                org_id: Set(org_id),
                user_id: Set(inserted.id),
                org_role: Set(organization_member::ORG_ROLE_ADMIN.to_string()),
                joined_at: Set(now),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;

            // seed 默认角色
            seed_org_roles(&state.db, org_id).await?;

            // 签发 JWT
            let token = jwt::issue(
                inserted.id,
                &inserted.username,
                org_id,
                &state.config.jwt_secret,
                state.config.jwt_expiry_hours,
            )
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

            Ok(Json(AuthResponse {
                token,
                user: PublicUser::from(inserted),
            }))
        }
        _ => Err(ApiError::BadRequest(
            "org_mode 必须为 create、join 或 personal".into(),
        )),
    }
}

pub async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> ApiResult<Json<AuthResponse>> {
    validate(&payload)?;

    let user_row = user::Entity::find()
        .filter(
            user::Column::Username
                .eq(&payload.account)
                .or(user::Column::Email.eq(payload.account.trim().to_lowercase())),
        )
        .one(&state.db)
        .await?
        .ok_or(ApiError::BadRequest("账号或密码错误".into()))?;

    if !user_row.is_active || user_row.deleted_at.is_some() {
        return Err(ApiError::Forbidden);
    }
    if !verify_password(&payload.password, &user_row.password_hash) {
        return Err(ApiError::BadRequest("账号或密码错误".into()));
    }

    // 更新 last_login_at
    let id = user_row.id;
    let username = user_row.username.clone();
    let now = time::now();
    let mut am: user::ActiveModel = user_row.clone().into();
    am.last_login_at = Set(Some(now));
    am.updated_at = Set(now);
    let updated = am.update(&state.db).await?;

    // 取用户的主组织（organization_members 里任意一条，或回退到 user.org_id）
    let org_id = organization_member::Entity::find()
        .filter(organization_member::Column::UserId.eq(id))
        .one(&state.db)
        .await?
        .map(|m| m.org_id)
        .unwrap_or(updated.org_id);

    let token = jwt::issue(
        id,
        &username,
        org_id,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    Ok(Json(AuthResponse {
        token,
        user: PublicUser::from(updated),
    }))
}

pub async fn switch_org(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<SwitchOrgInput>,
) -> ApiResult<impl IntoResponse> {
    // 验证用户属于该组织
    let _membership = organization_member::Entity::find()
        .filter(organization_member::Column::OrgId.eq(input.org_id))
        .filter(organization_member::Column::UserId.eq(user.id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::ForbiddenMsg("不属于该组织".into()))?;

    let new_token = jwt::issue(
        user.id,
        &user.username,
        input.org_id,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    Ok(Json(serde_json::json!({ "token": new_token, "org_id": input.org_id })))
}

/// 为一个组织种子 6 个默认角色（幂等：已存在则跳过）。
pub(crate) async fn seed_org_roles(
    db: &sea_orm::DatabaseConnection,
    org_id: i64,
) -> Result<(), ApiError> {
    use crate::entity::role_definition;
    let count = role_definition::Entity::find()
        .filter(role_definition::Column::OrgId.eq(org_id))
        .count(db)
        .await?;
    if count == 0 {
        use role_definition::{default_permissions, DEFAULT_ROLES};
        for (name, display) in DEFAULT_ROLES {
            let perms = default_permissions(name);
            role_definition::ActiveModel {
                org_id: Set(org_id),
                name: Set(display.to_string()),
                description: Set(String::new()),
                is_default: Set(true),
                permissions: Set(serde_json::json!(perms)),
                created_at: Set(time::now()),
                updated_at: Set(time::now()),
                ..Default::default()
            }
            .insert(db)
            .await?;
        }
    }
    Ok(())
}

pub async fn me(
    State(state): State<AppState>,
    current: CurrentUser,
) -> ApiResult<Json<PublicUser>> {
    let user_row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(PublicUser::from(user_row)))
}

#[derive(Debug, Deserialize, Validate)]
pub struct UpdateMePayload {
    #[validate(length(min = 1, max = 64))]
    pub display_name: Option<String>,

    #[validate(email)]
    pub email: Option<String>,

    /// 空字符串 = 清除头像；仅接受本站 /api/uploads/inline/ 前缀，杜绝外链注入
    pub avatar_url: Option<String>,
}

/// 头像地址规范化：空串清除；只放行本站 inline 上传产物。
fn normalize_avatar_url(input: &str) -> Result<Option<String>, ApiError> {
    if input.is_empty() {
        return Ok(None);
    }
    if input.starts_with("/api/uploads/inline/") && !input.contains("..") {
        Ok(Some(input.to_string()))
    } else {
        Err(ApiError::BadRequest("头像地址必须是本站上传的图片".into()))
    }
}

pub async fn update_me(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<UpdateMePayload>,
) -> ApiResult<Json<PublicUser>> {
    validate(&payload)?;
    if payload.display_name.is_none() && payload.email.is_none() && payload.avatar_url.is_none() {
        return Err(ApiError::BadRequest("至少提供一个要修改的字段".into()));
    }
    let row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let email_norm = payload.email.as_deref().map(|e| e.trim().to_lowercase());
    if let Some(email) = &email_norm {
        if email != &row.email {
            let dup = user::Entity::find()
                .filter(user::Column::Email.eq(email))
                .filter(user::Column::Id.ne(current.id))
                .count(&state.db)
                .await?;
            if dup > 0 {
                return Err(ApiError::Conflict("邮箱已被注册"));
            }
        }
    }
    let mut am: user::ActiveModel = row.into();
    if let Some(v) = payload.display_name {
        am.display_name = Set(v);
    }
    if let Some(v) = email_norm {
        am.email = Set(v);
    }
    if let Some(v) = &payload.avatar_url {
        am.avatar_url = Set(normalize_avatar_url(v)?);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(PublicUser::from(updated)))
}

#[derive(Debug, Deserialize, Validate)]
pub struct ChangePasswordPayload {
    #[validate(length(min = 1))]
    pub old_password: String,

    #[validate(length(min = 6, max = 64))]
    pub new_password: String,
}

pub async fn change_password(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<ChangePasswordPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    validate(&payload)?;
    let row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    if !verify_password(&payload.old_password, &row.password_hash) {
        return Err(ApiError::BadRequest("旧密码不正确".into()));
    }
    let hash =
        hash_password(&payload.new_password).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let mut am: user::ActiveModel = row.into();
    am.password_hash = Set(hash);
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
pub struct UpdatePreferencesInput {
    pub key: String,
    pub value: serde_json::Value,
}

pub async fn update_preferences(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(input): Json<UpdatePreferencesInput>,
) -> ApiResult<impl IntoResponse> {
    let user_row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;

    let prefs = user_row.preferences.clone();
    let mut map = prefs
        .as_object()
        .cloned()
        .unwrap_or_default();
    map.insert(input.key, input.value);
    let new_prefs = serde_json::Value::Object(map);

    let mut am: user::ActiveModel = user_row.into();
    am.preferences = Set(new_prefs);
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    Ok(StatusCode::OK)
}

pub(crate) fn validate<T: Validate>(payload: &T) -> ApiResult<()> {
    if let Err(errors) = payload.validate() {
        let fields = errors
            .field_errors()
            .into_iter()
            .map(|(field, errs)| {
                let msg = errs
                    .iter()
                    .map(|e| {
                        e.message
                            .clone()
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| e.code.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                (field.to_string(), msg)
            })
            .collect::<Vec<_>>();
        return Err(ApiError::Validation(fields));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_url_normalization() {
        // 空串 = 清除头像
        assert_eq!(normalize_avatar_url("").unwrap(), None);
        // 本站 inline 前缀放行
        let ok = "/api/uploads/inline/2026/06/abc123-me.png";
        assert_eq!(normalize_avatar_url(ok).unwrap(), Some(ok.to_string()));
        // 外链拒绝
        assert!(normalize_avatar_url("https://evil.com/x.png").is_err());
        // 相对路径逃逸拒绝
        assert!(normalize_avatar_url("/api/uploads/inline/../../etc/passwd").is_err());
        // 非 inline 命名空间拒绝
        assert!(normalize_avatar_url("/api/attachments/1/download").is_err());
    }
}
