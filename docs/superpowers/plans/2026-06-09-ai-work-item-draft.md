# 工作项 AI 起草 实施计划（iter/8）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 给 Worksy 加「LLM 配置基础设施 + 工作项 AI 流式起草」——用户在 WorkItemDialog 输入一句话，AI 流式生成结构化工作项草稿填表待人审。

**Architecture:** 后端 backend 直连 LLM（不走中转）。两张表 `llm_providers`(双协议 openai/anthropic) + `model_configs`(task_type 绑定) 由 super_admin 在系统设置配置；`llm_selector` 按 task_type 查活跃配置；`llm_client` 双协议流式调用；`ai` handler 走 SSE 把摘要(delta)与结构化结果(result)推前端。前端两个配置页(@/ui 组件库) + WorkItemDialog 内嵌起草区。

**Tech Stack:** Rust + Axum 0.7（SSE） + SeaORM + reqwest 0.12(stream) + PostgreSQL；Vue 3 + `@/ui`(reka-ui + Tailwind v4 自封装组件库) + lucide 图标 + `@microsoft/fetch-event-source`。

> ⚠️ **前端 UI 栈**：项目用自封装 `@/ui`（UiButton/UiInput/UiCard/UiDialog/UiSelect/UiTextarea/UiBadge/UiRadioGroup + toast/confirmDialog/promptDialog），**非 Element Plus**（CLAUDE.md 旧称已过时）。`@/ui` 无 Table 组件 → 列表用「UiCard 循环」模式（参照 `views/settings/GitTokens.vue`）。UiSelect 用 `:options="SelectOption[]"`(={label,value}) + `v-model`；UiDialog 用 `v-model:open` + `title`。

**设计依据:** `docs/superpowers/specs/2026-06-09-ai-work-item-draft-design.md`

**约定提醒（沿用 Worksy 既有模式）:**
- entity：`id: i64` + `org_id: i64` + `created_at/updated_at/deleted_at: DateTime<FixedOffset>`（软删），时间由 `crate::utils::time::now()` 产出。
- 错误：`crate::error::ApiError`（`Forbidden` / `NotFound(String)` / `BadRequest(String)` / `Validation` / `Internal`）；`anyhow` 经 `?` 自动转 `Internal`。
- 权限：`current_user.is_super_admin()`。
- 路由：在 `src/lib.rs` 的 `build_app` 内 `api` Router 上 `.route(...)` 链式挂载。
- handler 签名范式：`async fn h(State(state): State<AppState>, user: CurrentUser, Json(body): Json<Req>) -> Result<Json<Resp>, ApiError>`。

---

## M1 后端：LLM 配置基础设施

### Task 1: `llm_provider` 实体

**Files:**
- Create: `backend/src/entity/llm_provider.rs`
- Modify: `backend/src/entity/mod.rs`

- [ ] **Step 1: 写实体文件（含 protocol 常量 + 校验函数 + 内联测试）**

Create `backend/src/entity/llm_provider.rs`:
```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "llm_providers")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub base_url: String,
    /// 不回前端
    #[serde(skip_serializing)]
    pub api_key: String,
    /// "openai" | "anthropic"
    pub protocol: String,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const PROTOCOL_OPENAI: &str = "openai";
pub const PROTOCOL_ANTHROPIC: &str = "anthropic";
pub const ALL_PROTOCOLS: &[&str] = &[PROTOCOL_OPENAI, PROTOCOL_ANTHROPIC];

pub fn is_valid_protocol(p: &str) -> bool {
    ALL_PROTOCOLS.contains(&p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_validation() {
        assert!(is_valid_protocol("openai"));
        assert!(is_valid_protocol("anthropic"));
        assert!(!is_valid_protocol("gemini"));
        assert!(!is_valid_protocol(""));
    }
}
```

- [ ] **Step 2: 注册到 entity/mod.rs**

In `backend/src/entity/mod.rs`, add (保持字母序，与现有 `pub mod ...;` 风格一致):
```rust
pub mod llm_provider;
```

- [ ] **Step 3: 跑测试验证通过**

Run: `cd backend && cargo test entity::llm_provider`
Expected: PASS（`protocol_validation` 通过；编译无错）

- [ ] **Step 4: Commit**

```bash
git add backend/src/entity/llm_provider.rs backend/src/entity/mod.rs
git commit -m "feat(iter/8:ai): llm_provider 实体(双协议常量+校验)"
```

---

### Task 2: `model_config` 实体

**Files:**
- Create: `backend/src/entity/model_config.rs`
- Modify: `backend/src/entity/mod.rs`

- [ ] **Step 1: 写实体文件（含 task_type 常量 + 内联测试）**

Create `backend/src/entity/model_config.rs`:
```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "model_configs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    /// 首版只有 "work_item_draft"
    pub task_type: String,
    pub provider_id: i64,
    pub model_name: String,
    pub temperature: f32,
    pub max_tokens: Option<i32>,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::llm_provider::Entity",
        from = "Column::ProviderId",
        to = "super::llm_provider::Column::Id"
    )]
    Provider,
}

impl Related<super::llm_provider::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Provider.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub const TASK_WORK_ITEM_DRAFT: &str = "work_item_draft";
pub const ALL_TASK_TYPES: &[&str] = &[TASK_WORK_ITEM_DRAFT];

pub fn is_valid_task_type(t: &str) -> bool {
    ALL_TASK_TYPES.contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_type_validation() {
        assert!(is_valid_task_type("work_item_draft"));
        assert!(!is_valid_task_type("unknown"));
    }
}
```

- [ ] **Step 2: 注册到 entity/mod.rs**

In `backend/src/entity/mod.rs`, add:
```rust
pub mod model_config;
```

- [ ] **Step 3: 跑测试验证通过**

Run: `cd backend && cargo test entity::model_config`
Expected: PASS

- [ ] **Step 4: Commit**

```bash
git add backend/src/entity/model_config.rs backend/src/entity/mod.rs
git commit -m "feat(iter/8:ai): model_config 实体(task_type 绑定 provider)"
```

---

### Task 3: bootstrap 建两张表

**Files:**
- Modify: `backend/src/bootstrap.rs`

- [ ] **Step 1: 在 ensure_schema 的建表区加两个实体**

In `backend/src/bootstrap.rs`，找到 `schema.create_table_from_entity(...)` 调用区（与 `audit_log::Entity` 等并列），追加两行（沿用现有 `use crate::entity::{...}` 导入风格，把 `llm_provider`、`model_config` 加进导入列表）：
```rust
schema.create_table_from_entity(llm_provider::Entity),
schema.create_table_from_entity(model_config::Entity),
```
> 与现有实体同样用 `create_table_from_entity`（幂等：`ensure_schema` 内已有 `IF NOT EXISTS` 包装/忽略已存在错误的处理，沿用之）。不种子数据。

- [ ] **Step 2: 编译验证**

Run: `cd backend && cargo build`
Expected: 编译通过（无 unused import / 类型错误）

- [ ] **Step 3: 启库实跑验证建表**

Run: `docker compose up -d && cd backend && cargo run`（启动后 Ctrl-C）
Expected: 日志无建表报错；可选用 psql 验证 `\dt llm_providers` / `\dt model_configs` 存在。

- [ ] **Step 4: Commit**

```bash
git add backend/src/bootstrap.rs
git commit -m "feat(iter/8:ai): bootstrap 建 llm_providers/model_configs 两表"
```

---

### Task 4: `llm_selector` 服务（task_type → provider+model）

**Files:**
- Create: `backend/src/services/llm_selector.rs`
- Modify: `backend/src/services/mod.rs`

- [ ] **Step 1: 写选择器（含 LlmDecision + 集成测试）**

Create `backend/src/services/llm_selector.rs`:
```rust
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
    use crate::utils::time;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    #[tokio::test]
    #[ignore] // 需 docker PG：cargo test -- --ignored
    async fn picks_active_binding() {
        let db = db().await;
        // 清掉残留 work_item_draft 配置，保证隔离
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
    #[ignore]
    async fn errors_when_unconfigured() {
        let db = db().await;
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_draft"))
            .exec(&db).await.unwrap();
        assert!(select_for_work_item_draft(&db).await.is_err());
    }
}
```

- [ ] **Step 2: 注册 services/mod.rs**

In `backend/src/services/mod.rs`, add:
```rust
pub mod llm_selector;
```

- [ ] **Step 3: 跑集成测试验证（需 docker PG）**

Run: `docker compose up -d && cd backend && cargo test services::llm_selector -- --ignored --nocapture`
Expected: `picks_active_binding`、`errors_when_unconfigured` 均 PASS

- [ ] **Step 4: Commit**

```bash
git add backend/src/services/llm_selector.rs backend/src/services/mod.rs
git commit -m "feat(iter/8:ai): llm_selector(task_type→provider+model)+集成测试"
```

---

### Task 5: `llm_admin` handler — 供应商 CRUD

**Files:**
- Create: `backend/src/handlers/llm_admin.rs`
- Modify: `backend/src/handlers/mod.rs`

- [ ] **Step 1: 写供应商 CRUD handler**

Create `backend/src/handlers/llm_admin.rs`:
```rust
use axum::{extract::{Path, State}, Json};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Deserialize;

use crate::auth::middleware::CurrentUser;
use crate::entity::llm_provider;
use crate::error::ApiError;
use crate::state::AppState;
use crate::utils::time;

fn ensure_admin(user: &CurrentUser) -> Result<(), ApiError> {
    if user.is_super_admin() { Ok(()) } else { Err(ApiError::Forbidden) }
}

#[derive(Deserialize)]
pub struct ProviderInput {
    pub name: String,
    pub base_url: String,
    /// create 必填；update 时为空/None = 保留旧 key（前端不回显 key）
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
    Ok(Json(rows)) // api_key 经 #[serde(skip_serializing)] 不回前端
}

pub async fn create_provider(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<ProviderInput>,
) -> Result<Json<llm_provider::Model>, ApiError> {
    ensure_admin(&user)?;
    if !llm_provider::is_valid_protocol(&body.protocol) {
        return Err(ApiError::BadRequest("protocol 必须是 openai 或 anthropic".into()));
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
        .ok_or_else(|| ApiError::NotFound("供应商不存在".into()))?;
    let mut am: llm_provider::ActiveModel = m.into();
    am.name = Set(body.name);
    am.base_url = Set(body.base_url);
    am.protocol = Set(body.protocol);
    am.is_active = Set(body.is_active);
    if let Some(k) = body.api_key {
        if !k.is_empty() {
            am.api_key = Set(k); // 仅非空时更新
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
        .ok_or_else(|| ApiError::NotFound("供应商不存在".into()))?;
    let mut am: llm_provider::ActiveModel = m.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
```

- [ ] **Step 2: 注册 handlers/mod.rs**

In `backend/src/handlers/mod.rs`, add:
```rust
pub mod llm_admin;
```

- [ ] **Step 3: 编译验证**

Run: `cd backend && cargo build`
Expected: 编译通过（路由未挂，端点暂不可达——Task 7 挂载）

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/llm_admin.rs backend/src/handlers/mod.rs
git commit -m "feat(iter/8:ai): llm_admin 供应商 CRUD(super_admin+protocol 校验+软删)"
```

---

### Task 6: `llm_admin` handler — 模型配置 CRUD

**Files:**
- Modify: `backend/src/handlers/llm_admin.rs`（追加）

- [ ] **Step 1: 追加模型配置 CRUD（含 task_type + provider 存在校验）**

Append to `backend/src/handlers/llm_admin.rs`:
```rust
use crate::entity::model_config;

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
        .ok_or_else(|| ApiError::NotFound("模型配置不存在".into()))?;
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
        .ok_or_else(|| ApiError::NotFound("模型配置不存在".into()))?;
    let mut am: model_config::ActiveModel = m.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
```

- [ ] **Step 2: 编译验证**

Run: `cd backend && cargo build`
Expected: 编译通过

- [ ] **Step 3: Commit**

```bash
git add backend/src/handlers/llm_admin.rs
git commit -m "feat(iter/8:ai): llm_admin 模型配置 CRUD(task_type+provider 校验)"
```

---

### Task 7: 挂载配置后台路由 + 冒烟

**Files:**
- Modify: `backend/src/lib.rs`

- [ ] **Step 1: build_app 内挂 8 个端点**

In `backend/src/lib.rs`，确保顶部已 `use axum::routing::{get, post, patch, delete};`（缺哪个补哪个），在 `api` Router 链上追加：
```rust
        .route(
            "/llm/providers",
            get(handlers::llm_admin::list_providers).post(handlers::llm_admin::create_provider),
        )
        .route(
            "/llm/providers/:id",
            patch(handlers::llm_admin::update_provider).delete(handlers::llm_admin::delete_provider),
        )
        .route(
            "/llm/models",
            get(handlers::llm_admin::list_models).post(handlers::llm_admin::create_model),
        )
        .route(
            "/llm/models/:id",
            patch(handlers::llm_admin::update_model).delete(handlers::llm_admin::delete_model),
        )
```

- [ ] **Step 2: 编译**

Run: `cd backend && cargo build`
Expected: 编译通过

- [ ] **Step 3: 冒烟（启动后端，用 boss 账号验证 CRUD 往返）**

```bash
docker compose up -d && cd backend && cargo run &
# 等就绪后：
TOKEN=$(curl -s -X POST localhost:8080/api/auth/login -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["token"])')
# 建供应商
curl -s -X POST localhost:8080/api/llm/providers -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"name":"DeepSeek","base_url":"https://api.deepseek.com","api_key":"sk-xxx","protocol":"openai","is_active":true}'
# 列表（应见刚建的，且无 api_key 字段）
curl -s localhost:8080/api/llm/providers -H "authorization: Bearer $TOKEN"
```
Expected: 创建返回 200 + provider JSON（无 `api_key`）；列表含该条。非 super_admin token 调用应 403。
> 自动化集成测试可选：参考 `backend/tests/lib_target_smoke.rs` 的 `build_app` 造法补一个 `#[ignore]` in-process CRUD 往返测试。

- [ ] **Step 4: Commit**

```bash
git add backend/src/lib.rs
git commit -m "feat(iter/8:ai): 挂载 /llm/providers /llm/models 配置后台路由"
```

> **M1 后端完成** —— LLM 配置 CRUD + selector 就绪，下一步 M2 前端配置页。

---

## M2 前端：LLM 配置页（`@/ui` 模式，参照 `views/settings/GitTokens.vue`）

### Task 8: `api/llmAdmin.ts`

**Files:**
- Create: `apps/admin/src/api/llmAdmin.ts`

- [ ] **Step 1: 写 provider/model CRUD 封装**

Create `apps/admin/src/api/llmAdmin.ts`:
```ts
import client from './client'

export interface LlmProvider {
  id: number
  name: string
  base_url: string
  protocol: 'openai' | 'anthropic'
  is_active: boolean
  created_at: string
  updated_at: string
}
export interface ProviderInput {
  name: string
  base_url: string
  api_key?: string | null // create 必填；update 留空=保留旧 key
  protocol: 'openai' | 'anthropic'
  is_active: boolean
}
export interface ModelConfig {
  id: number
  task_type: string
  provider_id: number
  model_name: string
  temperature: number
  max_tokens: number | null
  is_active: boolean
}
export interface ModelInput {
  task_type: string
  provider_id: number
  model_name: string
  temperature: number
  max_tokens?: number | null
  is_active: boolean
}

export async function listProviders(): Promise<LlmProvider[]> {
  return (await client.get<LlmProvider[]>('/llm/providers')).data
}
export async function createProvider(input: ProviderInput): Promise<LlmProvider> {
  return (await client.post<LlmProvider>('/llm/providers', input)).data
}
export async function updateProvider(id: number, input: ProviderInput): Promise<LlmProvider> {
  return (await client.patch<LlmProvider>(`/llm/providers/${id}`, input)).data
}
export async function deleteProvider(id: number): Promise<void> {
  await client.delete(`/llm/providers/${id}`)
}
export async function listModels(): Promise<ModelConfig[]> {
  return (await client.get<ModelConfig[]>('/llm/models')).data
}
export async function createModel(input: ModelInput): Promise<ModelConfig> {
  return (await client.post<ModelConfig>('/llm/models', input)).data
}
export async function updateModel(id: number, input: ModelInput): Promise<ModelConfig> {
  return (await client.patch<ModelConfig>(`/llm/models/${id}`, input)).data
}
export async function deleteModel(id: number): Promise<void> {
  await client.delete(`/llm/models/${id}`)
}
```

- [ ] **Step 2: 类型检查**

Run: `cd apps/admin && pnpm type-check`
Expected: 无类型错误（client 单例已存在）

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/api/llmAdmin.ts
git commit -m "feat(iter/8:ai): 前端 api/llmAdmin(provider/model CRUD)"
```

---

### Task 9: `LlmProviders.vue` 供应商管理页

**Files:**
- Create: `apps/admin/src/views/settings/LlmProviders.vue`

- [ ] **Step 1: 写供应商页（UiCard 列表 + UiDialog 编辑表单）**

Create `apps/admin/src/views/settings/LlmProviders.vue`:
```vue
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { Plus, Trash2, Pencil, Cpu } from 'lucide-vue-next'
import {
  UiButton, UiInput, UiCard, UiBadge, UiSelect, UiDialog,
  toast, confirmDialog, type SelectOption,
} from '@/ui'
import {
  listProviders, createProvider, updateProvider, deleteProvider,
  type LlmProvider, type ProviderInput,
} from '@/api/llmAdmin'

const providers = ref<LlmProvider[]>([])
const loading = ref(false)
const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const submitting = ref(false)
const form = ref<ProviderInput>({ name: '', base_url: '', api_key: '', protocol: 'openai', is_active: true })

const PROTOCOL_OPTIONS: SelectOption[] = [
  { label: 'OpenAI 兼容 (DeepSeek/通义/Ollama…)', value: 'openai' },
  { label: 'Anthropic (Claude)', value: 'anthropic' },
]

async function load() {
  loading.value = true
  try { providers.value = await listProviders() } finally { loading.value = false }
}

function openCreate() {
  editingId.value = null
  form.value = { name: '', base_url: '', api_key: '', protocol: 'openai', is_active: true }
  dialogOpen.value = true
}
function openEdit(p: LlmProvider) {
  editingId.value = p.id
  form.value = { name: p.name, base_url: p.base_url, api_key: '', protocol: p.protocol, is_active: p.is_active }
  dialogOpen.value = true
}

async function onSubmit() {
  if (!form.value.name.trim() || !form.value.base_url.trim()) { toast.warning('请填写名称与 Base URL'); return }
  if (editingId.value === null && !form.value.api_key) { toast.warning('新建时必须填写 API Key'); return }
  submitting.value = true
  try {
    if (editingId.value === null) await createProvider(form.value)
    else await updateProvider(editingId.value, form.value)
    dialogOpen.value = false
    await load()
    toast.success('已保存')
  } finally { submitting.value = false }
}

async function onDelete(p: LlmProvider) {
  const ok = await confirmDialog({ title: '删除供应商', message: `确定删除「${p.name}」？绑定它的模型配置会失效。`, confirmText: '删除' })
  if (!ok) return
  await deleteProvider(p.id)
  await load()
  toast.success('已删除')
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Cpu :size="20" class="text-[var(--color-primary)]" />
        <h1 class="text-lg font-semibold text-[var(--color-text)]">LLM 供应商</h1>
      </div>
      <UiButton variant="primary" @click="openCreate"><Plus :size="14" /> 新建供应商</UiButton>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      配置 LLM 服务来源。protocol 决定调用协议：openai 兼容（含本地 Ollama）或 anthropic。
    </p>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="providers.length === 0" class="text-sm text-[var(--color-text-faint)]">还没有供应商。</div>
      <UiCard v-for="p in providers" :key="p.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ p.name }}</span>
              <UiBadge>{{ p.protocol }}</UiBadge>
              <UiBadge v-if="!p.is_active">已停用</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">{{ p.base_url }}</div>
          </div>
          <div class="flex items-center gap-2">
            <UiButton size="sm" variant="outline" @click="openEdit(p)"><Pencil :size="14" /> 编辑</UiButton>
            <UiButton size="sm" variant="danger" @click="onDelete(p)"><Trash2 :size="14" /> 删除</UiButton>
          </div>
        </div>
      </UiCard>
    </div>

    <UiDialog v-model:open="dialogOpen" :title="editingId === null ? '新建供应商' : '编辑供应商'">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">名称</label>
          <UiInput v-model="form.name" placeholder="如 DeepSeek 官方" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">协议</label>
          <UiSelect v-model="form.protocol" :options="PROTOCOL_OPTIONS" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">Base URL</label>
          <UiInput v-model="form.base_url" placeholder="https://api.deepseek.com" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">
            API Key{{ editingId !== null ? '（留空=不修改）' : '' }}
          </label>
          <UiInput v-model="form.api_key" type="password" placeholder="sk-..." />
        </div>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input type="checkbox" v-model="form.is_active" /> 启用
        </label>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSubmit">保存</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
```
> UiDialog 的关闭/底部按钮放内容区底部（不依赖具体 footer slot，与项目其它弹窗用法一致；如 `ui/Dialog.vue` 提供 footer slot 可改用）。

- [ ] **Step 2: 类型检查**

Run: `cd apps/admin && pnpm type-check`
Expected: 无类型错误

- [ ] **Step 3: Commit**（路由入口在 Task 11 一并接）

```bash
git add apps/admin/src/views/settings/LlmProviders.vue
git commit -m "feat(iter/8:ai): 前端 LlmProviders 供应商管理页(@/ui)"
```

---

### Task 10: `ModelConfigs.vue` 模型配置页

**Files:**
- Create: `apps/admin/src/views/settings/ModelConfigs.vue`

- [ ] **Step 1: 写模型配置页（task_type 绑定 provider+model）**

Create `apps/admin/src/views/settings/ModelConfigs.vue`:
```vue
<script setup lang="ts">
import { onMounted, ref, computed } from 'vue'
import { Plus, Trash2, Pencil, Boxes } from 'lucide-vue-next'
import {
  UiButton, UiInput, UiCard, UiBadge, UiSelect, UiDialog,
  toast, confirmDialog, type SelectOption,
} from '@/ui'
import {
  listProviders, listModels, createModel, updateModel, deleteModel,
  type LlmProvider, type ModelConfig, type ModelInput,
} from '@/api/llmAdmin'

const providers = ref<LlmProvider[]>([])
const models = ref<ModelConfig[]>([])
const loading = ref(false)
const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const submitting = ref(false)
const form = ref<ModelInput>({ task_type: 'work_item_draft', provider_id: 0, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true })

const TASK_TYPE_OPTIONS: SelectOption[] = [{ label: '工作项起草 (work_item_draft)', value: 'work_item_draft' }]
const providerOptions = computed<SelectOption[]>(() => providers.value.map((p) => ({ label: `${p.name} (${p.protocol})`, value: p.id })))
const providerName = (id: number) => providers.value.find((p) => p.id === id)?.name ?? `#${id}`

async function load() {
  loading.value = true
  try {
    ;[providers.value, models.value] = await Promise.all([listProviders(), listModels()])
  } finally { loading.value = false }
}

function openCreate() {
  editingId.value = null
  form.value = { task_type: 'work_item_draft', provider_id: providers.value[0]?.id ?? 0, model_name: '', temperature: 0.7, max_tokens: 2048, is_active: true }
  dialogOpen.value = true
}
function openEdit(m: ModelConfig) {
  editingId.value = m.id
  form.value = { task_type: m.task_type, provider_id: m.provider_id, model_name: m.model_name, temperature: m.temperature, max_tokens: m.max_tokens, is_active: m.is_active }
  dialogOpen.value = true
}

async function onSubmit() {
  if (!form.value.provider_id) { toast.warning('请选择供应商'); return }
  if (!form.value.model_name.trim()) { toast.warning('请填写模型名'); return }
  const payload: ModelInput = {
    ...form.value,
    temperature: Number(form.value.temperature),
    max_tokens: form.value.max_tokens == null || `${form.value.max_tokens}` === '' ? null : Number(form.value.max_tokens),
  }
  submitting.value = true
  try {
    if (editingId.value === null) await createModel(payload)
    else await updateModel(editingId.value, payload)
    dialogOpen.value = false
    await load()
    toast.success('已保存')
  } finally { submitting.value = false }
}

async function onDelete(m: ModelConfig) {
  const ok = await confirmDialog({ title: '删除模型配置', message: `确定删除「${m.model_name}」的绑定？`, confirmText: '删除' })
  if (!ok) return
  await deleteModel(m.id)
  await load()
  toast.success('已删除')
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <Boxes :size="20" class="text-[var(--color-primary)]" />
        <h1 class="text-lg font-semibold text-[var(--color-text)]">模型配置</h1>
      </div>
      <UiButton variant="primary" :disabled="providers.length === 0" @click="openCreate"><Plus :size="14" /> 新建绑定</UiButton>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      把「任务类型」绑定到某个供应商的具体模型。工作项 AI 起草使用 task_type=work_item_draft 的启用绑定。
    </p>
    <p v-if="providers.length === 0" class="text-sm text-[var(--color-warning,#b45309)]">请先到「LLM 供应商」创建至少一个供应商。</p>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="models.length === 0" class="text-sm text-[var(--color-text-faint)]">还没有模型绑定。</div>
      <UiCard v-for="m in models" :key="m.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ m.model_name }}</span>
              <UiBadge>{{ m.task_type }}</UiBadge>
              <UiBadge v-if="!m.is_active">已停用</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">
              供应商 {{ providerName(m.provider_id) }} · temp {{ m.temperature }} · max_tokens {{ m.max_tokens ?? '默认' }}
            </div>
          </div>
          <div class="flex items-center gap-2">
            <UiButton size="sm" variant="outline" @click="openEdit(m)"><Pencil :size="14" /> 编辑</UiButton>
            <UiButton size="sm" variant="danger" @click="onDelete(m)"><Trash2 :size="14" /> 删除</UiButton>
          </div>
        </div>
      </UiCard>
    </div>

    <UiDialog v-model:open="dialogOpen" :title="editingId === null ? '新建模型绑定' : '编辑模型绑定'">
      <div class="space-y-3">
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">任务类型</label>
          <UiSelect v-model="form.task_type" :options="TASK_TYPE_OPTIONS" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">供应商</label>
          <UiSelect v-model="form.provider_id" :options="providerOptions" placeholder="选择供应商" />
        </div>
        <div>
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">模型名</label>
          <UiInput v-model="form.model_name" placeholder="如 deepseek-chat / claude-sonnet-4-6" />
        </div>
        <div class="flex gap-3">
          <div class="flex-1">
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">temperature</label>
            <UiInput v-model="form.temperature" type="number" placeholder="0.7" />
          </div>
          <div class="flex-1">
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">max_tokens (可空)</label>
            <UiInput v-model="form.max_tokens" type="number" placeholder="2048" />
          </div>
        </div>
        <label class="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input type="checkbox" v-model="form.is_active" /> 启用
        </label>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="secondary" @click="dialogOpen = false">取消</UiButton>
          <UiButton variant="primary" :loading="submitting" @click="onSubmit">保存</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
```

- [ ] **Step 2: 类型检查**

Run: `cd apps/admin && pnpm type-check`
Expected: 无类型错误

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/views/settings/ModelConfigs.vue
git commit -m "feat(iter/8:ai): 前端 ModelConfigs 模型配置页(@/ui)"
```

---

### Task 11: 路由 + 系统设置入口（super_admin 可见）

**Files:**
- Modify: `apps/admin/src/router/index.ts`
- Modify: 系统设置导航处（参照 GitTokens 入口所在的菜单组件）

- [ ] **Step 1: 注册两条路由**

In `apps/admin/src/router/index.ts`，在 `GitTokens` 路由（`settings/git-tokens`，约 router:62）相邻处，仿照其父级与写法追加：
```ts
import LlmProviders from '@/views/settings/LlmProviders.vue'
import ModelConfigs from '@/views/settings/ModelConfigs.vue'
// ...在与 git-tokens 同级的 children 数组里：
{ path: 'settings/llm-providers', name: 'llm-providers', component: LlmProviders, meta: { requiresSuperAdmin: true } },
{ path: 'settings/llm-models', name: 'llm-models', component: ModelConfigs, meta: { requiresSuperAdmin: true } },
```

- [ ] **Step 2: 守卫 + 入口（super_admin 限制）**

- 若 `router.beforeEach` 已有守卫：补一句——`to.meta.requiresSuperAdmin && !authStore.user?.system_role==='super_admin'` 时 `next({ name: 'home' })`（具体跳转沿用现有失败跳转）。
- 系统设置导航（`apps/admin/src/layouts/DefaultLayout.vue`，GitTokens 入口所在）加两项「LLM 供应商」「模型配置」，用 `v-if="authStore.user?.system_role === 'super_admin'"` 控制可见（参照该文件里 git-tokens 链接的写法）。

- [ ] **Step 3: 类型检查 + 冒烟**

Run: `cd apps/admin && pnpm type-check && pnpm dev`
Expected: 类型通过；以 boss(super_admin) 登录可见并打开两页，能增删改 provider/model；普通成员看不到入口/被守卫拦截。

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/router/index.ts apps/admin/src/layouts/DefaultLayout.vue
git commit -m "feat(iter/8:ai): LLM 配置页路由+系统设置入口(super_admin)"
```

> **M2 完成** —— LLM 配置后台前端可用。下一步 M3：AI 起草后端（llm_client 双协议流式 + ai handler）。

---

## M3 后端：AI 起草（流式核心）

### Task 12: `llm_client` 双协议流式调用

**Files:**
- Modify: `backend/Cargo.toml`（reqwest 加 `stream` feature）
- Create: `backend/src/services/llm_client.rs`
- Modify: `backend/src/services/mod.rs`

- [ ] **Step 1: reqwest 启用 stream feature**

In `backend/Cargo.toml`，把 reqwest 的 features 加上 `"stream"`：
```toml
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "blocking", "json", "stream"] }
```

- [ ] **Step 2: 写 llm_client（纯函数 + stream_chat + 单测）**

Create `backend/src/services/llm_client.rs`:
```rust
//! 双协议（openai 兼容 / anthropic）LLM 流式调用。
//! 纯函数（request_url / request_body / extract_delta）易单测；stream_chat 驱动 reqwest 流。
use crate::entity::llm_provider::{PROTOCOL_ANTHROPIC, PROTOCOL_OPENAI};
use crate::services::llm_selector::LlmDecision;

/// 去掉结尾 `/` 与 `/v1`（anthropic 防 `/v1/v1/messages`）。
fn trim_v1(base: &str) -> String {
    base.trim_end_matches('/')
        .trim_end_matches("/v1")
        .trim_end_matches('/')
        .to_string()
}

/// 约定：openai 兼容的 base_url 填到 `/v1` 为止（如 https://api.deepseek.com/v1）。
pub fn request_url(protocol: &str, base_url: &str) -> String {
    match protocol {
        PROTOCOL_ANTHROPIC => format!("{}/v1/messages", trim_v1(base_url)),
        _ => format!("{}/chat/completions", base_url.trim_end_matches('/')),
    }
}

pub fn request_body(decision: &LlmDecision, system: &str, user: &str) -> serde_json::Value {
    let max = decision.max_tokens.unwrap_or(2048);
    match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => serde_json::json!({
            "model": decision.model,
            "system": system,
            "messages": [{ "role": "user", "content": user }],
            "max_tokens": max,
            "temperature": decision.temperature,
            "stream": true,
        }),
        _ => serde_json::json!({
            "model": decision.model,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": user },
            ],
            "max_tokens": max,
            "temperature": decision.temperature,
            "stream": true,
        }),
    }
}

/// 从一行 SSE 的 `data:` 负载（JSON）提取文本增量。`[DONE]`/非文本事件 → None。
pub fn extract_delta(protocol: &str, data_json: &str) -> Option<String> {
    let s = data_json.trim();
    if s.is_empty() || s == "[DONE]" {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    match protocol {
        // {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}
        PROTOCOL_ANTHROPIC => v.get("delta")?.get("text")?.as_str().map(str::to_string),
        // {"choices":[{"delta":{"content":"x"}}]}
        _ => v.get("choices")?.get(0)?.get("delta")?.get("content")?.as_str().map(str::to_string),
    }
}

/// 发请求并把文本增量逐个送进 tx。自然结束/接收端关闭即返回 Ok。
pub async fn stream_chat(
    http: &reqwest::Client,
    decision: &LlmDecision,
    system: &str,
    user: &str,
    tx: tokio::sync::mpsc::Sender<String>,
) -> Result<(), String> {
    use futures::StreamExt;

    let url = request_url(&decision.protocol, &decision.base_url);
    let body = request_body(decision, system, user);
    let req = http.post(&url).json(&body);
    let req = match decision.protocol.as_str() {
        PROTOCOL_ANTHROPIC => req
            .header("x-api-key", &decision.api_key)
            .header("anthropic-version", "2023-06-01"),
        _ => req.header("authorization", format!("Bearer {}", decision.api_key)),
    };

    let resp = req.send().await.map_err(|e| format!("LLM 请求失败: {e}"))?;
    if !resp.status().is_success() {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        return Err(format!("LLM 返回 {st}: {t}"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("流读取失败: {e}"))?;
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let line = line.trim_end();
            if let Some(data) = line.strip_prefix("data:") {
                if let Some(delta) = extract_delta(&decision.protocol, data) {
                    if tx.send(delta).await.is_err() {
                        return Ok(()); // 接收端已关闭
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_openai_keeps_v1() {
        assert_eq!(request_url("openai", "https://api.deepseek.com/v1"), "https://api.deepseek.com/v1/chat/completions");
    }

    #[test]
    fn url_anthropic_dedups_v1() {
        assert_eq!(request_url("anthropic", "https://api.anthropic.com"), "https://api.anthropic.com/v1/messages");
        assert_eq!(request_url("anthropic", "https://relay.example/v1"), "https://relay.example/v1/messages");
    }

    #[test]
    fn delta_openai() {
        let line = r#"{"choices":[{"delta":{"content":"你好"}}]}"#;
        assert_eq!(extract_delta("openai", line), Some("你好".to_string()));
        assert_eq!(extract_delta("openai", "[DONE]"), None);
        assert_eq!(extract_delta("openai", r#"{"choices":[{"delta":{}}]}"#), None);
    }

    #[test]
    fn delta_anthropic() {
        let line = r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}"#;
        assert_eq!(extract_delta("anthropic", line), Some("Hi".to_string()));
        let start = r#"{"type":"message_start","message":{}}"#;
        assert_eq!(extract_delta("anthropic", start), None);
    }

    #[test]
    fn body_has_stream_and_model() {
        let d = LlmDecision {
            provider_id: 1, provider_name: "x".into(), base_url: "b".into(), api_key: "k".into(),
            protocol: "openai".into(), model: "gpt-4o-mini".into(), temperature: 0.5, max_tokens: Some(1000),
        };
        let b = request_body(&d, "sys", "usr");
        assert_eq!(b["model"], "gpt-4o-mini");
        assert_eq!(b["stream"], true);
        assert_eq!(b["messages"][0]["role"], "system");
    }
}
```

- [ ] **Step 3: 注册 services/mod.rs**

```rust
pub mod llm_client;
```

- [ ] **Step 4: 跑纯函数单测**

Run: `cd backend && cargo test services::llm_client`
Expected: 5 个测试全 PASS（`url_*` / `delta_*` / `body_*`）

- [ ] **Step 5: Commit**

```bash
git add backend/Cargo.toml backend/src/services/llm_client.rs backend/src/services/mod.rs
git commit -m "feat(iter/8:ai): llm_client 双协议流式(纯函数+stream_chat)+单测"
```

---

### Task 13: `ai` handler — 起草 SSE 端点（fence 状态机）

**Files:**
- Create: `backend/src/handlers/ai.rs`
- Modify: `backend/src/handlers/mod.rs`

- [ ] **Step 1: 写起草 handler（draft 结构 + prompt + fence 状态机 + 单测）**

Create `backend/src/handlers/ai.rs`（注意：下方整段是 Rust 代码，`SYSTEM_PROMPT` 内含 ```json 字面是有意的）:
````rust
use std::convert::Infallible;

use axum::{
    extract::State,
    response::sse::{Event, Sse},
    Json,
};
use futures::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::auth::middleware::CurrentUser;
use crate::error::ApiError;
use crate::services::{llm_client, llm_selector};
use crate::state::AppState;

const SYSTEM_PROMPT: &str = r#"你是 Worksy 敏捷工作台的「工作项起草助手」。根据用户一句话，产出一个结构良好的工作项。

类型(type)三选一：
- story：用户故事/需求（顶层，描述"作为…我想要…以便…"）
- task：开发任务
- bug：缺陷

输出规则：
1. 先用一两句中文自然语言摘要，说明你将创建什么工作项。
2. 再输出一个 ```json 代码块，字段：type / title(≤30字) / description(markdown) / priority(p0-p3，默认 p2) / acceptance_criteria(Given-When-Then，story 必填) / story_point(1/2/3/5/8/13/21 之一，可选) / extras(仅 bug：{severity, reproduce_steps})。
3. 全程中文。只输出"摘要 + json"，不要多余解释。"#;

#[derive(Deserialize)]
pub struct DraftRequest {
    pub input: String,
    pub project_id: i64,
    #[serde(default)]
    pub r#type: Option<String>,
}

/// AI 起草输出（对齐 work_items；前端据此填表）。
#[derive(Serialize, Deserialize)]
pub struct WorkItemDraft {
    #[serde(rename = "type")]
    pub item_type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub acceptance_criteria: Option<String>,
    #[serde(default)]
    pub story_point: Option<serde_json::Value>,
    #[serde(default)]
    pub extras: Option<serde_json::Value>,
}

/// 抠出 ```json ... ``` 之间内容。
fn extract_json_fence(s: &str) -> Option<String> {
    let start = s.find("```json")? + "```json".len();
    let rest = &s[start..];
    let end = rest.find("```")?;
    Some(rest[..end].trim().to_string())
}

pub async fn work_item_draft(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<DraftRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // 前置权限：项目成员（与"创建工作项"同一道门——work_items.rs:159 同款 ensure_member）
    crate::auth::project_role::ensure_member(&state.db, body.project_id, &user).await?;
    // user 不会被 move 进 spawn，先取出审计要用的字段
    let actor_id = user.id;
    let org_id = user.org_id;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        // 1. 选模型
        let decision = match llm_selector::select_for_work_item_draft(&state.db).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(Ok(Event::default().event("error").data(e.to_string()))).await;
                return;
            }
        };

        // 2. 构造 user 消息（项目名上下文 + 可选类型提示）
        let project_name = crate::entity::project::Entity::find_by_id(body.project_id)
            .one(&state.db).await.ok().flatten().map(|p| p.name).unwrap_or_default();
        let type_hint = body.r#type.as_deref().map(|t| format!("（用户已指定类型：{t}）")).unwrap_or_default();
        let user_msg = format!("项目：{project_name}{type_hint}\n需求描述：{}", body.input);

        // 3. 起 LLM token 流（独立任务，token 经 channel 回流）
        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let http = reqwest::Client::new(); // 首版每次新建；可优化为 AppState 共享 client
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ = llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT, &umsg, tok_tx).await;
        });

        // 4. fence 状态机：累积全文，仅把 ```json 之前的摘要增量发 delta
        let mut full = String::new();
        let mut sent = 0usize;
        while let Some(tok) = tok_rx.recv().await {
            full.push_str(&tok);
            let summary_end = full.find("```json").unwrap_or(full.len());
            if summary_end > sent {
                let piece = full[sent..summary_end].to_string();
                sent = summary_end;
                let _ = tx.send(Ok(Event::default().event("delta").data(piece))).await;
            }
        }

        // 5. 抠 json 解析 → result / error
        match extract_json_fence(&full).and_then(|j| serde_json::from_str::<WorkItemDraft>(&j).ok()) {
            Some(draft) => {
                let ev = Event::default()
                    .event("result")
                    .json_data(&draft)
                    .unwrap_or_else(|_| Event::default().event("error").data("结果序列化失败"));
                let _ = tx.send(Ok(ev)).await;
                // 6. fire-and-forget 审计（AuditEntry 签名见 services/audit.rs）
                crate::services::audit::log(
                    &state.db,
                    crate::services::audit::AuditEntry {
                        org_id,
                        actor_id,
                        action: "ai_work_item_draft",
                        target_type: "project",
                        target_id: body.project_id,
                        project_id: Some(body.project_id),
                        summary: format!("AI 起草：{}", body.input.chars().take(50).collect::<String>()),
                        before: None,
                        after: None,
                    },
                )
                .await;
            }
            None => {
                let _ = tx.send(Ok(Event::default().event("error").data("AI 输出解析失败，请重试"))).await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_extraction() {
        let s = "好的，这是一个登录任务。\n```json\n{\"type\":\"task\",\"title\":\"x\"}\n```";
        assert_eq!(extract_json_fence(s).as_deref(), Some("{\"type\":\"task\",\"title\":\"x\"}"));
        assert_eq!(extract_json_fence("没有围栏"), None);
    }

    #[test]
    fn draft_parses() {
        let j = r#"{"type":"bug","title":"登录崩溃","priority":"p1","extras":{"severity":"high"}}"#;
        let d: WorkItemDraft = serde_json::from_str(j).unwrap();
        assert_eq!(d.item_type, "bug");
        assert_eq!(d.priority.as_deref(), Some("p1"));
    }
}
````

- [ ] **Step 2: 注册 handlers/mod.rs**

```rust
pub mod ai;
```

- [ ] **Step 3: 编译 + 纯函数单测**

Run: `cd backend && cargo test handlers::ai && cargo build`
Expected: `fence_extraction`、`draft_parses` PASS；编译通过。
> 若 `ensure_member` 函数名/签名与现有不符，按 `handlers/work_items.rs` 创建路径里实际用的成员校验调整。

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/ai.rs backend/src/handlers/mod.rs
git commit -m "feat(iter/8:ai): ai 起草 SSE handler(fence 状态机 delta/result/error)+单测"
```

---

### Task 14: 测试连接（probe + 端点 + 前端按钮）

**Files:**
- Modify: `backend/src/services/llm_client.rs`（加 probe）
- Modify: `backend/src/handlers/llm_admin.rs`（加 test_provider）
- Modify: `apps/admin/src/api/llmAdmin.ts`、`apps/admin/src/views/settings/LlmProviders.vue`

- [ ] **Step 1: llm_client 加 probe（最小非流式请求）**

Append to `backend/src/services/llm_client.rs`:
```rust
/// 探活：发一个最小非流式请求，2xx 即通；否则返回状态+截断的错误体。
pub async fn probe(
    http: &reqwest::Client,
    base_url: &str,
    api_key: &str,
    protocol: &str,
    model: &str,
) -> Result<(), String> {
    let url = request_url(protocol, base_url);
    let body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": "ping" }],
        "max_tokens": 1,
        "stream": false,
    });
    let req = http.post(&url).json(&body);
    let req = match protocol {
        PROTOCOL_ANTHROPIC => req.header("x-api-key", api_key).header("anthropic-version", "2023-06-01"),
        _ => req.header("authorization", format!("Bearer {api_key}")),
    };
    let resp = req.send().await.map_err(|e| format!("连接失败: {e}"))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        let st = resp.status();
        let t = resp.text().await.unwrap_or_default();
        Err(format!("{st}: {}", t.chars().take(200).collect::<String>()))
    }
}
```

- [ ] **Step 2: llm_admin 加 test_provider handler**

Append to `backend/src/handlers/llm_admin.rs`:
```rust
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
        .ok_or_else(|| ApiError::NotFound("供应商不存在".into()))?;
    let http = reqwest::Client::new();
    match crate::services::llm_client::probe(&http, &p.base_url, &p.api_key, &p.protocol, &body.model).await {
        Ok(()) => Ok(Json(serde_json::json!({ "ok": true }))),
        Err(e) => Ok(Json(serde_json::json!({ "ok": false, "message": e }))),
    }
}
```

- [ ] **Step 3: 前端 api + 测试按钮**

Append to `apps/admin/src/api/llmAdmin.ts`:
```ts
export async function testProvider(id: number, model: string): Promise<{ ok: boolean; message?: string }> {
  return (await client.post(`/llm/providers/${id}/test`, { model })).data
}
```
In `apps/admin/src/views/settings/LlmProviders.vue`：import 加 `testProvider`、`promptDialog`、lucide `Plug`，加方法并在卡片操作区放「测试」按钮：
```ts
async function onTest(p: LlmProvider) {
  const model = await promptDialog({ title: '测试连接', message: `用哪个模型测试「${p.name}」？`, placeholder: '如 deepseek-chat' })
  if (!model) return
  const r = await testProvider(p.id, model)
  if (r.ok) toast.success('连接成功')
  else toast.error(`失败：${r.message ?? '未知错误'}`)
}
```
```html
<UiButton size="sm" variant="outline" @click="onTest(p)"><Plug :size="14" /> 测试</UiButton>
```

- [ ] **Step 4: 编译 + 类型检查**

Run: `cd backend && cargo build && cd ../apps/admin && pnpm type-check`
Expected: 均通过

- [ ] **Step 5: Commit**

```bash
git add backend/src/services/llm_client.rs backend/src/handlers/llm_admin.rs apps/admin/src/api/llmAdmin.ts apps/admin/src/views/settings/LlmProviders.vue
git commit -m "feat(iter/8:ai): 供应商测试连接(probe+test_provider+前端按钮)"
```

---

### Task 15: 挂载 ai 起草 + 测试连接路由

**Files:**
- Modify: `backend/src/lib.rs`

- [ ] **Step 1: build_app 追加两条路由**

In `backend/src/lib.rs` 的 `api` Router 链上追加：
```rust
        .route("/llm/providers/:id/test", post(handlers::llm_admin::test_provider))
        .route("/ai/work-item-draft", post(handlers::ai::work_item_draft))
```

- [ ] **Step 2: 编译**

Run: `cd backend && cargo build`
Expected: 编译通过

- [ ] **Step 3: 冒烟（配好 provider+model 后真起草一次）**

```bash
# 前提：已通过前端或 curl 建好一个启用的 openai 兼容 provider + work_item_draft model 绑定
TOKEN=$(curl -s -X POST localhost:8080/api/auth/login -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["token"])')
curl -N -X POST localhost:8080/api/ai/work-item-draft -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"input":"做个登录页支持手机验证码","project_id":1}'
```
Expected: SSE 流先吐 `event: delta`（中文摘要逐段），最后 `event: result`（含 `{type,title,description,...}` 的 JSON）。

- [ ] **Step 4: Commit**

```bash
git add backend/src/lib.rs
git commit -m "feat(iter/8:ai): 挂载 /ai/work-item-draft 与 /llm/providers/:id/test 路由"
```

> **M3 完成** —— 后端起草链路打通（selector→llm_client 流式→ai SSE）。下一步 M4：前端 WorkItemDialog 集成。

---

## M4 前端：AI 起草集成

### Task 16: `api/ai.ts`（起草 SSE 封装）

**Files:**
- Create: `apps/admin/src/api/ai.ts`

- [ ] **Step 1: 写 SSE 封装（fetchEventSource，参照 `stores/notification.ts`）**

Create `apps/admin/src/api/ai.ts`:
```ts
import { fetchEventSource } from '@microsoft/fetch-event-source'
import { useAuthStore } from '@/stores/auth'

export interface DraftResult {
  type: string
  title: string
  description?: string
  priority?: string
  acceptance_criteria?: string
  story_point?: number | string
  extras?: { severity?: string; reproduce_steps?: string }
}

export interface DraftHandlers {
  onDelta: (text: string) => void
  onResult: (draft: DraftResult) => void
  onError: (message: string) => void
}

/** 发起工作项起草，SSE 回流 delta(摘要)/result(结构化)/error。 */
export async function streamWorkItemDraft(
  payload: { input: string; project_id: number; type?: string },
  handlers: DraftHandlers,
  signal?: AbortSignal,
): Promise<void> {
  const auth = useAuthStore()
  await fetchEventSource('/api/ai/work-item-draft', {
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      authorization: `Bearer ${auth.token}`,
    },
    body: JSON.stringify(payload),
    signal,
    openWhenHidden: true,
    onmessage(msg) {
      if (msg.event === 'delta') handlers.onDelta(msg.data)
      else if (msg.event === 'result') {
        try {
          handlers.onResult(JSON.parse(msg.data) as DraftResult)
        } catch {
          handlers.onError('解析结果失败')
        }
      } else if (msg.event === 'error') handlers.onError(msg.data)
    },
    onerror(err) {
      handlers.onError(String(err))
      throw err // 阻止 fetchEventSource 自动重试
    },
  })
}
```

- [ ] **Step 2: 类型检查**

Run: `cd apps/admin && pnpm type-check`
Expected: 通过

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/api/ai.ts
git commit -m "feat(iter/8:ai): 前端 api/ai 起草 SSE 封装(fetchEventSource)"
```

---

### Task 17: WorkItemDialog 集成 AI 起草区

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`

- [ ] **Step 1: script 追加起草状态与逻辑**

In `WorkItemDialog.vue` 的 `<script setup>`：import 处加 `import { Sparkles } from 'lucide-vue-next'`、`import { streamWorkItemDraft, type DraftResult } from '@/api/ai'`、确保 `toast` 已从 `@/ui` 引入。在 `form` 定义之后追加：
```ts
const aiInput = ref('')
const aiPreview = ref('')
const aiLoading = ref(false)

function applyDraft(d: DraftResult) {
  if (d.type && ['story', 'task', 'bug'].includes(d.type)) form.type = d.type as WorkItemType
  if (d.title) form.title = d.title
  form.description = d.description ?? ''
  if (d.priority && ['p0', 'p1', 'p2', 'p3'].includes(d.priority)) form.priority = d.priority as WorkItemPriority
  form.acceptance_criteria = d.acceptance_criteria ?? ''
  if (d.story_point != null) {
    const sp = Number(d.story_point)
    if ([1, 2, 3, 5, 8, 13, 21].includes(sp)) form.story_point = sp
  }
  if (d.type === 'bug' && d.extras) {
    form.severity = d.extras.severity ?? ''
    form.reproduce_steps = d.extras.reproduce_steps ?? ''
  }
}

async function onAiDraft() {
  const input = aiInput.value.trim()
  if (!input) { toast.warning('先用一句话描述你想做什么'); return }
  // project_id：用组件内现有取当前项目 id 的方式（参照 onSubmit 里的 project_id 来源，如 store.currentProjectId / route.params.id）
  const projectId = Number(route.params.id)
  aiLoading.value = true
  aiPreview.value = ''
  try {
    await streamWorkItemDraft(
      { input, project_id: projectId, type: form.type },
      {
        onDelta: (t) => { aiPreview.value += t },
        onResult: (d) => { applyDraft(d); toast.success('已生成草稿，请审阅后保存') },
        onError: (m) => toast.error(`起草失败：${m}`),
      },
    )
  } finally {
    aiLoading.value = false
  }
}
```

- [ ] **Step 2: template 在表单顶部（仅新建模式）加 AI 起草区**

In `WorkItemDialog.vue` 的 `<template>`，在表单字段区最前面（标题输入之上）插入：
```html
<div
  v-if="!isEdit"
  class="mb-4 rounded-md border border-[var(--color-border)] bg-[var(--color-surface-soft)] p-3 space-y-2"
>
  <div class="flex items-center gap-2 text-sm font-medium text-[var(--color-text)]">
    <Sparkles :size="15" class="text-[var(--color-primary)]" /> AI 起草
  </div>
  <UiTextarea v-model="aiInput" :rows="2" placeholder="用一句话描述需求，AI 帮你补全标题/描述/验收标准…" />
  <div class="flex items-center justify-between">
    <span class="text-xs text-[var(--color-text-faint)]">生成后可自由修改再保存</span>
    <UiButton size="sm" variant="primary" :loading="aiLoading" @click="onAiDraft">
      <Sparkles :size="13" /> 生成草稿
    </UiButton>
  </div>
  <div
    v-if="aiPreview"
    class="text-xs text-[var(--color-text-faint)] whitespace-pre-wrap border-t border-[var(--color-border)] pt-2"
  >{{ aiPreview }}</div>
</div>
```

- [ ] **Step 3: 类型检查**

Run: `cd apps/admin && pnpm type-check`
Expected: 通过

- [ ] **Step 4: 端到端手动验收（需后端跑 + 配好 provider/model）**

Run: `cd apps/admin && pnpm dev`
- 进某项目 → 新建工作项 → 顶部「AI 起草」输入「做个登录页支持手机验证码」→ 点「生成草稿」。
- 期望：预览区中文摘要逐字出现；几秒后 type/title/description/priority/验收标准自动填入下方表单；可改后保存成功。
- 编辑已有工作项时「AI 起草」区不显示（`!isEdit`）。

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/components/WorkItemDialog.vue
git commit -m "feat(iter/8:ai): WorkItemDialog 内嵌 AI 起草(流式摘要预览+自动填表)"
```

> **M4 完成** —— 前端起草闭环可用。下一步 M5：收尾（CLAUDE.md 修正 + 整体回归）。

---

## M5 收尾：文档修正 + 整体回归

### Task 18: 文档追平（顺手修过时项 + 补 AI 模块）

**Files:**
- Modify: `CLAUDE.md`、`README.md`

- [ ] **Step 1: CLAUDE.md 修 work_items 类型残留**

找到实体列表里的 work_items 行：
```
- `work_items` — 单表 + `type (requirement/task/bug)` + `extras` JSONB（Bug 装 severity 等）
```
改 `requirement` → `story`：
```
- `work_items` — 单表 + `type (story/task/bug)` + `extras` JSONB（Bug 装 severity 等）；父子层级 Epic→Story→Task/Bug
```

- [ ] **Step 2: CLAUDE.md 修前端 UI 栈（Element Plus 早已弃用）**

找到 Admin Dashboard 段：
```
- `src/main.ts` — 挂载 Element Plus（含 zh-CN 语言包）+ Pinia + router
```
改为：
```
- `src/main.ts` — 挂载 `@/ui`(reka-ui + Tailwind v4 自封装组件库) + Pinia + router
```
并在文末「主要技术」处（若有 Element Plus 字样）一并改为 `@/ui (reka-ui + Tailwind v4)`。

- [ ] **Step 3: README 修技术栈 + 补 AI 模块**

`README.md` 技术栈表里 `前端 | Vue 3.5 · Vite 5 · Element Plus 2 · ...` 改为 `前端 | Vue 3.5 · Vite 5 · reka-ui + Tailwind v4(@/ui 自封装) · Pinia 2 · vue-router 4 · TypeScript 5`。
功能模块表追加一行：
```
| 🤖 AI 辅助 | 工作项智能起草（一句话→流式生成结构化草稿填表）；LLM 供应商/模型可配置（双协议 openai/anthropic，可纯本地 Ollama） |
```

- [ ] **Step 4: Commit**

```bash
git add CLAUDE.md README.md
git commit -m "docs(iter/8:ai): 修 work_items 类型(requirement→story)+前端栈(Element Plus→@/ui)+补 AI 模块"
```

---

### Task 19: 整体回归

**Files:** 无（验证）

- [ ] **Step 1: 后端全量测试**

Run: `docker compose up -d && cd backend && cargo test`
Expected: 全 PASS（含 entity 校验、llm_client 纯函数、ai fence 解析等单测）

- [ ] **Step 2: 后端集成测试（含 llm_selector）**

Run: `cd backend && cargo test -- --ignored --nocapture`
Expected: `llm_selector::picks_active_binding` / `errors_when_unconfigured` + 既有 iter/7 集成测试全 PASS

- [ ] **Step 3: 后端 clippy + 前端构建**

Run: `cd backend && cargo clippy --all-targets 2>&1 | tail -5 && cd ../apps/admin && pnpm type-check && pnpm build`
Expected: clippy 无 error；前端 vue-tsc + vite build 通过

- [ ] **Step 4: 端到端人工冒烟（spec §10 验收要点）**

- super_admin 配 provider(openai 兼容) + model(work_item_draft 绑定) → 测试连接成功。
- 普通成员进配置后台被拦（403/无入口）。
- 新建工作项 → AI 起草「做个登录页支持手机验证码」→ 流式摘要 + 自动填表 + 保存。
- 删掉/停用 provider → 起草报「未配置可用的 LLM」error 事件。

- [ ] **Step 5: 无新增改动则跳过 commit；有 lint/fmt 修正则**

```bash
cd backend && cargo fmt
git add -A && git commit -m "chore(iter/8:ai): clippy/fmt 收尾 + 整体回归绿"
```

> **iter/8 完成** —— LLM 配置基础设施 + 工作项 AI 流式起草全链路打通，整体回归绿。按 git flow 可择机封版 v0.5.0（dev→release）。

---

## 实施备注（给执行者）

- **环境**：docker PG 端口 5434（worksy/worksy）；后端 8080；前端 5173；登录字段 `account`（boss/boss123）。
- **集成测试**：`#[ignore]` 标记，连库测试用 `cargo test -- --ignored`，连接串 fallback `postgres://worksy:worksy@127.0.0.1:5434/worksy`（与 iter/7 一致）。
- **主控亲核**：沿用 iter/7 经验——subagent 汇报可能失真，每个 Task 完成后主控 `git diff` 对照本计划 + 亲跑 `cargo test` / `pnpm type-check`，绿了再标完成。
- **未决依赖以现有代码为准**：`auth::project_role` 成员校验函数名、`services::audit::log` 签名 —— 按 `handlers/work_items.rs`、`handlers/repos.rs` 里的实际用法对齐。
- **不碰**：版本号文件（Cargo.toml/package.json 历史停 0.1.0，以 git tag 为准）。
