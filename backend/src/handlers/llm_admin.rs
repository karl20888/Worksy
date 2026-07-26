use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::Deserialize;

use crate::auth::middleware::CurrentUser;
use crate::entity::{llm_provider, model_config};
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

#[derive(Deserialize)]
pub struct ProviderInput {
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub protocol: String,
    /// 默认模型：模型绑定时默认带出，可空
    #[serde(default)]
    pub preferred_model: Option<String>,
    pub is_active: bool,
}

/// 供应商响应视图：api_key 永不回传，只给打码提示（对齐 amis-ai api_key_hint）。
#[derive(serde::Serialize)]
pub struct ProviderView {
    pub id: i64,
    pub name: String,
    pub base_url: String,
    pub api_key_hint: String,
    pub protocol: String,
    pub preferred_model: Option<String>,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// key 打码：长度 >4 显示 `****` + 尾 4 位，否则纯 `****`。
fn api_key_hint(key: &str) -> String {
    if key.chars().count() > 4 {
        let tail: String = key
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("****{tail}")
    } else {
        "****".to_string()
    }
}

impl From<llm_provider::Model> for ProviderView {
    fn from(p: llm_provider::Model) -> Self {
        Self {
            id: p.id,
            name: p.name,
            base_url: p.base_url,
            api_key_hint: api_key_hint(&p.api_key),
            protocol: p.protocol,
            preferred_model: p.preferred_model,
            is_active: p.is_active,
            created_at: p.created_at.to_rfc3339(),
            updated_at: p.updated_at.to_rfc3339(),
        }
    }
}

pub async fn list_providers(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<ProviderView>>, ApiError> {
    ensure_admin(&user)?;
    let rows = llm_provider::Entity::find()
        .filter(llm_provider::Column::OrgId.eq(user.org_id))
        .filter(llm_provider::Column::DeletedAt.is_null())
        .order_by_asc(llm_provider::Column::Id)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(ProviderView::from).collect()))
}

pub async fn create_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    ensure_admin(&user)?;
    if !llm_provider::is_valid_protocol(&body.protocol) {
        return Err(ApiError::BadRequest(
            "protocol 必须是 openai 或 anthropic".into(),
        ));
    }
    let now = time::now();
    let m = llm_provider::ActiveModel {
        org_id: Set(user.org_id),
        name: Set(body.name),
        base_url: Set(body.base_url),
        api_key: Set(body.api_key.unwrap_or_default()),
        protocol: Set(body.protocol),
        preferred_model: Set(body.preferred_model.filter(|s| !s.trim().is_empty())),
        is_active: Set(body.is_active),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;
    Ok(Json(m.into()))
}

pub async fn update_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<ProviderView>, ApiError> {
    ensure_admin(&user)?;
    if !llm_provider::is_valid_protocol(&body.protocol) {
        return Err(ApiError::BadRequest("protocol 非法".into()));
    }
    let m = llm_provider::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("供应商不存在"))?;
    let mut am: llm_provider::ActiveModel = m.into();
    am.name = Set(body.name);
    am.base_url = Set(body.base_url);
    am.protocol = Set(body.protocol);
    am.preferred_model = Set(body.preferred_model.filter(|s| !s.trim().is_empty()));
    am.is_active = Set(body.is_active);
    if let Some(k) = body.api_key {
        if !k.is_empty() {
            am.api_key = Set(k);
        }
    }
    am.updated_at = Set(time::now());
    let m = am.update(&state.db).await?;
    Ok(Json(m.into()))
}

pub async fn delete_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    let m = llm_provider::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError::NotFound("供应商不存在"))?;
    let mut am: llm_provider::ActiveModel = m.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct ModelInput {
    pub task_type: String,
    pub provider_id: i64,
    pub model_name: String,
    pub temperature: f32,
    pub max_tokens: Option<i32>,
    pub is_active: bool,
}

async fn ensure_provider_exists(
    db: &sea_orm::DatabaseConnection,
    provider_id: i64,
) -> Result<(), ApiError> {
    let exists = llm_provider::Entity::find_by_id(provider_id)
        .one(db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .is_some();
    if exists {
        Ok(())
    } else {
        Err(ApiError::BadRequest("provider_id 不存在或已停用".into()))
    }
}

pub async fn list_models(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<model_config::Model>>, ApiError> {
    ensure_admin(&user)?;
    let rows = model_config::Entity::find()
        .filter(model_config::Column::OrgId.eq(user.org_id))
        .filter(model_config::Column::DeletedAt.is_null())
        .order_by_asc(model_config::Column::Id)
        .all(&state.db)
        .await?;
    Ok(Json(rows))
}

/// 槽位语义（对齐 amis-ai）：激活某 task_type 配置前，停掉同 org 同类型的其它激活行；
/// partial unique index（model_configs_active_task_uq）兜底并发窗口。
async fn deactivate_slot_others(
    db: &sea_orm::DatabaseConnection,
    org_id: i64,
    task_type: &str,
    except_id: Option<i64>,
) -> Result<(), ApiError> {
    use sea_orm::sea_query::Expr;
    let mut q = model_config::Entity::update_many()
        .col_expr(model_config::Column::IsActive, Expr::value(false))
        .col_expr(model_config::Column::UpdatedAt, Expr::value(time::now()))
        .filter(model_config::Column::OrgId.eq(org_id))
        .filter(model_config::Column::TaskType.eq(task_type))
        .filter(model_config::Column::IsActive.eq(true))
        .filter(model_config::Column::DeletedAt.is_null());
    if let Some(id) = except_id {
        q = q.filter(model_config::Column::Id.ne(id));
    }
    q.exec(db).await?;
    Ok(())
}

pub async fn create_model(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<ModelInput>,
) -> Result<Json<model_config::Model>, ApiError> {
    ensure_admin(&user)?;
    if !model_config::is_valid_task_type(&body.task_type) {
        return Err(ApiError::BadRequest("task_type 非法".into()));
    }
    ensure_provider_exists(&state.db, body.provider_id).await?;
    if body.is_active {
        deactivate_slot_others(&state.db, user.org_id, &body.task_type, None).await?;
    }
    let now = time::now();
    let m = model_config::ActiveModel {
        org_id: Set(user.org_id),
        task_type: Set(body.task_type),
        provider_id: Set(body.provider_id),
        model_name: Set(body.model_name),
        temperature: Set(body.temperature),
        max_tokens: Set(body.max_tokens),
        is_active: Set(body.is_active),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;
    Ok(Json(m))
}

pub async fn update_model(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(body): Json<ModelInput>,
) -> Result<Json<model_config::Model>, ApiError> {
    ensure_admin(&user)?;
    if !model_config::is_valid_task_type(&body.task_type) {
        return Err(ApiError::BadRequest("task_type 非法".into()));
    }
    ensure_provider_exists(&state.db, body.provider_id).await?;
    let m = model_config::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|x| x.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("模型配置不存在"))?;
    if body.is_active {
        deactivate_slot_others(&state.db, user.org_id, &body.task_type, Some(id)).await?;
    }
    let mut am: model_config::ActiveModel = m.into();
    am.task_type = Set(body.task_type);
    am.provider_id = Set(body.provider_id);
    am.model_name = Set(body.model_name);
    am.temperature = Set(body.temperature);
    am.max_tokens = Set(body.max_tokens);
    am.is_active = Set(body.is_active);
    am.updated_at = Set(time::now());
    let m = am.update(&state.db).await?;
    Ok(Json(m))
}

pub async fn delete_model(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    let m = model_config::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .ok_or_else(|| ApiError::NotFound("模型配置不存在"))?;
    let mut am: model_config::ActiveModel = m.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// 拉取供应商的可用模型列表：按协议 GET {base_url}/models（openai Bearer / anthropic x-api-key）。
/// 错误返回对用户友好的描述（不透传供应商错误体，全文只进日志）。
async fn fetch_provider_models(p: &llm_provider::Model) -> Result<Vec<String>, String> {
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();
    let url = format!("{}/models", p.base_url.trim_end_matches('/'));
    let req = match p.protocol.as_str() {
        llm_provider::PROTOCOL_ANTHROPIC => http
            .get(&url)
            .header("x-api-key", &p.api_key)
            .header("anthropic-version", "2023-06-01"),
        _ => http
            .get(&url)
            .header("authorization", format!("Bearer {}", p.api_key)),
    };
    let resp = req.send().await.map_err(|e| format!("连接失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!(status = %st, body = %body, "供应商 /models 返回错误");
        return Err(format!("供应商返回 HTTP {st}"));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("响应解析失败: {e}"))?;
    Ok(parse_models_json(&body))
}

/// 从 /models 响应抠模型 id 列表（openai/anthropic 均为 {"data":[{"id":...}]}）。
fn parse_models_json(body: &serde_json::Value) -> Vec<String> {
    body.get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|v| v.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// 测试连接：免填模型，直接探 /models 端点（对齐 amis-ai）。
/// 注：这两个端点会真的向 base_url 发起出站请求，属于可被滥用的探测面，
/// 因此同样纳入 AI 限流；design_config 只读本地配置不外发，故不设限。
pub async fn test_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    crate::services::rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    let p = llm_provider::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("供应商不存在"))?;
    match fetch_provider_models(&p).await {
        Ok(models) => Ok(Json(serde_json::json!({
            "ok": true,
            "message": format!("连接成功，发现 {} 个模型", models.len()),
        }))),
        Err(e) => Ok(Json(serde_json::json!({ "ok": false, "message": e }))),
    }
}

/// GET /llm/providers/:id/models —— 给前端下拉选模型用。
pub async fn list_provider_models(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    crate::services::rate_limit::ensure_ai_rate(&state, user.org_id, user.id).await?;
    let p = llm_provider::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("供应商不存在"))?;
    match fetch_provider_models(&p).await {
        Ok(models) => Ok(Json(serde_json::json!({ "models": models }))),
        Err(e) => Ok(Json(serde_json::json!({ "models": [], "error": e }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_hint_masks_all_but_tail() {
        assert_eq!(api_key_hint("sk-1234567890abcdef"), "****cdef");
        assert_eq!(api_key_hint("sk-x"), "****");
        assert_eq!(api_key_hint(""), "****");
        // 多字节安全（取的是最后 4 个字符）
        assert_eq!(api_key_hint("密钥密钥密钥"), "****密钥密钥");
    }

    #[test]
    fn parse_models_extracts_ids() {
        let body = serde_json::json!({
            "data": [
                {"id": "gpt-4o", "object": "model"},
                {"id": "/models/qwen3-30b-a3b-instruct-awq"},
                {"object": "model"}
            ]
        });
        assert_eq!(
            parse_models_json(&body),
            vec![
                "gpt-4o".to_string(),
                "/models/qwen3-30b-a3b-instruct-awq".to_string()
            ]
        );
        assert!(parse_models_json(&serde_json::json!({})).is_empty());
        assert!(parse_models_json(&serde_json::json!({"data": "oops"})).is_empty());
    }
}
