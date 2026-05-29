use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("未登录")]
    Unauthorized,

    #[error("无权访问")]
    Forbidden,

    #[error("资源不存在: {0}")]
    NotFound(&'static str),

    #[error("资源冲突: {0}")]
    Conflict(&'static str),

    #[error("参数错误")]
    Validation(Vec<(String, String)>),

    #[error("请求错误: {0}")]
    BadRequest(String),

    #[error("内部错误")]
    Internal(#[from] anyhow::Error),
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Value>,
}

impl ApiError {
    fn parts(&self) -> (StatusCode, &'static str, Option<Value>) {
        match self {
            ApiError::Unauthorized => (StatusCode::UNAUTHORIZED, "UNAUTHORIZED", None),
            ApiError::Forbidden => (StatusCode::FORBIDDEN, "FORBIDDEN", None),
            ApiError::NotFound(_) => (StatusCode::NOT_FOUND, "NOT_FOUND", None),
            ApiError::Conflict(_) => (StatusCode::CONFLICT, "CONFLICT", None),
            ApiError::Validation(fields) => {
                let details = serde_json::to_value(
                    fields
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect::<Vec<_>>(),
                )
                .ok();
                (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "VALIDATION_FAILED",
                    details,
                )
            }
            ApiError::BadRequest(_) => (StatusCode::BAD_REQUEST, "BAD_REQUEST", None),
            ApiError::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", None),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, details) = self.parts();
        let message = self.to_string();

        if matches!(self, ApiError::Internal(_)) {
            tracing::error!(error = ?self, "internal error");
        }

        let body = ErrorBody {
            code,
            message,
            details,
        };
        (status, Json(body)).into_response()
    }
}

impl From<sea_orm::DbErr> for ApiError {
    fn from(value: sea_orm::DbErr) -> Self {
        ApiError::Internal(anyhow::anyhow!(value))
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
