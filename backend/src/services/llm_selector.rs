//! 任务级 LLM 选择器（精简自 amis-ai）：按 task_type 查活跃 model_config + 关联 provider。
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};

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
pub async fn select_for_work_item_draft<C: ConnectionTrait>(
    db: &C,
    org_id: i64,
) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_WORK_ITEM_DRAFT).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 LLM：请在「系统设置 → LLM 配置」给 task_type=work_item_draft 绑定一个启用的供应商和模型".into(),
    ))
}

/// 需求拆解入口：task_type=work_item_breakdown。
pub async fn select_for_breakdown<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_WORK_ITEM_BREAKDOWN).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的拆解 LLM：请在「系统设置 → 模型配置」给 task_type=work_item_breakdown 绑定一个启用的供应商和模型".into(),
    ))
}

/// PR AI 摘要入口：task_type=pr_summary。
pub async fn select_for_pr_summary<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_PR_SUMMARY).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 PR 摘要 LLM：请在「系统设置 → 模型配置」给 task_type=pr_summary 绑定一个启用的供应商和模型".into(),
    ))
}

/// 设计 AI 辅助入口：task_type=design_assist。
pub async fn select_for_design_assist<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_DESIGN_ASSIST).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的设计 AI：请在「系统设置 → 模型配置」给 task_type=design_assist 绑定一个启用的供应商和模型".into(),
    ))
}

/// AI 对话聊天入口：task_type=ai_chat。
pub async fn select_for_ai_chat<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_AI_CHAT).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 AI 聊天：请在「系统设置 → 模型配置」给 task_type=ai_chat 绑定一个启用的供应商和模型".into(),
    ))
}

/// AI 图片生成入口：task_type=ai_image。
pub async fn select_for_ai_image<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_AI_IMAGE).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 AI 图片生成：请在「系统设置 → 模型配置」给 task_type=ai_image 绑定一个启用的供应商和模型".into(),
    ))
}

/// AI 视频生成入口：task_type=ai_video。
pub async fn select_for_ai_video<C: ConnectionTrait>(db: &C, org_id: i64) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, org_id, model_config::TASK_AI_VIDEO).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的 AI 视频生成：请在「系统设置 → 模型配置」给 task_type=ai_video 绑定一个启用的供应商和模型".into(),
    ))
}

/// 取某 task_type 下的启用配置 + 其启用的供应商。任一缺失/停用 → None。
/// 多条活跃绑定并存时取 id 最大（最新配置优先），保证选择确定性。
async fn fetch_default<C: ConnectionTrait>(
    db: &C,
    org_id: i64,
    task_type: &str,
) -> Result<Option<LlmDecision>, ApiError> {
    let cfg = model_config::Entity::find()
        .filter(model_config::Column::OrgId.eq(org_id))
        .filter(model_config::Column::TaskType.eq(task_type))
        .filter(model_config::Column::IsActive.eq(true))
        .filter(model_config::Column::DeletedAt.is_null())
        .order_by_desc(model_config::Column::Id)
        .one(db)
        .await?;
    let Some(cfg) = cfg else { return Ok(None) };

    let Some(provider) = llm_provider::Entity::find_by_id(cfg.provider_id)
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    // 纵深防御：绑定串到别的组织的供应商时宁可判"未配置"，也不能把别人的 API key 拿来用
    if provider.org_id != org_id || !provider.is_active || provider.deleted_at.is_some() {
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
    use crate::utils::time;
    use sea_orm::{
        ActiveModelTrait, ActiveValue::Set, Database, DatabaseConnection, TransactionTrait,
    };
    use serial_test::serial;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    /// 在事务里 seed 一对 provider + model_config（最新 id → 被确定性选中），用完回滚不污染库。
    /// 先在事务内停掉同 task_type 的现有激活绑定（回滚自动还原）——
    /// 避免撞槽位唯一索引 model_configs_active_task_uq（每槽位最多 1 条激活）。
    async fn seed_binding<C: ConnectionTrait>(
        conn: &C,
        task_type: &str,
        model_name: &str,
    ) -> llm_provider::Model {
        seed_binding_for_org(conn, 1, task_type, model_name).await
    }

    /// seed_binding 的多租户版：指定 org，用于验证跨 org 隔离。
    async fn seed_binding_for_org<C: ConnectionTrait>(
        conn: &C,
        org_id: i64,
        task_type: &str,
        model_name: &str,
    ) -> llm_provider::Model {
        use sea_orm::sea_query::Expr;
        model_config::Entity::update_many()
            .col_expr(model_config::Column::IsActive, Expr::value(false))
            .filter(model_config::Column::OrgId.eq(org_id))
            .filter(model_config::Column::TaskType.eq(task_type))
            .filter(model_config::Column::IsActive.eq(true))
            .filter(model_config::Column::DeletedAt.is_null())
            .exec(conn)
            .await
            .unwrap();
        let now = time::now();
        let p = llm_provider::ActiveModel {
            org_id: Set(org_id),
            name: Set(format!("t-{}", uuid::Uuid::new_v4().simple())),
            base_url: Set("https://api.test/v1".into()),
            api_key: Set("sk-x".into()),
            protocol: Set("openai".into()),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(conn)
        .await
        .unwrap();
        model_config::ActiveModel {
            org_id: Set(org_id),
            task_type: Set(task_type.into()),
            provider_id: Set(p.id),
            model_name: Set(model_name.into()),
            temperature: Set(0.7),
            max_tokens: Set(Some(2048)),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(conn)
        .await
        .unwrap();
        p
    }

    #[tokio::test]
    #[serial]
    #[ignore] // 需 docker PG：cargo test -- --ignored
    async fn picks_active_binding() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let p = seed_binding(&txn, "work_item_draft", "gpt-4o-mini").await;

        let d = select_for_work_item_draft(&txn, 1).await.unwrap();
        assert_eq!(d.provider_id, p.id, "应确定性选中最新绑定");
        assert_eq!(d.model, "gpt-4o-mini");
        assert_eq!(d.protocol, "openai");
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[serial]
    #[ignore]
    async fn errors_when_unconfigured() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        // 事务内清空该 task_type 绑定（回滚后不影响真实数据）
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_draft"))
            .exec(&txn)
            .await
            .unwrap();
        assert!(select_for_work_item_draft(&txn, 1).await.is_err());
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn breakdown_picks_active_binding() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let p = seed_binding(&txn, "work_item_breakdown", "m1").await;

        let d = select_for_breakdown(&txn, 1).await.unwrap();
        assert_eq!(d.provider_id, p.id);
        assert_eq!(d.model, "m1");
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn never_leaks_other_org_binding() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        // org 1 有自己的绑定；org 2 的绑定后插入（id 更大），不加 org 过滤就会被误选中
        let p1 = seed_binding_for_org(&txn, 1, "ai_chat", "org1-model").await;
        let p2 = seed_binding_for_org(&txn, 2, "ai_chat", "org2-model").await;

        let d = select_for_ai_chat(&txn, 1).await.unwrap();
        assert_eq!(d.provider_id, p1.id, "org1 必须用自己的 provider");
        assert_eq!(d.model, "org1-model");
        assert_ne!(d.provider_id, p2.id, "绝不能串到别的组织的供应商与密钥");
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn errors_when_org_has_no_binding() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        // 只有 org 2 配了，org 99 什么都没有 → 必须报"未配置"，而不是借用 org 2 的
        seed_binding_for_org(&txn, 2, "ai_chat", "org2-model").await;
        assert!(select_for_ai_chat(&txn, 99).await.is_err());
        txn.rollback().await.unwrap();
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn design_picks_active_binding() {
        let db = db().await;
        let txn = db.begin().await.unwrap();
        let p = seed_binding(&txn, "design_assist", "gpt-4o").await;

        let d = select_for_design_assist(&txn, 1).await.unwrap();
        assert_eq!(d.provider_id, p.id);
        assert_eq!(d.model, "gpt-4o");
        txn.rollback().await.unwrap();
    }
}
