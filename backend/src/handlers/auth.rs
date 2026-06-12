use axum::{extract::State, Json};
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
        .filter(system_setting::Column::OrgId.eq(1))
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

    // 唯一性检查
    let dup_username = user::Entity::find()
        .filter(user::Column::Username.eq(&payload.username))
        .count(&state.db)
        .await?;
    if dup_username > 0 {
        return Err(ApiError::Conflict("用户名已被占用"));
    }
    let dup_email = user::Entity::find()
        .filter(user::Column::Email.eq(&payload.email))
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
        email: Set(payload.email.clone()),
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
                .or(user::Column::Email.eq(&payload.account)),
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

fn validate<T: Validate>(payload: &T) -> ApiResult<()> {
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
