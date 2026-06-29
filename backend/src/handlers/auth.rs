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
    entity::user::{self, PublicUser, ROLE_MEMBER},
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

/// 注册开关（org=1，MVP 单租户）：未设置默认开。读取模式对齐 services/rate_limit.rs。
async fn registration_enabled(state: &AppState) -> Result<bool, ApiError> {
    use crate::entity::system_setting;
    Ok(system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(1_i64))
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

    if !registration_enabled(&state).await? {
        return Err(ApiError::ForbiddenMsg(
            "注册功能已关闭，请联系管理员开通账号".into(),
        ));
    }

    // 唯一性检查（email 统一小写归一，防大小写变体绕过唯一性）
    let email = payload.email.trim().to_lowercase();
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

    let hash =
        hash_password(&payload.password).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();

    let new_user = user::ActiveModel {
        org_id: Set(1),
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
    let token = jwt::issue(
        inserted.id,
        &inserted.username,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    Ok(Json(AuthResponse {
        token,
        user: PublicUser::from(inserted),
    }))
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

    let token = jwt::issue(
        id,
        &username,
        &state.config.jwt_secret,
        state.config.jwt_expiry_hours,
    )
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    Ok(Json(AuthResponse {
        token,
        user: PublicUser::from(updated),
    }))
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
