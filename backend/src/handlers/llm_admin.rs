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
    pub is_active: bool,
}

pub async fn list_providers(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<llm_provider::Model>>, ApiError> {
    ensure_admin(&user)?;
    let rows = llm_provider::Entity::find()
        .filter(llm_provider::Column::OrgId.eq(user.org_id))
        .filter(llm_provider::Column::DeletedAt.is_null())
        .order_by_asc(llm_provider::Column::Id)
        .all(&state.db)
        .await?;
    Ok(Json(rows))
}

pub async fn create_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<ProviderInput>,
) -> Result<Json<llm_provider::Model>, ApiError> {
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

pub async fn update_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(body): Json<ProviderInput>,
) -> Result<Json<llm_provider::Model>, ApiError> {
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
    am.is_active = Set(body.is_active);
    if let Some(k) = body.api_key {
        if !k.is_empty() {
            am.api_key = Set(k);
        }
    }
    am.updated_at = Set(time::now());
    let m = am.update(&state.db).await?;
    Ok(Json(m))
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

#[derive(Deserialize)]
pub struct TestInput {
    pub model: String,
}

pub async fn test_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(body): Json<TestInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    ensure_admin(&user)?;
    let p = llm_provider::Entity::find_by_id(id)
        .one(&state.db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("供应商不存在"))?;
    let http = reqwest::Client::new();
    match crate::services::llm_client::probe(
        &http,
        &p.base_url,
        &p.api_key,
        &p.protocol,
        &body.model,
    )
    .await
    {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => Ok(Json(serde_json::json!({ "ok": false, "message": e }))),
    }
}
