use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{middleware::CurrentUser, password},
    entity::git_access_token,
    error::{ApiError, ApiResult},
    services::git_pat,
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateTokenPayload {
    pub name: String,
    /// 可选过期时间（RFC3339，带时区）。缺省=永不过期。
    pub expires_at: Option<DateTime<FixedOffset>>,
}

#[derive(Debug, Serialize)]
pub struct TokenView {
    pub id: i64,
    pub name: String,
    pub token_prefix: String,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
}

impl TokenView {
    fn from_model(m: git_access_token::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            token_prefix: m.token_prefix,
            last_used_at: m.last_used_at.map(|t| t.to_rfc3339()),
            expires_at: m.expires_at.map(|t| t.to_rfc3339()),
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

/// 创建响应：额外携带一次性明文 token。
#[derive(Debug, Serialize)]
pub struct CreatedTokenView {
    #[serde(flatten)]
    pub token: TokenView,
    /// 明文，仅本次返回，之后不可再得。
    pub plaintext: String,
}

pub async fn list_tokens(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TokenView>>> {
    let rows = git_access_token::Entity::find()
        .filter(git_access_token::Column::UserId.eq(user.id))
        .filter(git_access_token::Column::DeletedAt.is_null())
        .order_by_desc(git_access_token::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(TokenView::from_model).collect()))
}

pub async fn create_token(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(payload): Json<CreateTokenPayload>,
) -> ApiResult<Json<CreatedTokenView>> {
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(ApiError::BadRequest("令牌名称长度需在 1-255".into()));
    }
    let (plaintext, prefix) = git_pat::generate_token();
    let token_hash =
        password::hash_password(&plaintext).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();
    let am = git_access_token::ActiveModel {
        org_id: Set(user.org_id),
        user_id: Set(user.id),
        name: Set(name.to_string()),
        token_hash: Set(token_hash),
        token_prefix: Set(prefix),
        last_used_at: Set(None),
        expires_at: Set(payload.expires_at),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;
    Ok(Json(CreatedTokenView {
        token: TokenView::from_model(inserted),
        plaintext,
    }))
}

pub async fn delete_token(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = git_access_token::Entity::find_by_id(id)
        .filter(git_access_token::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("令牌"))?;
    if row.user_id != user.id {
        return Err(ApiError::Forbidden);
    }
    let now = time::now();
    let mut am: git_access_token::ActiveModel = row.into();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
