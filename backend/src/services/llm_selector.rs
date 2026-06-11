//! 任务级 LLM 选择器（精简自 amis-ai）：按 task_type 查活跃 model_config + 关联 provider。
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};

use crate::entity::{llm_provider, model_config};
use crate::error::ApiError;

/// 决策结果，喂给 llm_client。
#[derive(Debug, Clone)]
pub struct LlmDecision {
    pub provider_id: i64,
    pub provider_name: String,
    pub base_url: String,
    pub api_key: String,
    pub protocol: String,
    pub model: String,
    pub temperature: f32,
    pub max_tokens: Option<i32>,
}

/// 工作项起草入口：task_type fallback 链（首版仅 work_item_draft）。
pub async fn select_for_work_item_draft(db: &DatabaseConnection) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, model_config::TASK_WORK_ITEM_DRAFT).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 LLM：请在「系统设置 → LLM 配置」给 task_type=work_item_draft 绑定一个启用的供应商和模型".into(),
    ))
}

/// 需求拆解入口：task_type=work_item_breakdown。
pub async fn select_for_breakdown(db: &DatabaseConnection) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, model_config::TASK_WORK_ITEM_BREAKDOWN).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的拆解 LLM：请在「系统设置 → 模型配置」给 task_type=work_item_breakdown 绑定一个启用的供应商和模型".into(),
    ))
}

/// 取某 task_type 下首个启用配置 + 其启用的供应商。任一缺失/停用 → None。
async fn fetch_default(
    db: &DatabaseConnection,
    task_type: &str,
) -> Result<Option<LlmDecision>, ApiError> {
    let cfg = model_config::Entity::find()
        .filter(model_config::Column::TaskType.eq(task_type))
        .filter(model_config::Column::IsActive.eq(true))
        .filter(model_config::Column::DeletedAt.is_null())
        .one(db)
        .await?;
    let Some(cfg) = cfg else { return Ok(None) };

    let Some(provider) = llm_provider::Entity::find_by_id(cfg.provider_id).one(db).await? else {
        return Ok(None);
    };
    if !provider.is_active || provider.deleted_at.is_some() {
        return Ok(None);
    }

    Ok(Some(LlmDecision {
        provider_id: provider.id,
        provider_name: provider.name,
        base_url: provider.base_url,
        api_key: provider.api_key,
        protocol: provider.protocol,
        model: cfg.model_name,
        temperature: cfg.temperature,
        max_tokens: cfg.max_tokens,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set, Database};
    use serial_test::serial;
    use crate::utils::time;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    #[tokio::test]
    #[serial]
    #[ignore] // 需 docker PG：cargo test -- --ignored
    async fn picks_active_binding() {
        let db = db().await;
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_draft"))
            .exec(&db).await.unwrap();

        let now = time::now();
        let p = llm_provider::ActiveModel {
            org_id: Set(1),
            name: Set(format!("t-{}", uuid::Uuid::new_v4().simple())),
            base_url: Set("https://api.test/v1".into()),
            api_key: Set("sk-x".into()),
            protocol: Set("openai".into()),
            is_active: Set(true),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None),
            ..Default::default()
        }.insert(&db).await.unwrap();
        model_config::ActiveModel {
            org_id: Set(1),
            task_type: Set("work_item_draft".into()),
            provider_id: Set(p.id),
            model_name: Set("gpt-4o-mini".into()),
            temperature: Set(0.7),
            max_tokens: Set(Some(2048)),
            is_active: Set(true),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None),
            ..Default::default()
        }.insert(&db).await.unwrap();

        let d = select_for_work_item_draft(&db).await.unwrap();
        assert_eq!(d.provider_id, p.id);
        assert_eq!(d.model, "gpt-4o-mini");
        assert_eq!(d.protocol, "openai");
    }

    #[tokio::test]
    #[serial]
    #[ignore]
    async fn errors_when_unconfigured() {
        let db = db().await;
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_draft"))
            .exec(&db).await.unwrap();
        assert!(select_for_work_item_draft(&db).await.is_err());
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn breakdown_picks_active_binding() {
        let db = db().await;
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_breakdown"))
            .exec(&db).await.unwrap();
        let now = time::now();
        let p = llm_provider::ActiveModel {
            org_id: Set(1), name: Set(format!("bd-{}", uuid::Uuid::new_v4().simple())),
            base_url: Set("https://api.test/v1".into()), api_key: Set("sk-x".into()),
            protocol: Set("openai".into()), is_active: Set(true),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None), ..Default::default()
        }.insert(&db).await.unwrap();
        model_config::ActiveModel {
            org_id: Set(1), task_type: Set("work_item_breakdown".into()), provider_id: Set(p.id),
            model_name: Set("m1".into()), temperature: Set(0.7), max_tokens: Set(Some(2048)),
            is_active: Set(true), created_at: Set(now), updated_at: Set(now), deleted_at: Set(None), ..Default::default()
        }.insert(&db).await.unwrap();
        let d = select_for_breakdown(&db).await.unwrap();
        assert_eq!(d.provider_id, p.id);
    }
}
