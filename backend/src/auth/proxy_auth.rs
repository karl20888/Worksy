use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use sea_orm::EntityTrait;

use crate::{
    entity::user::{self, ROLE_SUPER_ADMIN},
    error::ApiError,
    state::AppState,
};

/// LLM 代理网关专用提取器：与 `CurrentUser` 同源（同一种 Worksy 登录 JWT），
/// 但额外接受 `x-api-key` 头里的 token——因为 OpenPencil 的 AI SDK 在 anthropic-compatible
/// 协议下把 apiKey 放进 `x-api-key`（openai-compatible 则放 `Authorization: Bearer`）。
///
/// ⚠️ 约定固化：本处 `x-api-key` 承载的是**用户的 Worksy JWT**（前端拿它当 apiKey），
/// 不是上游 provider 的真实密钥。真实 key 由 `llm_proxy` 在出站时注入、永不经由此入站头。
/// TraceLayer 默认不打印请求头；若后续加请求头日志，务必排除 authorization / x-api-key。
/// 若将来引入多类 token（PAT/git token 等），需给 Claims 加 `typ` 字段并在此校验用途。
pub struct ProxyUser {
    pub id: i64,
    pub org_id: i64,
    pub system_role: String,
}

impl ProxyUser {
    pub fn is_super_admin(&self) -> bool {
        self.system_role == ROLE_SUPER_ADMIN
    }
}

#[async_trait]
impl FromRequestParts<AppState> for ProxyUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // 先 Authorization: Bearer（openai SDK），取不到再回退 x-api-key（anthropic SDK）
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
            .map(|s| s.to_string())
            .or_else(|| {
                parts
                    .headers
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string())
            })
            .ok_or(ApiError::Unauthorized)?;

        let claims = crate::auth::jwt::verify_token(&token, &state.config.jwt_secret)
            .map_err(|_| ApiError::Unauthorized)?;
        let user_id: i64 = claims.sub.parse().map_err(|_| ApiError::Unauthorized)?;

        let user = user::Entity::find_by_id(user_id)
            .one(&state.db)
            .await?
            .ok_or(ApiError::Unauthorized)?;

        if !user.is_active || user.deleted_at.is_some() {
            return Err(ApiError::Unauthorized);
        }

        Ok(ProxyUser {
            id: user.id,
            org_id: claims.org_id,
            system_role: user.system_role,
        })
    }
}
