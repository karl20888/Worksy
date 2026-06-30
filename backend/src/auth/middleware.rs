use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use sea_orm::EntityTrait;

use crate::{
    entity::user::{self, ROLE_SUPER_ADMIN},
    error::ApiError,
    state::AppState,
};

#[derive(Clone, Debug)]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    pub system_role: String,
    pub org_id: i64,
}

impl CurrentUser {
    pub fn is_super_admin(&self) -> bool {
        self.system_role == ROLE_SUPER_ADMIN
    }
}

#[async_trait]
impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(ApiError::Unauthorized)?;
        let token = header
            .strip_prefix("Bearer ")
            .ok_or(ApiError::Unauthorized)?;
        let claims = super::jwt::verify_token(token, &state.config.jwt_secret)
            .map_err(|_| ApiError::Unauthorized)?;
        let user_id: i64 = claims.sub.parse().map_err(|_| ApiError::Unauthorized)?;

        let user = user::Entity::find_by_id(user_id)
            .one(&state.db)
            .await?
            .ok_or(ApiError::Unauthorized)?;

        if !user.is_active || user.deleted_at.is_some() {
            return Err(ApiError::Unauthorized);
        }

        Ok(CurrentUser {
            id: user.id,
            username: user.username,
            system_role: user.system_role,
            org_id: claims.org_id,
        })
    }
}
