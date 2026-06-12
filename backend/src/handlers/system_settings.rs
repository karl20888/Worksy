//! 系统参数管理（super_admin）：通用 KV 读写，key 走白名单。
//! 当前键：ai_rate_limit_per_minute（AI 限流，0=不限流）、registration_enabled（注册开关，缺省开）。

use std::collections::HashMap;

use axum::{extract::State, Json};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;

use crate::auth::middleware::CurrentUser;
use crate::entity::system_setting;
use crate::error::ApiError;
use crate::state::AppState;
use crate::utils::time;

fn ensure_admin(user: &CurrentUser) -> Result<(), ApiError> {
    if user.is_super_admin() {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

/// GET /system-settings —— org 内全部配置（map 形式，未设置的 key 不出现）。
pub async fn list_settings(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<HashMap<String, serde_json::Value>>, ApiError> {
    ensure_admin(&user)?;
    let rows = system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(user.org_id))
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(|r| (r.key, r.value)).collect()))
}

#[derive(Deserialize)]
pub struct PutSettingInput {
    pub key: String,
    pub value: serde_json::Value,
}

/// 各 key 的取值校验：新 key 在此追加分支。
fn validate(key: &str, value: &serde_json::Value) -> Result<(), ApiError> {
    match key {
        system_setting::KEY_AI_RATE_LIMIT_PER_MINUTE => {
            let ok = value.as_i64().is_some_and(|n| (0..=10_000).contains(&n));
            if !ok {
                return Err(ApiError::BadRequest(
                    "ai_rate_limit_per_minute 须为 0~10000 的整数（0=不限流）".into(),
                ));
            }
        }
        system_setting::KEY_REGISTRATION_ENABLED => {
            if !value.is_boolean() {
                return Err(ApiError::BadRequest(
                    "registration_enabled 须为布尔值".into(),
                ));
            }
        }
        _ => unreachable!("白名单已拦"),
    }
    Ok(())
}

/// PUT /system-settings —— 单 key upsert。
pub async fn put_setting(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<PutSettingInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    if !system_setting::is_allowed_key(&body.key) {
        return Err(ApiError::BadRequest(format!("未知配置项：{}", body.key)));
    }
    validate(&body.key, &body.value)?;
    let now = time::now();
    let existing = system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(user.org_id))
        .filter(system_setting::Column::Key.eq(body.key.as_str()))
        .one(&state.db)
        .await?;
    match existing {
        Some(m) => {
            let mut am: system_setting::ActiveModel = m.into();
            am.value = Set(body.value.clone());
            am.updated_at = Set(now);
            am.update(&state.db).await?;
        }
        None => {
            system_setting::ActiveModel {
                org_id: Set(user.org_id),
                key: Set(body.key.clone()),
                value: Set(body.value.clone()),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }
            .insert(&state.db)
            .await?;
        }
    }
    Ok(Json(
        serde_json::json!({ "key": body.key, "value": body.value }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_value_validation() {
        let k = system_setting::KEY_AI_RATE_LIMIT_PER_MINUTE;
        assert!(validate(k, &serde_json::json!(0)).is_ok());
        assert!(validate(k, &serde_json::json!(10)).is_ok());
        assert!(validate(k, &serde_json::json!(10000)).is_ok());
        assert!(validate(k, &serde_json::json!(-1)).is_err());
        assert!(validate(k, &serde_json::json!(10001)).is_err());
        assert!(validate(k, &serde_json::json!("3")).is_err());
        assert!(validate(k, &serde_json::json!(1.5)).is_err());
    }

    #[test]
    fn registration_enabled_value_validation() {
        let k = system_setting::KEY_REGISTRATION_ENABLED;
        assert!(validate(k, &serde_json::json!(true)).is_ok());
        assert!(validate(k, &serde_json::json!(false)).is_ok());
        assert!(validate(k, &serde_json::json!(1)).is_err());
        assert!(validate(k, &serde_json::json!("true")).is_err());
        assert!(validate(k, &serde_json::json!(null)).is_err());
    }
}
