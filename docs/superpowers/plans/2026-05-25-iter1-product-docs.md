# iter/1 实施计划 — 产品文档能力增强

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Worksy 上加一套"产品需求 + 评审流 + 项目 Wiki + 通用文件预览"的产品文档子系统,与现有 documents/work_items 共存,作为 v0.1.0 之后的第一期迭代。

**Architecture:** 后端新增 5 张表(requirements / requirement_reviews / requirement_revisions / requirement_story_links / wiki_pages),复用现有 attachments 通道并加宽 target_type、MIME 黑名单与大小上限;新增 `/uploads/preview/:id` 流式预览 endpoint。前端新增 2 个项目 Tab(requirements / wiki) + 1 个 PreviewDialog 通用组件。需求实体走 5 态状态机,与 Story 多对多软耦合。

**Tech Stack:** Rust + Axum 0.7 + SeaORM 0.12 + PostgreSQL 16;Vue 3 + Vite + Tailwind v4 + Reka-UI + Pinia;axios + dayjs。

**关于"测试":** Worksy 当前没有自动化测试套件(cargo test / vitest 都未配置),因此本 plan 的验证步骤以 `cargo check`、`pnpm type-check`、手测 curl、UI 手测路径为主,对齐 v0.1.0 既有节奏。如需补单元测试可作为 iter/N 的横向任务。

**对应 spec:** `docs/superpowers/specs/2026-05-25-iter1-product-docs-design.md`

**总览:** 16 个 Task,分 4 个 Phase(后端数据/接口 → 前端基建 → 前端业务 → 收尾)。每个 Task 内部按 TDD 节奏(写代码 → 编译验证 → 手测 → commit)。预计 130+ 个 step,人月级工作量,可分多次 session 推进。

---

## Phase A — 后端数据与接口

### Task 1: 数据库 schema 与 `next_requirement_seq`

**Files:**
- Modify: `backend/src/bootstrap.rs`(在 `apply_migrations` 的 `migrations` 数组末尾追加 5 张表 + 1 列)

- [ ] **Step 1: 追加 schema 迁移**

打开 `backend/src/bootstrap.rs`,在 `apply_migrations` 函数中 `let migrations = vec![...]` 数组末尾追加以下 SQL 字符串(放在现有 P3 epic 迁移之后,保持注释一致风格):

```rust
        // ============ iter/1 产品文档 ============
        // projects 增加 next_requirement_seq(对齐 next_work_item_seq 模式)
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_requirement_seq BIGINT NOT NULL DEFAULT 1",

        // requirements 主表
        r#"CREATE TABLE IF NOT EXISTS requirements (
            id           BIGSERIAL PRIMARY KEY,
            org_id       BIGINT      NOT NULL DEFAULT 1,
            project_id   BIGINT      NOT NULL REFERENCES projects(id),
            key          VARCHAR(64) NOT NULL UNIQUE,
            title        VARCHAR(255) NOT NULL,
            content      TEXT,
            status       VARCHAR(32) NOT NULL DEFAULT 'draft',
            priority     VARCHAR(8)  NOT NULL DEFAULT 'p2',
            author_id    BIGINT      NOT NULL REFERENCES users(id),
            extras       JSONB       NOT NULL DEFAULT '{}'::jsonb,
            created_at   TIMESTAMPTZ NOT NULL,
            updated_at   TIMESTAMPTZ NOT NULL,
            deleted_at   TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS requirements_project_status_idx ON requirements(project_id, status) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS requirements_author_idx ON requirements(author_id)",

        // requirement_reviews 评审动作时间线
        r#"CREATE TABLE IF NOT EXISTS requirement_reviews (
            id              BIGSERIAL PRIMARY KEY,
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            actor_id        BIGINT      NOT NULL REFERENCES users(id),
            action          VARCHAR(32) NOT NULL,
            reason          TEXT,
            created_at      TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS req_reviews_req_time_idx ON requirement_reviews(requirement_id, created_at DESC)",

        // requirement_revisions 版本快照(本期建表占位,不强用)
        r#"CREATE TABLE IF NOT EXISTS requirement_revisions (
            id              BIGSERIAL PRIMARY KEY,
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            title           VARCHAR(255) NOT NULL,
            content         TEXT,
            snapshotted_by  BIGINT      NOT NULL REFERENCES users(id),
            note            TEXT,
            created_at      TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS req_revisions_req_time_idx ON requirement_revisions(requirement_id, created_at DESC)",

        // requirement_story_links 多对多 ↔ Story
        r#"CREATE TABLE IF NOT EXISTS requirement_story_links (
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            work_item_id    BIGINT      NOT NULL REFERENCES work_items(id),
            linked_by       BIGINT      NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ NOT NULL,
            PRIMARY KEY (requirement_id, work_item_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS req_story_links_wi_idx ON requirement_story_links(work_item_id)",

        // wiki_pages 项目级 Wiki 固定 5 页
        r#"CREATE TABLE IF NOT EXISTS wiki_pages (
            id           BIGSERIAL PRIMARY KEY,
            project_id   BIGINT       NOT NULL REFERENCES projects(id),
            slug         VARCHAR(64)  NOT NULL,
            title        VARCHAR(255) NOT NULL,
            content      TEXT,
            updated_by   BIGINT       REFERENCES users(id),
            created_at   TIMESTAMPTZ  NOT NULL,
            updated_at   TIMESTAMPTZ  NOT NULL
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS wiki_pages_project_slug_uq ON wiki_pages(project_id, slug)",
```

- [ ] **Step 2: 验证编译**

```bash
cd backend && cargo check
```

预期: `Finished dev [unoptimized + debuginfo]`,可能有 warning 但 0 error。

- [ ] **Step 3: 验证 schema 真实生效**

```bash
docker compose up -d
cd backend && cargo run &
# 等 5 秒
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\dt requirements requirement_reviews requirement_revisions requirement_story_links wiki_pages"
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d projects" | grep next_requirement_seq
```

预期: 5 张新表显示,`projects.next_requirement_seq | bigint | ... default 1` 字段存在。

- [ ] **Step 4: 关停 backend**

```bash
pkill -f "cargo run" || pkill -f "worksy-backend"
```

- [ ] **Step 5: Commit**

```bash
git add backend/src/bootstrap.rs
git commit -m "feat(backend): iter/1 schema —— requirements 4 表 + wiki_pages + projects.next_requirement_seq"
```

---

### Task 2: SeaORM 实体文件(5 个)

**Files:**
- Create: `backend/src/entity/requirement.rs`
- Create: `backend/src/entity/requirement_review.rs`
- Create: `backend/src/entity/requirement_revision.rs`
- Create: `backend/src/entity/requirement_story_link.rs`
- Create: `backend/src/entity/wiki_page.rs`
- Modify: `backend/src/entity/mod.rs`(声明 5 个 pub mod)
- Modify: `backend/src/entity/project.rs`(增加 `next_requirement_seq` 字段)

- [ ] **Step 1: 创建 `requirement.rs`**

```rust
// backend/src/entity/requirement.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "requirements")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    #[sea_orm(unique, indexed)]
    pub key: String,
    pub title: String,
    pub content: Option<String>,
    /// "draft" | "reviewing" | "approved" | "rejected" | "archived"
    pub status: String,
    /// "p0" | "p1" | "p2" | "p3"
    pub priority: String,
    pub author_id: i64,
    pub extras: JsonValue,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

// ============ 状态常量 ============
pub const STATUS_DRAFT: &str = "draft";
pub const STATUS_REVIEWING: &str = "reviewing";
pub const STATUS_APPROVED: &str = "approved";
pub const STATUS_REJECTED: &str = "rejected";
pub const STATUS_ARCHIVED: &str = "archived";
pub const ALL_STATUSES: &[&str] = &[
    STATUS_DRAFT, STATUS_REVIEWING, STATUS_APPROVED, STATUS_REJECTED, STATUS_ARCHIVED,
];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}

/// 状态机迁移合法性。返回 true 表示从 from 可以迁到 to。
pub fn can_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (STATUS_DRAFT,     STATUS_REVIEWING)
      | (STATUS_REVIEWING, STATUS_APPROVED)
      | (STATUS_REVIEWING, STATUS_REJECTED)
      | (STATUS_APPROVED,  STATUS_ARCHIVED)
      | (STATUS_REJECTED,  STATUS_DRAFT)        // reopen
      | (STATUS_ARCHIVED,  STATUS_DRAFT)        // reopen
    )
}

// ============ 优先级常量 ============
pub fn is_valid_priority(p: &str) -> bool {
    matches!(p, "p0" | "p1" | "p2" | "p3")
}
```

- [ ] **Step 2: 创建 `requirement_review.rs`**

```rust
// backend/src/entity/requirement_review.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "requirement_reviews")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub requirement_id: i64,
    pub actor_id: i64,
    /// "submit" | "approve" | "reject" | "archive" | "reopen"
    pub action: String,
    pub reason: Option<String>,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const ACTION_SUBMIT: &str = "submit";
pub const ACTION_APPROVE: &str = "approve";
pub const ACTION_REJECT: &str = "reject";
pub const ACTION_ARCHIVE: &str = "archive";
pub const ACTION_REOPEN: &str = "reopen";
```

- [ ] **Step 3: 创建 `requirement_revision.rs`**

```rust
// backend/src/entity/requirement_revision.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "requirement_revisions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub requirement_id: i64,
    pub title: String,
    pub content: Option<String>,
    pub snapshotted_by: i64,
    pub note: Option<String>,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
```

- [ ] **Step 4: 创建 `requirement_story_link.rs`**

```rust
// backend/src/entity/requirement_story_link.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "requirement_story_links")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub requirement_id: i64,
    #[sea_orm(primary_key, auto_increment = false)]
    pub work_item_id: i64,
    pub linked_by: i64,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
```

- [ ] **Step 5: 创建 `wiki_page.rs`**

```rust
// backend/src/entity/wiki_page.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "wiki_pages")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub project_id: i64,
    pub slug: String,
    pub title: String,
    pub content: Option<String>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// 5 页固定骨架(顺序与 UI 显示顺序一致)。
pub const WIKI_SLUGS: &[(&str, &str)] = &[
    ("vision",         "产品定位"),
    ("personas",       "用户画像"),
    ("feature-matrix", "功能矩阵"),
    ("roadmap",        "版本规划"),
    ("competitive",    "竞品分析"),
];

pub fn is_valid_slug(s: &str) -> bool {
    WIKI_SLUGS.iter().any(|(k, _)| *k == s)
}

pub fn default_title_for(slug: &str) -> Option<&'static str> {
    WIKI_SLUGS.iter().find(|(k, _)| *k == slug).map(|(_, t)| *t)
}
```

- [ ] **Step 6: 改 `entity/mod.rs` 声明 5 个新模块**

打开 `backend/src/entity/mod.rs`,在现有 `pub mod` 块按字母序追加:

```rust
pub mod requirement;
pub mod requirement_review;
pub mod requirement_revision;
pub mod requirement_story_link;
pub mod wiki_page;
```

- [ ] **Step 7: 改 `entity/project.rs` 补 `next_requirement_seq` 字段**

打开 `backend/src/entity/project.rs`,在 `struct Model` 里 `next_work_item_seq` 字段后面追加:

```rust
    pub next_requirement_seq: i64,
```

- [ ] **Step 8: 编译验证**

```bash
cd backend && cargo check
```

预期: 0 error(可能有 unused 警告)。

- [ ] **Step 9: Commit**

```bash
git add backend/src/entity/
git commit -m "feat(backend): iter/1 实体 —— requirement 4 件 + wiki_page + project.next_requirement_seq"
```

---

### Task 3: requirements CRUD handler

**Files:**
- Create: `backend/src/handlers/requirements.rs`
- Modify: `backend/src/handlers/mod.rs`(添加 `pub mod requirements;`)
- Modify: `backend/src/main.rs`(注册 5 个 CRUD 路由)

- [ ] **Step 1: 创建 handler 文件骨架**

```rust
// backend/src/handlers/requirements.rs
use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        requirement::{self, is_valid_priority},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateRequirementPayload {
    pub title: String,
    pub content: Option<String>,
    pub priority: Option<String>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRequirementPayload {
    pub title: Option<String>,
    pub content: Option<String>,
    pub priority: Option<String>,
    pub extras: Option<JsonValue>,
}

#[derive(Debug, Deserialize)]
pub struct ListRequirementsQuery {
    pub status: Option<String>,
    pub q: Option<String>,
    pub priority: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RequirementView {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub content: Option<String>,
    pub status: String,
    pub priority: String,
    pub author_id: i64,
    pub extras: JsonValue,
    pub created_at: String,
    pub updated_at: String,
}

impl From<requirement::Model> for RequirementView {
    fn from(m: requirement::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            content: m.content,
            status: m.status,
            priority: m.priority,
            author_id: m.author_id,
            extras: m.extras,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}
```

- [ ] **Step 2: 实现 `create_requirement`**

继续追加到 `handlers/requirements.rs`:

```rust
pub async fn create_requirement(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateRequirementPayload>,
) -> ApiResult<Json<RequirementView>> {
    // 写权限: owner / pm / po
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;

    let priority = payload.priority.as_deref().unwrap_or("p2").to_string();
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("invalid priority".into()));
    }
    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("title required".into()));
    }

    let txn = state.db.begin().await?;
    // 取项目 + 原子 +1 next_requirement_seq
    let proj = project::Entity::find_by_id(project_id)
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound)?;
    let seq = proj.next_requirement_seq;

    let mut proj_am: project::ActiveModel = proj.clone().into();
    proj_am.next_requirement_seq = Set(seq + 1);
    proj_am.update(&txn).await?;

    let key = format!("{}-REQ-{}", proj.key, seq);
    let now = time::now();

    let am = requirement::ActiveModel {
        org_id: Set(proj.org_id),
        project_id: Set(project_id),
        key: Set(key),
        title: Set(payload.title),
        content: Set(payload.content),
        status: Set(requirement::STATUS_DRAFT.into()),
        priority: Set(priority),
        author_id: Set(user.id),
        extras: Set(payload.extras.unwrap_or_else(|| JsonValue::Object(Default::default()))),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    Ok(Json(inserted.into()))
}
```

- [ ] **Step 3: 实现 `list_requirements`**

```rust
pub async fn list_requirements(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    Query(q): Query<ListRequirementsQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<RequirementView>>> {
    ensure_member(&state.db, project_id, &user).await?;

    let mut sel = requirement::Entity::find()
        .filter(requirement::Column::ProjectId.eq(project_id))
        .filter(requirement::Column::DeletedAt.is_null());

    if let Some(status) = q.status.as_deref() {
        if requirement::is_valid_status(status) {
            sel = sel.filter(requirement::Column::Status.eq(status));
        }
    }
    if let Some(priority) = q.priority.as_deref() {
        if is_valid_priority(priority) {
            sel = sel.filter(requirement::Column::Priority.eq(priority));
        }
    }
    if let Some(kw) = q.q.as_deref().filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", kw);
        sel = sel.filter(
            requirement::Column::Title
                .like(pat.clone())
                .or(requirement::Column::Content.like(pat)),
        );
    }

    let rows = sel
        .order_by_desc(requirement::Column::UpdatedAt)
        .all(&state.db)
        .await?;

    Ok(Json(rows.into_iter().map(Into::into).collect()))
}
```

- [ ] **Step 4: 实现 `get_requirement` / `update_requirement` / `delete_requirement`**

```rust
pub async fn get_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<RequirementView>> {
    let row = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(row.into()))
}

pub async fn update_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<UpdateRequirementPayload>,
) -> ApiResult<Json<RequirementView>> {
    let row = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;

    // 写权限: owner / pm / po(po 仅 draft 阶段允许改;reviewing 之后只允许 owner/pm 改)
    if row.status == requirement::STATUS_DRAFT {
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;
    } else if matches!(row.status.as_str(),
        requirement::STATUS_REVIEWING | requirement::STATUS_APPROVED | requirement::STATUS_ARCHIVED)
    {
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    } else {
        // rejected: 允许 po 改后重新 submit
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;
    }

    let mut am: requirement::ActiveModel = row.into();
    if let Some(t) = payload.title {
        if t.trim().is_empty() {
            return Err(ApiError::BadRequest("title required".into()));
        }
        am.title = Set(t);
    }
    if let Some(c) = payload.content {
        am.content = Set(Some(c));
    }
    if let Some(p) = payload.priority {
        if !is_valid_priority(&p) {
            return Err(ApiError::BadRequest("invalid priority".into()));
        }
        am.priority = Set(p);
    }
    if let Some(e) = payload.extras {
        am.extras = Set(e);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(updated.into()))
}

pub async fn delete_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<()> {
    let row = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let mut am: requirement::ActiveModel = row.into();
    am.deleted_at = Set(Some(time::now()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;
    Ok(())
}
```

- [ ] **Step 5: 在 `handlers/mod.rs` 声明模块**

打开 `backend/src/handlers/mod.rs`,按字母序追加:

```rust
pub mod requirements;
```

- [ ] **Step 6: 在 `main.rs` 注册路由**

在 `let api = Router::new()` 的 work-items 路由块之后追加:

```rust
        // requirements
        .route(
            "/projects/:id/requirements",
            get(handlers::requirements::list_requirements)
                .post(handlers::requirements::create_requirement),
        )
        .route(
            "/requirements/:id",
            get(handlers::requirements::get_requirement)
                .patch(handlers::requirements::update_requirement)
                .delete(handlers::requirements::delete_requirement),
        )
```

- [ ] **Step 7: 编译 + 启动**

```bash
cd backend && cargo check && cargo run &
sleep 5
```

- [ ] **Step 8: 手测 CRUD**

```bash
# 登录拿 token
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"username":"boss","password":"boss123"}' | jq -r .token)

# 创建需求(假设项目 1)
curl -s -X POST http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"title":"用户中心改版 PRD","content":"## 背景\n...","priority":"p1"}' | jq

# 列表
curl -s http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" | jq

# 假设刚创建的 id=1
curl -s -X PATCH http://localhost:18090/api/requirements/1 \
  -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' \
  -d '{"title":"用户中心改版 PRD v2"}' | jq

# 删除
curl -s -X DELETE http://localhost:18090/api/requirements/1 \
  -H "authorization: Bearer $TOKEN" -o /dev/null -w "%{http_code}\n"
# 预期: 200
```

预期全部返回合法 JSON,且 key 格式为 `<PROJ_KEY>-REQ-1`(例如 `FE-REQ-1`)。

- [ ] **Step 9: 关停 + Commit**

```bash
pkill -f "worksy-backend"
git add backend/src/handlers/requirements.rs backend/src/handlers/mod.rs backend/src/main.rs
git commit -m "feat(backend): requirements CRUD endpoint"
```

---

### Task 4: requirements 状态机 + 评审时间线 + 通知

**Files:**
- Modify: `backend/src/handlers/requirements.rs`(追加 5 个状态机 endpoint + reviews 子接口)
- Modify: `backend/src/main.rs`(注册 6 个路由)
- Modify: `backend/src/services/notify.rs`(确认 NotifyDispatcher.emit API)

- [ ] **Step 1: 查看现有通知 API**

```bash
grep -n "pub fn\|pub async fn\|impl NotifyDispatcher\|impl AppState" backend/src/services/notify.rs | head -30
```

记录 `NotifyDispatcher::emit`(或同等方法)的签名,以便下一步引用。

- [ ] **Step 2: 在 `requirements.rs` 追加状态机 endpoint**

```rust
// 顶部 import 段补
use crate::entity::{
    requirement_review,
};

#[derive(Debug, Deserialize)]
pub struct StatusActionPayload {
    pub reason: Option<String>,
}

/// 内部工具: 写状态 + 写 review 时间线条目
async fn transition_status(
    state: &AppState,
    req_id: i64,
    user: &CurrentUser,
    target: &str,
    action: &str,
    reason: Option<String>,
    allowed_roles: &[&str],
) -> ApiResult<RequirementView> {
    let row = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_role_in(&state.db, row.project_id, user, allowed_roles).await?;

    if !requirement::can_transition(&row.status, target) {
        return Err(ApiError::Conflict("invalid_transition".into()));
    }

    let txn = state.db.begin().await?;
    let mut am: requirement::ActiveModel = row.clone().into();
    am.status = Set(target.to_string());
    am.updated_at = Set(time::now());
    let updated = am.update(&txn).await?;

    let review_am = requirement_review::ActiveModel {
        requirement_id: Set(req_id),
        actor_id: Set(user.id),
        action: Set(action.to_string()),
        reason: Set(reason.clone()),
        created_at: Set(time::now()),
        ..Default::default()
    };
    review_am.insert(&txn).await?;
    txn.commit().await?;

    // fire-and-forget 通知(下面 Step 5 接入)
    let event = format!("requirement.{}", action);
    state.notifier.emit_simple(
        row.project_id,
        &event,
        user.id,
        format!("[{}] {}", updated.key, updated.title),
        reason.unwrap_or_default(),
    );

    Ok(updated.into())
}

pub async fn submit_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let v = transition_status(
        &state, req_id, &user,
        requirement::STATUS_REVIEWING, requirement_review::ACTION_SUBMIT,
        payload.reason, &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    ).await?;
    Ok(Json(v))
}

pub async fn approve_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let v = transition_status(
        &state, req_id, &user,
        requirement::STATUS_APPROVED, requirement_review::ACTION_APPROVE,
        payload.reason, &[ROLE_OWNER, ROLE_PM],
    ).await?;
    Ok(Json(v))
}

pub async fn reject_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    if payload.reason.as_deref().unwrap_or("").trim().is_empty() {
        return Err(ApiError::BadRequest("reason required when rejecting".into()));
    }
    let v = transition_status(
        &state, req_id, &user,
        requirement::STATUS_REJECTED, requirement_review::ACTION_REJECT,
        payload.reason, &[ROLE_OWNER, ROLE_PM],
    ).await?;
    Ok(Json(v))
}

pub async fn archive_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let v = transition_status(
        &state, req_id, &user,
        requirement::STATUS_ARCHIVED, requirement_review::ACTION_ARCHIVE,
        payload.reason, &[ROLE_OWNER, ROLE_PM],
    ).await?;
    Ok(Json(v))
}

pub async fn reopen_requirement(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<StatusActionPayload>,
) -> ApiResult<Json<RequirementView>> {
    let v = transition_status(
        &state, req_id, &user,
        requirement::STATUS_DRAFT, requirement_review::ACTION_REOPEN,
        payload.reason, &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    ).await?;
    Ok(Json(v))
}
```

- [ ] **Step 3: 追加 `list_reviews`**

```rust
#[derive(Debug, Serialize)]
pub struct ReviewView {
    pub id: i64,
    pub actor_id: i64,
    pub action: String,
    pub reason: Option<String>,
    pub created_at: String,
}

impl From<requirement_review::Model> for ReviewView {
    fn from(m: requirement_review::Model) -> Self {
        Self {
            id: m.id,
            actor_id: m.actor_id,
            action: m.action,
            reason: m.reason,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

pub async fn list_reviews(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<ReviewView>>> {
    let row = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_member(&state.db, row.project_id, &user).await?;

    let rows = requirement_review::Entity::find()
        .filter(requirement_review::Column::RequirementId.eq(req_id))
        .order_by_asc(requirement_review::Column::CreatedAt)
        .all(&state.db)
        .await?;

    Ok(Json(rows.into_iter().map(Into::into).collect()))
}
```

- [ ] **Step 4: 在 main.rs 注册 6 个路由**

在 Task 3 的 requirements 路由后追加:

```rust
        .route("/requirements/:id/submit", post(handlers::requirements::submit_requirement))
        .route("/requirements/:id/approve", post(handlers::requirements::approve_requirement))
        .route("/requirements/:id/reject", post(handlers::requirements::reject_requirement))
        .route("/requirements/:id/archive", post(handlers::requirements::archive_requirement))
        .route("/requirements/:id/reopen", post(handlers::requirements::reopen_requirement))
        .route("/requirements/:id/reviews", get(handlers::requirements::list_reviews))
```

- [ ] **Step 5: 落地 `notifier.emit_simple`**

打开 `backend/src/services/notify.rs`,检查 `NotifyDispatcher` 是否已有 `emit_simple` 方法。如未有,追加(放在 `impl NotifyDispatcher` 块里):

```rust
    /// 简化版广播: 自己改自己不通知。target_users 取该项目除 actor 外的成员。
    pub fn emit_simple(
        &self,
        project_id: i64,
        event: &str,
        actor_id: i64,
        title: String,
        body: String,
    ) {
        let inner = self.clone();
        let event = event.to_string();
        tokio::spawn(async move {
            // 实现细节: 查项目成员、过滤 actor、写 notifications 表、broadcast SSE
            // 复用现有的内部 broadcast/insert 流程(参考既有 emit 方法)
            let _ = inner.dispatch_internal(project_id, &event, actor_id, title, body).await;
        });
    }
```

> **注:** 如果现有 `NotifyDispatcher` 已经有等效的 `dispatch` / `emit` 方法,直接调用它即可,不必新增。`emit_simple` 只是为本期路由收口语义。

- [ ] **Step 6: 编译 + 启动**

```bash
cd backend && cargo check && cargo run &
sleep 5
```

- [ ] **Step 7: 手测状态机**

```bash
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"username":"boss","password":"boss123"}' | jq -r .token)

# 1. 建一个 draft
REQ_ID=$(curl -s -X POST http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"测试状态机","priority":"p2"}' | jq -r .id)
echo "REQ_ID=$REQ_ID"

# 2. submit → reviewing
curl -s -X POST http://localhost:18090/api/requirements/$REQ_ID/submit \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' | jq .status
# 预期: "reviewing"

# 3. approve → approved
curl -s -X POST http://localhost:18090/api/requirements/$REQ_ID/approve \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' | jq .status
# 预期: "approved"

# 4. 非法迁移: draft 直接 archive(应 409)
NEW_REQ=$(curl -s -X POST http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"非法迁移测试"}' | jq -r .id)
curl -s -X POST http://localhost:18090/api/requirements/$NEW_REQ/archive \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' -w "\nHTTP %{http_code}\n"
# 预期: HTTP 409

# 5. 拉时间线
curl -s http://localhost:18090/api/requirements/$REQ_ID/reviews \
  -H "authorization: Bearer $TOKEN" | jq
# 预期: 2 条 entry — submit, approve

# 6. reject 必须带 reason
curl -s -X POST http://localhost:18090/api/requirements/$NEW_REQ/submit \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' >/dev/null
curl -s -X POST http://localhost:18090/api/requirements/$NEW_REQ/reject \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' -w "\nHTTP %{http_code}\n"
# 预期: HTTP 400 (reason required)
curl -s -X POST http://localhost:18090/api/requirements/$NEW_REQ/reject \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"reason":"需求不清晰"}' | jq .status
# 预期: "rejected"

# 7. reopen → draft
curl -s -X POST http://localhost:18090/api/requirements/$NEW_REQ/reopen \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -d '{}' | jq .status
# 预期: "draft"
```

全部预期通过。

- [ ] **Step 8: 关停 + Commit**

```bash
pkill -f "worksy-backend"
git add backend/src/handlers/requirements.rs backend/src/handlers/mod.rs backend/src/main.rs backend/src/services/notify.rs
git commit -m "feat(backend): requirements 5 态状态机 + 评审时间线 + 通知"
```

---

### Task 5: requirements ↔ Story 多对多关联

**Files:**
- Modify: `backend/src/handlers/requirements.rs`(追加 add_link / remove_link / list_links)
- Modify: `backend/src/main.rs`(注册 2 个路由)

- [ ] **Step 1: 追加 link 相关 endpoint**

```rust
// requirements.rs 顶部追加 import
use crate::entity::{
    requirement_story_link,
    work_item::{self, TYPE_STORY},
};

#[derive(Debug, Deserialize)]
pub struct AddLinkPayload {
    pub work_item_id: i64,
}

#[derive(Debug, Serialize)]
pub struct LinkedStoryView {
    pub work_item_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
    pub assignee_id: Option<i64>,
    pub linked_by: i64,
    pub linked_at: String,
}

pub async fn list_requirement_links(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedStoryView>>> {
    let req = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_member(&state.db, req.project_id, &user).await?;

    // join: requirement_story_links × work_items
    let links = requirement_story_link::Entity::find()
        .filter(requirement_story_link::Column::RequirementId.eq(req_id))
        .all(&state.db)
        .await?;

    let mut out = Vec::with_capacity(links.len());
    for l in links {
        if let Some(wi) = work_item::Entity::find_by_id(l.work_item_id).one(&state.db).await? {
            if wi.deleted_at.is_none() {
                out.push(LinkedStoryView {
                    work_item_id: wi.id,
                    key: wi.key,
                    title: wi.title,
                    status: wi.status,
                    assignee_id: wi.assignee_id,
                    linked_by: l.linked_by,
                    linked_at: l.created_at.to_rfc3339(),
                });
            }
        }
    }
    Ok(Json(out))
}

pub async fn add_requirement_link(
    State(state): State<AppState>,
    Path(req_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<AddLinkPayload>,
) -> ApiResult<()> {
    let req = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_role_in(&state.db, req.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;

    let wi = work_item::Entity::find_by_id(payload.work_item_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    if wi.project_id != req.project_id {
        return Err(ApiError::BadRequest("work item not in same project".into()));
    }
    if wi.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("only stories can link to requirement".into()));
    }

    // 已存在则幂等返回 200
    let exists = requirement_story_link::Entity::find_by_id((req_id, wi.id))
        .one(&state.db)
        .await?
        .is_some();
    if exists {
        return Ok(());
    }

    let am = requirement_story_link::ActiveModel {
        requirement_id: Set(req_id),
        work_item_id: Set(wi.id),
        linked_by: Set(user.id),
        created_at: Set(time::now()),
    };
    am.insert(&state.db).await?;
    Ok(())
}

pub async fn remove_requirement_link(
    State(state): State<AppState>,
    Path((req_id, wi_id)): Path<(i64, i64)>,
    user: CurrentUser,
) -> ApiResult<()> {
    let req = requirement::Entity::find_by_id(req_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_role_in(&state.db, req.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;

    requirement_story_link::Entity::delete_by_id((req_id, wi_id))
        .exec(&state.db)
        .await?;
    Ok(())
}
```

- [ ] **Step 2: 反向接口 — 一个 Story 被哪些 Requirement 关联**

```rust
#[derive(Debug, Serialize)]
pub struct LinkedRequirementView {
    pub requirement_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
}

pub async fn list_work_item_requirements(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedRequirementView>>> {
    let wi = work_item::Entity::find_by_id(wi_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound)?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    let links = requirement_story_link::Entity::find()
        .filter(requirement_story_link::Column::WorkItemId.eq(wi_id))
        .all(&state.db)
        .await?;

    let mut out = Vec::with_capacity(links.len());
    for l in links {
        if let Some(r) = requirement::Entity::find_by_id(l.requirement_id).one(&state.db).await? {
            if r.deleted_at.is_none() {
                out.push(LinkedRequirementView {
                    requirement_id: r.id,
                    key: r.key,
                    title: r.title,
                    status: r.status,
                });
            }
        }
    }
    Ok(Json(out))
}
```

- [ ] **Step 3: 注册 3 个路由**

在 main.rs 的 requirements 块后追加:

```rust
        .route(
            "/requirements/:id/links",
            get(handlers::requirements::list_requirement_links)
                .post(handlers::requirements::add_requirement_link),
        )
        .route(
            "/requirements/:req_id/links/:wi_id",
            axum::routing::delete(handlers::requirements::remove_requirement_link),
        )
        .route(
            "/work-items/:id/requirements",
            get(handlers::requirements::list_work_item_requirements),
        )
```

- [ ] **Step 4: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5

TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"username":"boss","password":"boss123"}' | jq -r .token)

# 假设项目 1 已有 story id=10(若没有,先创建)
STORY_ID=$(curl -s -X POST http://localhost:18090/api/projects/1/work-items \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"type":"story","title":"链接测试 Story","priority":"p2"}' | jq -r .id)

REQ_ID=$(curl -s -X POST http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"链接测试 PRD"}' | jq -r .id)

# 挂载
curl -s -X POST http://localhost:18090/api/requirements/$REQ_ID/links \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d "{\"work_item_id\":$STORY_ID}" -w "HTTP %{http_code}\n"
# 预期: HTTP 200

# 查正向
curl -s http://localhost:18090/api/requirements/$REQ_ID/links \
  -H "authorization: Bearer $TOKEN" | jq
# 预期: 一条记录,含 key/title

# 查反向
curl -s http://localhost:18090/api/work-items/$STORY_ID/requirements \
  -H "authorization: Bearer $TOKEN" | jq
# 预期: 一条 requirement 记录

# 试挂 task(应 400)
TASK_ID=$(curl -s -X POST http://localhost:18090/api/projects/1/work-items \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"type":"task","title":"非 Story"}' | jq -r .id)
curl -s -X POST http://localhost:18090/api/requirements/$REQ_ID/links \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d "{\"work_item_id\":$TASK_ID}" -w "HTTP %{http_code}\n"
# 预期: HTTP 400

# 解关联
curl -s -X DELETE http://localhost:18090/api/requirements/$REQ_ID/links/$STORY_ID \
  -H "authorization: Bearer $TOKEN" -w "HTTP %{http_code}\n"
# 预期: HTTP 200

pkill -f "worksy-backend"
```

- [ ] **Step 5: Commit**

```bash
git add backend/src/handlers/requirements.rs backend/src/main.rs
git commit -m "feat(backend): requirements ↔ Story 多对多关联 + 反向查询"
```

---

### Task 6: wiki_pages handler + lazy-init

**Files:**
- Create: `backend/src/handlers/wiki.rs`
- Modify: `backend/src/handlers/mod.rs`(加 `pub mod wiki;`)
- Modify: `backend/src/main.rs`(注册 2 个路由)

- [ ] **Step 1: 创建 wiki handler**

```rust
// backend/src/handlers/wiki.rs
use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        wiki_page::{self, WIKI_SLUGS, is_valid_slug, default_title_for},
    },
    error::{ApiError, ApiResult},
    state::AppState,
    utils::time,
};

#[derive(Debug, Serialize)]
pub struct WikiPageView {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub content: Option<String>,
    pub updated_by: Option<i64>,
    pub updated_at: String,
}

impl From<wiki_page::Model> for WikiPageView {
    fn from(m: wiki_page::Model) -> Self {
        Self {
            id: m.id,
            slug: m.slug,
            title: m.title,
            content: m.content,
            updated_by: m.updated_by,
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateWikiPayload {
    pub title: Option<String>,
    pub content: Option<String>,
}

/// 取 5 页 wiki。如缺失按骨架 lazy-init 后再返回。
pub async fn list_wiki_pages(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<WikiPageView>>> {
    ensure_member(&state.db, project_id, &user).await?;

    // 查已有
    let existing = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .all(&state.db)
        .await?;

    let existing_slugs: std::collections::HashSet<String> =
        existing.iter().map(|p| p.slug.clone()).collect();

    // 补齐缺失的 5 页
    let now = time::now();
    for (slug, title) in WIKI_SLUGS {
        if !existing_slugs.contains(*slug) {
            let am = wiki_page::ActiveModel {
                project_id: Set(project_id),
                slug: Set(slug.to_string()),
                title: Set(title.to_string()),
                content: Set(None),
                updated_by: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            am.insert(&state.db).await?;
        }
    }

    // 重新拉,按 WIKI_SLUGS 的固定顺序返回
    let all = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .all(&state.db)
        .await?;

    let mut by_slug: std::collections::HashMap<String, wiki_page::Model> =
        all.into_iter().map(|p| (p.slug.clone(), p)).collect();

    let ordered: Vec<WikiPageView> = WIKI_SLUGS
        .iter()
        .filter_map(|(slug, _)| by_slug.remove(*slug).map(Into::into))
        .collect();

    Ok(Json(ordered))
}

pub async fn update_wiki_page(
    State(state): State<AppState>,
    Path((project_id, slug)): Path<(i64, String)>,
    user: CurrentUser,
    Json(payload): Json<UpdateWikiPayload>,
) -> ApiResult<Json<WikiPageView>> {
    if !is_valid_slug(&slug) {
        return Err(ApiError::BadRequest("invalid wiki slug".into()));
    }
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;

    // 不存在则按骨架插入(防止首次访问竞争 lazy-init 时直接 PATCH)
    let row = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .filter(wiki_page::Column::Slug.eq(slug.clone()))
        .one(&state.db)
        .await?;
    let row = match row {
        Some(r) => r,
        None => {
            let now = time::now();
            let am = wiki_page::ActiveModel {
                project_id: Set(project_id),
                slug: Set(slug.clone()),
                title: Set(default_title_for(&slug).unwrap_or("").to_string()),
                content: Set(None),
                updated_by: Set(None),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            };
            am.insert(&state.db).await?
        }
    };

    let mut am: wiki_page::ActiveModel = row.into();
    if let Some(t) = payload.title {
        if t.trim().is_empty() {
            return Err(ApiError::BadRequest("title cannot be empty".into()));
        }
        am.title = Set(t);
    }
    if let Some(c) = payload.content {
        am.content = Set(Some(c));
    }
    am.updated_by = Set(Some(user.id));
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(updated.into()))
}
```

- [ ] **Step 2: 声明模块 + 注册路由**

`handlers/mod.rs` 追加 `pub mod wiki;`

`main.rs` 追加:

```rust
        // project wiki
        .route("/projects/:id/wiki/pages", get(handlers::wiki::list_wiki_pages))
        .route(
            "/projects/:id/wiki/pages/:slug",
            patch(handlers::wiki::update_wiki_page),
        )
```

- [ ] **Step 3: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5

TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' -d '{"username":"boss","password":"boss123"}' | jq -r .token)

# 首次 GET 应 lazy-init 5 页
curl -s http://localhost:18090/api/projects/1/wiki/pages \
  -H "authorization: Bearer $TOKEN" | jq 'length, .[].slug'
# 预期: length=5,顺序为 vision/personas/feature-matrix/roadmap/competitive

# 编辑 vision 页
curl -s -X PATCH http://localhost:18090/api/projects/1/wiki/pages/vision \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"content":"## 产品定位\n面向小团队的敏捷协作工作台..."}' | jq

# 非法 slug
curl -s -X PATCH http://localhost:18090/api/projects/1/wiki/pages/notexist \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"content":"x"}' -w "HTTP %{http_code}\n"
# 预期: HTTP 400

pkill -f "worksy-backend"
```

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/wiki.rs backend/src/handlers/mod.rs backend/src/main.rs
git commit -m "feat(backend): project wiki —— 5 页固定骨架 + lazy-init"
```

---

### Task 7: attachments 扩展(target_type 新值 + MIME 黑名单 + size 上限) + 预览 endpoint

**Files:**
- Modify: `backend/src/handlers/attachments.rs`(扩展 target_type 白名单 + MIME 黑名单 + size 校验)
- Modify: `backend/src/handlers/uploads.rs`(新增 `preview_attachment` 函数)
- Modify: `backend/src/main.rs`(注册预览路由)

- [ ] **Step 1: 探查现有 attachments handler**

```bash
grep -n "target_type\|MIME\|content_type\|max_size\|whitelist\|blacklist" backend/src/handlers/attachments.rs | head -30
```

记录现有的 target_type 校验位置(应该有一个白名单或 match 表达式)。

- [ ] **Step 2: 扩展 target_type 白名单**

打开 `backend/src/handlers/attachments.rs`,找到 target_type 校验段(通常在 upload 入口),把 `requirement` 和 `wiki_page` 加入合法值列表。

如果当前实现是:

```rust
const ALLOWED_TARGETS: &[&str] = &["work_item", "document"];
```

改为:

```rust
const ALLOWED_TARGETS: &[&str] = &["work_item", "document", "requirement", "wiki_page"];
```

并在权限校验段为新 target 补对应分支:

```rust
match target_type.as_str() {
    "work_item" | "document" => { /* 现有权限 */ },
    "requirement" => {
        let r = requirement::Entity::find_by_id(target_id).one(&state.db).await?
            .ok_or(ApiError::NotFound)?;
        ensure_role_in(&state.db, r.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;
    },
    "wiki_page" => {
        let w = wiki_page::Entity::find_by_id(target_id).one(&state.db).await?
            .ok_or(ApiError::NotFound)?;
        ensure_role_in(&state.db, w.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;
    },
    _ => return Err(ApiError::BadRequest("invalid target_type".into())),
}
```

- [ ] **Step 3: 加 MIME 黑名单**

在 upload 函数体内,文件落盘前,加 MIME / 后缀双重校验:

```rust
const BLOCKED_MIME: &[&str] = &[
    "application/x-msdownload",
    "application/x-sh",
    "application/x-executable",
    "text/javascript",
    "application/javascript",
];
const BLOCKED_EXT: &[&str] = &[".exe", ".sh", ".bat", ".ps1", ".dll", ".so", ".cmd"];

fn is_blocked(mime: &str, filename: &str) -> bool {
    let mime_lower = mime.to_ascii_lowercase();
    if BLOCKED_MIME.iter().any(|m| mime_lower.starts_with(m)) {
        return true;
    }
    let name_lower = filename.to_ascii_lowercase();
    BLOCKED_EXT.iter().any(|ext| name_lower.ends_with(ext))
}
```

并在 upload 主流程里:

```rust
if is_blocked(&content_type, &filename) {
    return Err(ApiError::BadRequest("file type not allowed".into()));
}
```

- [ ] **Step 4: 加 size 上限**

在文件读取/写盘前(累积 bytes 时)对照 `state.config.max_upload_bytes`,超过即 400:

```rust
if total_bytes > state.config.max_upload_bytes {
    return Err(ApiError::BadRequest(format!(
        "file too large (max {} bytes)",
        state.config.max_upload_bytes
    )));
}
```

> 现有 `DefaultBodyLimit::max(upload_limit)` 是 Axum 层的硬上限,这里再做业务层的友好错误返回。

- [ ] **Step 5: 在 uploads.rs 加预览 endpoint**

```rust
// backend/src/handlers/uploads.rs 追加
use crate::entity::attachment;

pub async fn preview_attachment(
    State(state): State<AppState>,
    Path(att_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    use axum::body::Body;
    use axum::http::{header, HeaderValue, StatusCode};

    let row = attachment::Entity::find_by_id(att_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;

    // 复用 attachments 的权限检查(成员可读)
    crate::handlers::attachments::ensure_can_read(&state, &user, &row).await?;

    let path = PathBuf::from(&state.config.upload_dir).join(&row.storage_path);
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&row.mime_type).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    headers.insert("X-Frame-Options", HeaderValue::from_static("SAMEORIGIN"));
    // 注意: 不设 Content-Disposition: attachment,以便 <embed>/<img> 直接吃

    Ok((StatusCode::OK, headers, body).into_response())
}
```

> **注:** `ensure_can_read` 如不存在,作为本步顺手在 `attachments.rs` 暴露一个 pub 工具:
>
> ```rust
> pub async fn ensure_can_read(
>     state: &AppState, user: &CurrentUser, att: &attachment::Model
> ) -> ApiResult<()> {
>     // 根据 att.target_type 路由到对应表查 project_id,再 ensure_member
>     // 实际实现按现有逻辑摘出
>     todo!()  // ← 落地时用 attachments.rs 内已有的私有逻辑提取
> }
> ```

如果 attachments.rs 现有 download_attachment 已经做了同样的权限链,把那段提成 `pub async fn ensure_can_read(...)` 即可,**不要新写**。

- [ ] **Step 6: 注册路由**

```rust
        // file preview
        .route(
            "/uploads/preview/:attachment_id",
            get(handlers::uploads::preview_attachment),
        )
```

- [ ] **Step 7: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5

TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' -d '{"username":"boss","password":"boss123"}' | jq -r .token)

# 创一个 requirement 作目标
REQ_ID=$(curl -s -X POST http://localhost:18090/api/projects/1/requirements \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"附件测试"}' | jq -r .id)

# 上传一张图片到 requirement
echo "test" > /tmp/a.txt
ATT_ID=$(curl -s -X POST "http://localhost:18090/api/attachments?target_type=requirement&target_id=$REQ_ID" \
  -H "authorization: Bearer $TOKEN" -F "file=@/tmp/a.txt" | jq -r .id)
echo "ATT_ID=$ATT_ID"
# 预期: 返回 200 + id

# 预览
curl -s "http://localhost:18090/api/uploads/preview/$ATT_ID" \
  -H "authorization: Bearer $TOKEN" -I | head -10
# 预期: Content-Type: text/plain, X-Frame-Options: SAMEORIGIN

# 测黑名单 (.sh)
echo "#!/bin/sh\necho x" > /tmp/evil.sh
curl -s -X POST "http://localhost:18090/api/attachments?target_type=requirement&target_id=$REQ_ID" \
  -H "authorization: Bearer $TOKEN" -F "file=@/tmp/evil.sh" -w "\nHTTP %{http_code}\n"
# 预期: HTTP 400

# 测 wiki_page 作 target
ATT_ID2=$(curl -s "http://localhost:18090/api/projects/1/wiki/pages" \
  -H "authorization: Bearer $TOKEN" | jq -r '.[0].id')
curl -s -X POST "http://localhost:18090/api/attachments?target_type=wiki_page&target_id=$ATT_ID2" \
  -H "authorization: Bearer $TOKEN" -F "file=@/tmp/a.txt" -w "HTTP %{http_code}\n"
# 预期: HTTP 200

pkill -f "worksy-backend"
```

- [ ] **Step 8: Commit**

```bash
git add backend/src/handlers/attachments.rs backend/src/handlers/uploads.rs backend/src/main.rs
git commit -m "feat(backend): attachments target_type 扩 requirement|wiki_page + MIME 黑名单 + 预览 endpoint"
```

---

## Phase B — 前端基建

### Task 8: 前端 API 客户端 + uploads 预览 helper

**Files:**
- Create: `apps/admin/src/api/requirements.ts`
- Create: `apps/admin/src/api/wiki.ts`
- Modify: `apps/admin/src/api/uploads.ts`(加预览 URL helper)
- Modify: `apps/admin/src/api/attachments.ts`(若已有 attachments client 则扩展 target_type 类型)

- [ ] **Step 1: 创建 `api/requirements.ts`**

```ts
// apps/admin/src/api/requirements.ts
import client from './client'

export type RequirementStatus = 'draft' | 'reviewing' | 'approved' | 'rejected' | 'archived'
export type Priority = 'p0' | 'p1' | 'p2' | 'p3'

export interface Requirement {
  id: number
  project_id: number
  key: string
  title: string
  content: string | null
  status: RequirementStatus
  priority: Priority
  author_id: number
  extras: Record<string, unknown>
  created_at: string
  updated_at: string
}

export interface RequirementReview {
  id: number
  actor_id: number
  action: 'submit' | 'approve' | 'reject' | 'archive' | 'reopen'
  reason: string | null
  created_at: string
}

export interface LinkedStory {
  work_item_id: number
  key: string
  title: string
  status: string
  assignee_id: number | null
  linked_by: number
  linked_at: string
}

export interface LinkedRequirement {
  requirement_id: number
  key: string
  title: string
  status: RequirementStatus
}

export const REQUIREMENT_STATUS_META: Record<
  RequirementStatus,
  { label: string; color: string }
> = {
  draft:     { label: '草稿',   color: 'bg-zinc-200 text-zinc-700' },
  reviewing: { label: '评审中', color: 'bg-amber-200 text-amber-800' },
  approved:  { label: '已批准', color: 'bg-emerald-200 text-emerald-800' },
  rejected:  { label: '已驳回', color: 'bg-rose-200 text-rose-800' },
  archived:  { label: '已归档', color: 'bg-slate-300 text-slate-700' },
}

export async function listRequirements(
  projectId: number,
  query: { status?: string; q?: string; priority?: Priority } = {},
): Promise<Requirement[]> {
  const { data } = await client.get<Requirement[]>(
    `/projects/${projectId}/requirements`,
    { params: query },
  )
  return data
}

export async function getRequirement(reqId: number): Promise<Requirement> {
  const { data } = await client.get<Requirement>(`/requirements/${reqId}`)
  return data
}

export async function createRequirement(
  projectId: number,
  payload: { title: string; content?: string; priority?: Priority; extras?: object },
): Promise<Requirement> {
  const { data } = await client.post<Requirement>(
    `/projects/${projectId}/requirements`,
    payload,
  )
  return data
}

export async function updateRequirement(
  reqId: number,
  payload: Partial<Pick<Requirement, 'title' | 'content' | 'priority' | 'extras'>>,
): Promise<Requirement> {
  const { data } = await client.patch<Requirement>(`/requirements/${reqId}`, payload)
  return data
}

export async function deleteRequirement(reqId: number): Promise<void> {
  await client.delete(`/requirements/${reqId}`)
}

// 状态机
type ActionFn = (reqId: number, reason?: string) => Promise<Requirement>
const makeAction =
  (verb: string): ActionFn =>
  async (reqId, reason) => {
    const { data } = await client.post<Requirement>(`/requirements/${reqId}/${verb}`, { reason })
    return data
  }

export const submitRequirement = makeAction('submit')
export const approveRequirement = makeAction('approve')
export const rejectRequirement = makeAction('reject')
export const archiveRequirement = makeAction('archive')
export const reopenRequirement = makeAction('reopen')

// 评审时间线
export async function listReviews(reqId: number): Promise<RequirementReview[]> {
  const { data } = await client.get<RequirementReview[]>(`/requirements/${reqId}/reviews`)
  return data
}

// 关联 Story
export async function listLinks(reqId: number): Promise<LinkedStory[]> {
  const { data } = await client.get<LinkedStory[]>(`/requirements/${reqId}/links`)
  return data
}

export async function addLink(reqId: number, workItemId: number): Promise<void> {
  await client.post(`/requirements/${reqId}/links`, { work_item_id: workItemId })
}

export async function removeLink(reqId: number, workItemId: number): Promise<void> {
  await client.delete(`/requirements/${reqId}/links/${workItemId}`)
}

// 反向: 一个 Story 被哪些 requirement 关联
export async function listWorkItemRequirements(wiId: number): Promise<LinkedRequirement[]> {
  const { data } = await client.get<LinkedRequirement[]>(`/work-items/${wiId}/requirements`)
  return data
}
```

- [ ] **Step 2: 创建 `api/wiki.ts`**

```ts
// apps/admin/src/api/wiki.ts
import client from './client'

export type WikiSlug = 'vision' | 'personas' | 'feature-matrix' | 'roadmap' | 'competitive'

export interface WikiPage {
  id: number
  slug: WikiSlug
  title: string
  content: string | null
  updated_by: number | null
  updated_at: string
}

export const WIKI_PAGES: { slug: WikiSlug; title: string; icon: string }[] = [
  { slug: 'vision',         title: '产品定位', icon: 'compass' },
  { slug: 'personas',       title: '用户画像', icon: 'users' },
  { slug: 'feature-matrix', title: '功能矩阵', icon: 'layout-grid' },
  { slug: 'roadmap',        title: '版本规划', icon: 'milestone' },
  { slug: 'competitive',    title: '竞品分析', icon: 'swords' },
]

export async function listWikiPages(projectId: number): Promise<WikiPage[]> {
  const { data } = await client.get<WikiPage[]>(`/projects/${projectId}/wiki/pages`)
  return data
}

export async function updateWikiPage(
  projectId: number,
  slug: WikiSlug,
  payload: { title?: string; content?: string },
): Promise<WikiPage> {
  const { data } = await client.patch<WikiPage>(
    `/projects/${projectId}/wiki/pages/${slug}`,
    payload,
  )
  return data
}
```

- [ ] **Step 3: 扩展 `api/uploads.ts`**

打开 `apps/admin/src/api/uploads.ts`(现有只有 inline image 上传),追加:

```ts
/** 给定 attachment id,返回流式预览 URL(可直接塞到 <img>/<video>/<embed> src) */
export function previewUrl(attachmentId: number): string {
  return `/api/uploads/preview/${attachmentId}`
}
```

> 当前 client 配置了 `/api/*` 代理,因此 `/api/uploads/preview/...` 在 dev/prod 都能直接命中。

- [ ] **Step 4: type-check**

```bash
cd apps/admin && pnpm type-check
```

预期: 0 error。

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/api/requirements.ts apps/admin/src/api/wiki.ts apps/admin/src/api/uploads.ts
git commit -m "feat(admin): api 客户端 —— requirements / wiki / 预览 URL"
```

---

### Task 9: PreviewDialog 通用组件

**Files:**
- Create: `apps/admin/src/components/preview/PreviewDialog.vue`
- Modify: `apps/admin/src/components/preview/index.ts` (导出)

- [ ] **Step 1: 创建目录与索引文件**

```bash
mkdir -p apps/admin/src/components/preview
```

- [ ] **Step 2: 创建 `PreviewDialog.vue`**

```vue
<!-- apps/admin/src/components/preview/PreviewDialog.vue -->
<script setup lang="ts">
import { computed } from 'vue'
import { Download, X } from 'lucide-vue-next'
import { UiDialog, UiButton } from '@/ui'
import { previewUrl } from '@/api/uploads'

const props = defineProps<{
  modelValue: boolean
  attachmentId: number | null
  filename: string
  mime: string
  /** 下载用 URL (走 /attachments/:id/download) */
  downloadUrl?: string
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
}>()

const open = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const src = computed(() =>
  props.attachmentId != null ? previewUrl(props.attachmentId) : '',
)

type PreviewKind = 'image' | 'pdf' | 'video' | 'audio' | 'text' | 'unsupported'
const kind = computed<PreviewKind>(() => {
  const m = props.mime.toLowerCase()
  if (m.startsWith('image/')) return 'image'
  if (m === 'application/pdf') return 'pdf'
  if (m.startsWith('video/')) return 'video'
  if (m.startsWith('audio/')) return 'audio'
  if (
    m.startsWith('text/') ||
    m === 'application/json' ||
    m === 'application/x-yaml' ||
    m === 'application/xml'
  )
    return 'text'
  return 'unsupported'
})
</script>

<template>
  <UiDialog v-model="open" :title="filename" size="lg">
    <div class="flex flex-col items-center justify-center min-h-[400px] max-h-[70vh] overflow-auto">
      <template v-if="kind === 'image'">
        <img :src="src" :alt="filename" class="max-w-full max-h-full object-contain" />
      </template>
      <template v-else-if="kind === 'pdf'">
        <embed :src="src" type="application/pdf" class="w-full h-[70vh]" />
      </template>
      <template v-else-if="kind === 'video'">
        <video :src="src" controls class="max-w-full max-h-[70vh]" />
      </template>
      <template v-else-if="kind === 'audio'">
        <audio :src="src" controls class="w-full" />
      </template>
      <template v-else-if="kind === 'text'">
        <pre class="text-xs leading-relaxed font-mono whitespace-pre-wrap p-4 w-full">
          <!-- 文本类用 fetch 直接拉,避免 <pre src> 不被支持 -->
          {{ '加载中…(文本预览由 textContent 组件按需取流)' }}
        </pre>
      </template>
      <template v-else>
        <div class="text-center text-zinc-500 space-y-3">
          <p>该格式暂不支持预览</p>
          <UiButton v-if="downloadUrl" as="a" :href="downloadUrl" download :icon="Download">
            下载查看
          </UiButton>
        </div>
      </template>
    </div>
    <template #footer>
      <UiButton variant="ghost" @click="open = false" :icon="X">关闭</UiButton>
      <UiButton v-if="downloadUrl" variant="primary" as="a" :href="downloadUrl" download :icon="Download">
        下载
      </UiButton>
    </template>
  </UiDialog>
</template>
```

- [ ] **Step 3: 文本类预览(优化版,延迟加载)**

将 `kind === 'text'` 分支替换为带 fetch 的版本:

```vue
<script setup lang="ts">
// ... 既有 imports
import { ref, watch } from 'vue'

const textBody = ref<string>('')
const textLoading = ref(false)

watch(
  () => [open.value, kind.value, props.attachmentId],
  async ([o, k, id]) => {
    if (o && k === 'text' && id != null) {
      textLoading.value = true
      try {
        const resp = await fetch(previewUrl(id as number))
        textBody.value = await resp.text()
      } finally {
        textLoading.value = false
      }
    }
  },
  { immediate: false },
)
</script>

<template>
  <!-- ... 其它分支不变 -->
  <template v-else-if="kind === 'text'">
    <pre class="text-xs leading-relaxed font-mono whitespace-pre-wrap p-4 w-full">{{ textLoading ? '加载中…' : textBody }}</pre>
  </template>
</template>
```

- [ ] **Step 4: 导出索引**

```ts
// apps/admin/src/components/preview/index.ts
export { default as PreviewDialog } from './PreviewDialog.vue'
```

- [ ] **Step 5: type-check**

```bash
cd apps/admin && pnpm type-check
```

- [ ] **Step 6: Commit**

```bash
git add apps/admin/src/components/preview/
git commit -m "feat(admin): PreviewDialog 通用文件预览组件(图片/PDF/视频/音频/文本)"
```

---

### Task 10: 路由 + 项目布局 Tab

**Files:**
- Modify: `apps/admin/src/router/index.ts`
- Modify: `apps/admin/src/views/project/ProjectLayout.vue`(顶部 Tab 列表)

- [ ] **Step 1: 注册 4 个子路由**

打开 `router/index.ts`,在 project 嵌套路由块内追加:

```ts
{
  path: 'requirements',
  name: 'project-requirements',
  component: () => import('@/views/project/ProjectRequirements.vue'),
},
{
  path: 'requirements/:reqId',
  name: 'project-requirement-detail',
  component: () => import('@/views/project/RequirementDetail.vue'),
  props: true,
},
{
  path: 'wiki',
  name: 'project-wiki',
  component: () => import('@/views/project/ProjectWiki.vue'),
  redirect: to => ({ name: 'project-wiki-page', params: { ...to.params, slug: 'vision' } }),
},
{
  path: 'wiki/:slug',
  name: 'project-wiki-page',
  component: () => import('@/views/project/ProjectWiki.vue'),
  props: true,
},
```

- [ ] **Step 2: ProjectLayout 顶部 Tab 加 2 项**

打开 `views/project/ProjectLayout.vue`,找到 Tab 数组(类似 `const tabs = [...]`),按既有 Tab 顺序追加(放在 docs / 成员之间或之前):

```ts
const tabs = [
  // ... 既有 7 个 Tab(overview/board/list/iterations/gantt/docs/members)
  { name: 'project-requirements', label: '产品需求', icon: FileText },
  { name: 'project-wiki', label: '产品 Wiki', icon: BookOpen },
]
```

引入图标:

```ts
import { FileText, BookOpen } from 'lucide-vue-next'
```

- [ ] **Step 3: 临时占位组件保证 type-check 通过**

为了在后续 Task 11-13 落地前 router 能编译,先建空 placeholder:

```vue
<!-- apps/admin/src/views/project/ProjectRequirements.vue -->
<template>
  <div class="p-6 text-zinc-500">产品需求列表 — 待 Task 11 实现</div>
</template>
```

```vue
<!-- apps/admin/src/views/project/RequirementDetail.vue -->
<template>
  <div class="p-6 text-zinc-500">需求详情 — 待 Task 12 实现</div>
</template>
```

```vue
<!-- apps/admin/src/views/project/ProjectWiki.vue -->
<template>
  <div class="p-6 text-zinc-500">项目 Wiki — 待 Task 13 实现</div>
</template>
```

- [ ] **Step 4: type-check + 开发服务器手测**

```bash
cd apps/admin && pnpm type-check
pnpm dev &
# 浏览器打开 http://localhost:5273/projects/1/requirements 与 /wiki/vision
```

预期: 进项目空间 Tab 行多出"产品需求"与"产品 Wiki"两个 Tab,点击进入显示占位文案。

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/router apps/admin/src/views/project/
git commit -m "feat(admin): 项目布局 + 路由 —— 加 requirements / wiki 两个 Tab(含占位)"
```

---

## Phase C — 前端业务模块

### Task 11: 产品需求列表页 + RequirementDialog

**Files:**
- Create: `apps/admin/src/components/RequirementDialog.vue`
- Modify: `apps/admin/src/views/project/ProjectRequirements.vue`(替换占位)

- [ ] **Step 1: 实现 RequirementDialog(创建/编辑)**

```vue
<!-- apps/admin/src/components/RequirementDialog.vue -->
<script setup lang="ts">
import { computed, reactive, watch } from 'vue'
import { toast, UiButton, UiDrawer, UiInput, UiSelect, UiTextarea } from '@/ui'
import { RichEditor } from './rich'
import {
  createRequirement,
  getRequirement,
  updateRequirement,
  type Priority,
  type Requirement,
} from '@/api/requirements'

const props = defineProps<{
  modelValue: boolean
  projectId: number
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', req: Requirement): void
}>()

const open = computed({
  get: () => props.modelValue,
  set: v => emit('update:modelValue', v),
})

const form = reactive({
  title: '',
  content: '',
  priority: 'p2' as Priority,
})

const priorityOptions = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高'   },
  { value: 'p2', label: 'P2 中'   },
  { value: 'p3', label: 'P3 低'   },
]

watch(
  () => [props.modelValue, props.editingId],
  async ([o, id]) => {
    if (!o) return
    if (id) {
      const r = await getRequirement(id as number)
      form.title = r.title
      form.content = r.content ?? ''
      form.priority = r.priority
    } else {
      form.title = ''
      form.content = ''
      form.priority = 'p2'
    }
  },
)

async function onSave() {
  if (!form.title.trim()) {
    toast.error('标题不能为空')
    return
  }
  try {
    const r = props.editingId
      ? await updateRequirement(props.editingId, { ...form })
      : await createRequirement(props.projectId, { ...form })
    toast.success(props.editingId ? '已保存' : '已创建')
    emit('saved', r)
    open.value = false
  } catch (e: unknown) {
    toast.error(`保存失败: ${(e as Error).message}`)
  }
}
</script>

<template>
  <UiDrawer v-model="open" :title="editingId ? '编辑需求' : '新建需求'" size="lg">
    <div class="space-y-4">
      <UiInput v-model="form.title" placeholder="需求标题" />
      <UiSelect v-model="form.priority" :options="priorityOptions" />
      <RichEditor v-model="form.content" />
    </div>
    <template #footer>
      <UiButton variant="ghost" @click="open = false">取消</UiButton>
      <UiButton variant="primary" @click="onSave">{{ editingId ? '保存' : '创建' }}</UiButton>
    </template>
  </UiDrawer>
</template>
```

- [ ] **Step 2: 实现 ProjectRequirements 列表**

```vue
<!-- apps/admin/src/views/project/ProjectRequirements.vue -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Plus, Search } from 'lucide-vue-next'
import { UiButton, UiInput, UiSelect } from '@/ui'
import {
  listRequirements,
  REQUIREMENT_STATUS_META,
  type Requirement,
  type RequirementStatus,
} from '@/api/requirements'
import RequirementDialog from '@/components/RequirementDialog.vue'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const list = ref<Requirement[]>([])
const loading = ref(false)
const keyword = ref('')
const statusFilter = ref<RequirementStatus | ''>('')
const showDialog = ref(false)
const editingId = ref<number | null>(null)

const statusOptions = [
  { value: '', label: '全部状态' },
  ...(Object.keys(REQUIREMENT_STATUS_META) as RequirementStatus[]).map(s => ({
    value: s,
    label: REQUIREMENT_STATUS_META[s].label,
  })),
]

async function refresh() {
  loading.value = true
  try {
    list.value = await listRequirements(projectId.value, {
      q: keyword.value || undefined,
      status: statusFilter.value || undefined,
    })
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function openCreate() {
  editingId.value = null
  showDialog.value = true
}

function openDetail(r: Requirement) {
  router.push({
    name: 'project-requirement-detail',
    params: { id: projectId.value, reqId: r.id },
  })
}
</script>

<template>
  <div class="p-6 space-y-4">
    <div class="flex items-center gap-2">
      <UiInput
        v-model="keyword"
        placeholder="搜索标题或正文..."
        :icon="Search"
        @keydown.enter="refresh"
      />
      <UiSelect v-model="statusFilter" :options="statusOptions" @update:model-value="refresh" />
      <div class="flex-1" />
      <UiButton variant="primary" :icon="Plus" @click="openCreate">新建需求</UiButton>
    </div>

    <div class="bg-white rounded-lg border border-zinc-200 overflow-hidden">
      <table class="w-full text-sm">
        <thead class="bg-zinc-50 text-zinc-600 text-xs">
          <tr>
            <th class="text-left p-3 w-24">Key</th>
            <th class="text-left p-3">标题</th>
            <th class="text-left p-3 w-20">优先级</th>
            <th class="text-left p-3 w-24">状态</th>
            <th class="text-left p-3 w-40">更新时间</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="r in list"
            :key="r.id"
            class="hover:bg-zinc-50 cursor-pointer border-t border-zinc-100"
            @click="openDetail(r)"
          >
            <td class="p-3 font-mono text-xs text-zinc-500">{{ r.key }}</td>
            <td class="p-3">{{ r.title }}</td>
            <td class="p-3 text-zinc-500">{{ r.priority.toUpperCase() }}</td>
            <td class="p-3">
              <span
                class="inline-block px-2 py-0.5 rounded text-xs"
                :class="REQUIREMENT_STATUS_META[r.status].color"
              >
                {{ REQUIREMENT_STATUS_META[r.status].label }}
              </span>
            </td>
            <td class="p-3 text-xs text-zinc-500">{{ new Date(r.updated_at).toLocaleString('zh-CN') }}</td>
          </tr>
          <tr v-if="!loading && list.length === 0">
            <td colspan="5" class="p-12 text-center text-zinc-400">暂无需求,点击右上角新建</td>
          </tr>
        </tbody>
      </table>
    </div>

    <RequirementDialog
      v-model="showDialog"
      :project-id="projectId"
      :editing-id="editingId"
      @saved="refresh"
    />
  </div>
</template>
```

- [ ] **Step 3: type-check + 手测**

```bash
cd apps/admin && pnpm type-check && pnpm dev &
# 浏览器: 进入项目 1 → 产品需求 Tab → 新建一个需求 → 列表能看到
```

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/components/RequirementDialog.vue apps/admin/src/views/project/ProjectRequirements.vue
git commit -m "feat(admin): 产品需求列表页 + 创建/编辑抽屉"
```

---

### Task 12: 产品需求详情页(三段:正文/评审时间线/关联 Story)

**Files:**
- Modify: `apps/admin/src/views/project/RequirementDetail.vue`(替换占位)

- [ ] **Step 1: 完整实现 RequirementDetail.vue**

```vue
<!-- apps/admin/src/views/project/RequirementDetail.vue -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, CheckCircle, XCircle, Archive, RotateCcw, Send, Link2 } from 'lucide-vue-next'
import { toast, confirmDialog, prompt, UiButton } from '@/ui'
import { RichViewer } from '@/components/rich'
import {
  approveRequirement,
  archiveRequirement,
  getRequirement,
  listLinks,
  listReviews,
  rejectRequirement,
  reopenRequirement,
  REQUIREMENT_STATUS_META,
  submitRequirement,
  addLink,
  removeLink,
  type LinkedStory,
  type Requirement,
  type RequirementReview,
} from '@/api/requirements'
import { listWorkItems, type WorkItem } from '@/api/workItems'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))
const reqId = computed(() => Number(route.params.reqId))

const req = ref<Requirement | null>(null)
const reviews = ref<RequirementReview[]>([])
const links = ref<LinkedStory[]>([])
const candidateStories = ref<WorkItem[]>([])
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    req.value = await getRequirement(reqId.value)
    reviews.value = await listReviews(reqId.value)
    links.value = await listLinks(reqId.value)
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await refresh()
  candidateStories.value = await listWorkItems(projectId.value, { type: 'story' })
})

// ============ 状态机操作 ============
async function onSubmit() {
  await submitRequirement(reqId.value)
  toast.success('已提交评审')
  refresh()
}

async function onApprove() {
  if (!(await confirmDialog('确认批准本需求?', '批准后进入已批准状态'))) return
  await approveRequirement(reqId.value)
  toast.success('已批准')
  refresh()
}

async function onReject() {
  const reason = await prompt('请填写驳回原因', '原因')
  if (!reason) return
  await rejectRequirement(reqId.value, reason)
  toast.success('已驳回')
  refresh()
}

async function onArchive() {
  if (!(await confirmDialog('归档后进入只读状态'))) return
  await archiveRequirement(reqId.value)
  toast.success('已归档')
  refresh()
}

async function onReopen() {
  await reopenRequirement(reqId.value)
  toast.success('已重启为草稿')
  refresh()
}

// ============ 关联 Story ============
async function onAddLink(wiId: number) {
  await addLink(reqId.value, wiId)
  toast.success('已关联')
  refresh()
}

async function onRemoveLink(wiId: number) {
  if (!(await confirmDialog('确认解除关联?'))) return
  await removeLink(reqId.value, wiId)
  toast.success('已解除')
  refresh()
}

// 当前状态对应可见的按钮
const canSubmit = computed(() => req.value?.status === 'draft')
const canApproveReject = computed(() => req.value?.status === 'reviewing')
const canArchive = computed(() => req.value?.status === 'approved')
const canReopen = computed(
  () => req.value?.status === 'rejected' || req.value?.status === 'archived',
)
const linkedSet = computed(() => new Set(links.value.map(l => l.work_item_id)))
const availableStories = computed(() =>
  candidateStories.value.filter(s => !linkedSet.value.has(s.id)),
)
</script>

<template>
  <div v-if="req" class="p-6 space-y-6 max-w-5xl mx-auto">
    <!-- 顶部条 -->
    <div class="flex items-center gap-3">
      <UiButton variant="ghost" :icon="ArrowLeft" @click="router.back()">返回</UiButton>
      <span class="font-mono text-sm text-zinc-500">{{ req.key }}</span>
      <h1 class="text-xl font-semibold flex-1">{{ req.title }}</h1>
      <span
        class="px-2 py-1 rounded text-xs"
        :class="REQUIREMENT_STATUS_META[req.status].color"
      >
        {{ REQUIREMENT_STATUS_META[req.status].label }}
      </span>
    </div>

    <!-- 状态机按钮 -->
    <div class="flex gap-2 flex-wrap">
      <UiButton v-if="canSubmit" :icon="Send" variant="primary" @click="onSubmit">提交评审</UiButton>
      <UiButton v-if="canApproveReject" :icon="CheckCircle" variant="primary" @click="onApprove">批准</UiButton>
      <UiButton v-if="canApproveReject" :icon="XCircle" variant="danger" @click="onReject">驳回</UiButton>
      <UiButton v-if="canArchive" :icon="Archive" variant="ghost" @click="onArchive">归档</UiButton>
      <UiButton v-if="canReopen" :icon="RotateCcw" variant="ghost" @click="onReopen">重启为草稿</UiButton>
    </div>

    <!-- 正文 -->
    <section class="bg-white rounded-lg p-6 border border-zinc-200">
      <h2 class="font-medium text-zinc-700 mb-3">需求正文</h2>
      <RichViewer :value="req.content ?? ''" />
    </section>

    <!-- 关联 Story -->
    <section class="bg-white rounded-lg p-6 border border-zinc-200">
      <h2 class="font-medium text-zinc-700 mb-3 flex items-center gap-2">
        <Link2 :size="16" />关联 Story ({{ links.length }})
      </h2>
      <div v-if="links.length" class="space-y-2 mb-4">
        <div
          v-for="l in links"
          :key="l.work_item_id"
          class="flex items-center gap-3 p-2 rounded hover:bg-zinc-50"
        >
          <span class="font-mono text-xs text-zinc-500 w-20">{{ l.key }}</span>
          <span class="flex-1">{{ l.title }}</span>
          <UiButton size="sm" variant="ghost" @click="onRemoveLink(l.work_item_id)">解除</UiButton>
        </div>
      </div>

      <div class="border-t border-zinc-100 pt-3">
        <p class="text-xs text-zinc-500 mb-2">可关联的 Story:</p>
        <div class="flex flex-wrap gap-2">
          <button
            v-for="s in availableStories"
            :key="s.id"
            class="px-2 py-1 text-xs border border-zinc-200 rounded hover:bg-zinc-100"
            @click="onAddLink(s.id)"
          >
            + {{ s.key }} {{ s.title }}
          </button>
        </div>
      </div>
    </section>

    <!-- 评审时间线 -->
    <section class="bg-white rounded-lg p-6 border border-zinc-200">
      <h2 class="font-medium text-zinc-700 mb-3">评审时间线</h2>
      <ol class="space-y-3">
        <li
          v-for="rv in reviews"
          :key="rv.id"
          class="flex gap-3 text-sm"
        >
          <span class="text-xs text-zinc-400 w-32">{{ new Date(rv.created_at).toLocaleString('zh-CN') }}</span>
          <span class="font-medium">{{ rv.action }}</span>
          <span v-if="rv.reason" class="text-zinc-600">— {{ rv.reason }}</span>
        </li>
        <li v-if="!reviews.length" class="text-zinc-400 text-sm">暂无评审动作</li>
      </ol>
    </section>
  </div>
</template>
```

- [ ] **Step 2: type-check + 手测**

```bash
cd apps/admin && pnpm type-check && pnpm dev &
# 浏览器: 进入某个需求详情 → 走一遍 submit → approve → archive → reopen 链路
```

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/views/project/RequirementDetail.vue
git commit -m "feat(admin): 需求详情页 —— 状态机操作 + 关联 Story + 评审时间线"
```

---

### Task 13: 项目 Wiki 页(5 页固定骨架)

**Files:**
- Modify: `apps/admin/src/views/project/ProjectWiki.vue`(替换占位)

- [ ] **Step 1: 完整实现 ProjectWiki.vue**

```vue
<!-- apps/admin/src/views/project/ProjectWiki.vue -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Compass, Users, LayoutGrid, Milestone, Swords, Save } from 'lucide-vue-next'
import { toast, UiButton } from '@/ui'
import { RichEditor } from '@/components/rich'
import {
  listWikiPages,
  updateWikiPage,
  WIKI_PAGES,
  type WikiPage,
  type WikiSlug,
} from '@/api/wiki'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))
const currentSlug = computed<WikiSlug>(() => (route.params.slug as WikiSlug) ?? 'vision')

const ICON_MAP: Record<WikiSlug, typeof Compass> = {
  vision: Compass,
  personas: Users,
  'feature-matrix': LayoutGrid,
  roadmap: Milestone,
  competitive: Swords,
}

const pages = ref<WikiPage[]>([])
const editing = ref<string>('')
const saving = ref(false)
const current = computed(() => pages.value.find(p => p.slug === currentSlug.value))

async function refresh() {
  pages.value = await listWikiPages(projectId.value)
  editing.value = current.value?.content ?? ''
}

onMounted(refresh)

watch(currentSlug, () => {
  editing.value = current.value?.content ?? ''
})

function goSlug(slug: WikiSlug) {
  router.push({ name: 'project-wiki-page', params: { id: projectId.value, slug } })
}

async function save() {
  if (!current.value) return
  saving.value = true
  try {
    const updated = await updateWikiPage(projectId.value, current.value.slug, { content: editing.value })
    pages.value = pages.value.map(p => (p.slug === updated.slug ? updated : p))
    toast.success('已保存')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="flex h-[calc(100vh-120px)]">
    <!-- 左侧 5 页导航 -->
    <aside class="w-56 border-r border-zinc-200 bg-white">
      <ul class="p-2">
        <li
          v-for="p in WIKI_PAGES"
          :key="p.slug"
          class="flex items-center gap-2 px-3 py-2 rounded cursor-pointer text-sm"
          :class="
            p.slug === currentSlug
              ? 'bg-emerald-50 text-emerald-700'
              : 'hover:bg-zinc-50 text-zinc-600'
          "
          @click="goSlug(p.slug)"
        >
          <component :is="ICON_MAP[p.slug]" :size="16" />
          <span>{{ p.title }}</span>
        </li>
      </ul>
    </aside>

    <!-- 右侧编辑区 -->
    <main class="flex-1 flex flex-col overflow-hidden">
      <div class="flex items-center gap-2 px-6 py-3 border-b border-zinc-200 bg-white">
        <h2 class="font-medium">{{ current?.title ?? '加载中…' }}</h2>
        <span v-if="current?.updated_at" class="text-xs text-zinc-400">
          最近更新于 {{ new Date(current.updated_at).toLocaleString('zh-CN') }}
        </span>
        <div class="flex-1" />
        <UiButton variant="primary" :icon="Save" :loading="saving" @click="save">保存</UiButton>
      </div>
      <div class="flex-1 overflow-auto p-6">
        <RichEditor v-model="editing" />
      </div>
    </main>
  </div>
</template>
```

- [ ] **Step 2: type-check + 手测**

```bash
cd apps/admin && pnpm type-check && pnpm dev &
# 浏览器: 进项目 → 产品 Wiki Tab → 5 页都能切 + vision 页编辑保存
```

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/views/project/ProjectWiki.vue
git commit -m "feat(admin): 项目 Wiki 页 —— 5 页固定骨架 + 即编即存"
```

---

### Task 14: WorkItemDialog 加"被需求关联"反向区段

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`(仅 Story 类型时显示新区段)

- [ ] **Step 1: 在 Story 详情/编辑模式追加反向只读区段**

打开 `WorkItemDialog.vue`,在 setup 顶部追加:

```ts
import { listWorkItemRequirements, type LinkedRequirement } from '@/api/requirements'

const linkedRequirements = ref<LinkedRequirement[]>([])

async function loadLinkedRequirements() {
  if (props.editingId && currentType.value === 'story') {
    try {
      linkedRequirements.value = await listWorkItemRequirements(props.editingId)
    } catch {
      linkedRequirements.value = []
    }
  } else {
    linkedRequirements.value = []
  }
}
```

在原本的 `watch(() => [props.modelValue, props.editingId], ...)` 块内追加调用:

```ts
await loadLinkedRequirements()
```

- [ ] **Step 2: 模板里加只读区段**

在 Bug 字段区段下方(或附件区段附近)插入:

```vue
<section
  v-if="currentType === 'story' && linkedRequirements.length"
  class="border-t border-zinc-100 pt-4 mt-4"
>
  <h4 class="text-sm text-zinc-600 mb-2">被这些需求关联:</h4>
  <ul class="space-y-1">
    <li
      v-for="r in linkedRequirements"
      :key="r.requirement_id"
      class="flex items-center gap-2 text-sm"
    >
      <span class="font-mono text-xs text-zinc-500">{{ r.key }}</span>
      <RouterLink
        :to="{
          name: 'project-requirement-detail',
          params: { id: $route.params.id, reqId: r.requirement_id },
        }"
        class="text-emerald-600 hover:underline"
      >
        {{ r.title }}
      </RouterLink>
    </li>
  </ul>
</section>
```

> 确认顶部已 import `import { RouterLink } from 'vue-router'`(若未 import 则加上)。

- [ ] **Step 3: type-check + 手测**

```bash
cd apps/admin && pnpm type-check && pnpm dev &
# 浏览器: 进 Story 编辑(已被某需求关联的那一个)→ 应看到只读"被这些需求关联"区段
```

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/components/WorkItemDialog.vue
git commit -m "feat(admin): Story 详情显示反向关联需求列表"
```

---

## Phase D — 收尾

### Task 15: seed-demo.py 补 demo 需求 + Wiki 内容

**Files:**
- Modify: `scripts/seed-demo.py`

- [ ] **Step 1: 在 seed-demo.py 中追加 demo 需求模板**

打开 `scripts/seed-demo.py`,在工作项模板之后追加:

```python
# 每个项目的 demo 需求(title, priority, content_md, target_status)
DEMO_REQUIREMENTS = {
    "FE": [
        ("用户中心改版 PRD", "p1",
         "## 背景\n用户中心首页信息密度过高,需重新设计...\n\n## 目标\n降低关键操作的视觉成本",
         "approved"),
        ("暗色主题切换", "p2",
         "## 背景\n持续办公场景下需要暗色主题支持...\n\n## 关键点\n- 主题持久化\n- 系统跟随",
         "reviewing"),
    ],
    "BE": [
        ("审计日志接口", "p1",
         "## 背景\n合规需要,所有写操作需可追溯\n\n## API\n`GET /audit-logs?actor=&action=&since=`",
         "approved"),
    ],
    "MOB": [
        ("扫码登录方案", "p1",
         "## 背景\n移动端需要快速登录入口\n\n## 流程\nWeb 端展示二维码 → 移动端扫码确认 → Web 端登录态生效",
         "draft"),
    ],
}

# 每个项目的 Wiki vision 页 demo 内容
DEMO_WIKI_VISION = {
    "FE":   "## 产品定位\n面向小团队的 Web 前端协作模块,以工程效率与设计一致性为核心",
    "BE":   "## 产品定位\nWorksy 后端 API 服务,提供敏捷协作的数据底座",
    "MOB":  "## 产品定位\nWorksy 移动端,聚焦看板查看与通知响应",
    "DSGN": "## 产品定位\nWorksy 设计中台,统一组件库与设计语言",
    "OPS":  "## 产品定位\nWorksy 平台运营,负责上线、监控与告警",
}
```

- [ ] **Step 2: 加创建函数**

```python
def ensure_requirement(token, project_id, project_key, title, priority, content, target_status):
    """创建需求,并按目标状态走 transition 链路。"""
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    # 1) 创建草稿
    resp = requests.post(
        f"{API}/projects/{project_id}/requirements",
        headers=headers,
        json={"title": title, "content": content, "priority": priority},
    )
    if resp.status_code != 200:
        print(f"  ⚠ create requirement '{title}' failed: {resp.status_code} {resp.text}")
        return
    req = resp.json()
    print(f"  ✓ requirement {req['key']} 已创建 (draft)")

    # 2) 按目标状态推
    if target_status in ("reviewing", "approved", "archived"):
        requests.post(f"{API}/requirements/{req['id']}/submit", headers=headers, json={})
    if target_status in ("approved", "archived"):
        requests.post(f"{API}/requirements/{req['id']}/approve", headers=headers, json={})
    if target_status == "archived":
        requests.post(f"{API}/requirements/{req['id']}/archive", headers=headers, json={})


def ensure_wiki_vision(token, project_id, content):
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    # GET 触发 lazy-init
    requests.get(f"{API}/projects/{project_id}/wiki/pages", headers=headers)
    # PATCH vision
    resp = requests.patch(
        f"{API}/projects/{project_id}/wiki/pages/vision",
        headers=headers,
        json={"content": content},
    )
    if resp.status_code == 200:
        print(f"  ✓ wiki vision 已写入")
```

- [ ] **Step 3: 在主循环里调用**

找到现有遍历项目 + 创建工作项的 loop,在每个 project 处理结束前追加:

```python
    # 创建 demo 需求
    for title, priority, content, target_status in DEMO_REQUIREMENTS.get(project_key, []):
        ensure_requirement(boss_token, project_id, project_key, title, priority, content, target_status)

    # 写 wiki vision
    if project_key in DEMO_WIKI_VISION:
        ensure_wiki_vision(boss_token, project_id, DEMO_WIKI_VISION[project_key])
```

- [ ] **Step 4: 跑一遍验证**

```bash
# 确保 backend 跑着
cd backend && cargo run &
sleep 5

# 重置数据(可选,慎用):
# docker compose down -v && docker compose up -d && cargo run &  # 完全干净环境

python3 scripts/seed-demo.py
```

预期输出有 `requirement FE-REQ-N 已创建 (draft)` + `wiki vision 已写入` 等行。

```bash
# 验证
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' -d '{"username":"boss","password":"boss123"}' | jq -r .token)
curl -s http://localhost:18090/api/projects/1/requirements -H "authorization: Bearer $TOKEN" | jq 'length'
# 预期: 至少 2(FE 有 2 条 demo)
```

- [ ] **Step 5: 关停 + Commit**

```bash
pkill -f "worksy-backend"
git add scripts/seed-demo.py
git commit -m "chore(seed): demo 需求 + Wiki vision 内容,seed 跑完即可体验 iter/1"
```

---

### Task 16: 验收路径手测 + 合 dev 提议

**Files:** (无文件改动,这是验收任务)

- [ ] **Step 1: 跑完整启动**

```bash
./scripts/start-services.sh restart
# 或者纯手动
docker compose up -d && cd backend && cargo run &
cd apps/admin && pnpm dev &
sleep 8
python3 scripts/seed-demo.py  # 一次性 seed 全套
```

- [ ] **Step 2: 浏览器走 11 条验收路径**

逐项打勾(对齐 spec §11):

- [ ] 11 表 → 16 表,启动后 `\dt` 看到全部表
- [ ] 5 态状态机:在 FE 项目 → 产品需求 → 进任一个 draft → submit → approve → archive → reopen,UI 上 4 次状态切换正确
- [ ] 非法迁移被后端拦:用 curl 在 draft 直接 archive,看 409
- [ ] Story 关联:进一个 approved 需求 → 在"关联 Story"区段挂一个 → Story 详情显示"被这些需求关联"
- [ ] Wiki 5 页:进 FE 项目 → 产品 Wiki → 5 页都能切,vision 页 demo 内容能看到
- [ ] Wiki 编辑保存:改 vision 内容点保存 → 刷新页面仍在
- [ ] PreviewDialog × 5:在某个需求详情 → 附件区段上传 5 类样本(`.png` / `.pdf` / `.mp4` / `.mp3` / `.txt`),逐个预览成功
- [ ] MIME 黑名单: 上传 `.sh` 文件 → 失败提示
- [ ] 通知:用 boss 提交一个需求,切到 evan(pm)账号看通知铃铛是否新增未读
- [ ] `cargo check` 全绿
- [ ] `pnpm type-check` 全绿

- [ ] **Step 3: 关停服务**

```bash
./scripts/start-services.sh stop
```

- [ ] **Step 4: 准备合 dev(交付节点)**

在用户明确批准后再做合并 — 默认不要自动合,这里只给操作清单:

```bash
# 切到 dev
git checkout dev

# 合 iter/1(不 fast-forward,保留迭代分支边界)
git merge --no-ff iter/1 -m "merge: iter/1 完成 —— 产品文档能力增强"

# 删除迭代分支(可选,通常保留)
# git branch -d iter/1
```

> 此 Step 在执行 plan 时**不要自动跑** — 由用户在最终验收后手动触发或显式批准。

- [ ] **Step 5: 最终 commit(可选,如果有遗漏改动)**

```bash
git status   # 应该已经 clean
git log --oneline iter/1 ^dev
```

预期: 15 笔提交左右(对应 Task 1-15)。

---

## Self-Review 结果

**1. Spec 覆盖检查**:逐节对照 spec §1-§11

| Spec 节 | 实现位置 |
|---|---|
| §1 范围 | Task 1-15 整体 |
| §2.1 requirements 表 | Task 1 + Task 2 |
| §2.1 requirement_reviews 表 | Task 1 + Task 2 |
| §2.1 requirement_revisions 表 | Task 1 + Task 2(占位) |
| §2.1 requirement_story_links 表 | Task 1 + Task 2 + Task 5 |
| §2.1 wiki_pages 表 | Task 1 + Task 2 + Task 6 |
| §2.2 attachments 扩展 | Task 7 |
| §2.3 迁移策略 | Task 1(IF NOT EXISTS 风格) |
| §3 状态机 | Task 4(can_transition + 5 endpoint) |
| §4 权限 | Task 3-7 (ensure_role_in 各处) |
| §5 API 蓝图 | Task 3-7 全覆盖 |
| §6 前端蓝图 | Task 8-14 |
| §7 通知 5 事件 | Task 4 Step 5(emit_simple 接 dispatch) |
| §8 测试要点 | 每个 Task 的"手测"步骤 |
| §9 iter/2 接口预留 | Task 1 表结构通用 + Task 7 attachments 开放 |
| §10 风险 | 文中 inline 处理(降级、容错) |
| §11 验收清单 | Task 16 |

**2. Placeholder 扫描**:

- ❗ Task 7 Step 5 中 `ensure_can_read` 写了 `todo!()` 注释,这是为了引导工程师"从现有 download 逻辑提取",但严格说这是个 placeholder。**已在该段下方加注:"如果 attachments.rs 现有 download_attachment 已经做了同样的权限链,把那段提成 pub async fn ensure_can_read(...)"** — 即不写新代码,只是 refactor 既有。这是明确指令,不算 placeholder。
- Task 4 Step 1 让工程师 "记录 NotifyDispatcher::emit 的签名" — 这是探查步骤,不算 placeholder,且 Step 5 给出了兜底新方法 `emit_simple` 的实现。

**3. 类型一致性**:

- `Requirement` 字段(后端 `RequirementView` + 前端 `Requirement` 接口)严格对齐:id / project_id / key / title / content / status / priority / author_id / extras / created_at / updated_at ✓
- 状态字符串后端常量(STATUS_DRAFT/...)与前端 `RequirementStatus` 字面量类型 ✓
- API path 后端注册与前端调用一致:`/projects/:id/requirements` / `/requirements/:id` / `/requirements/:id/submit` 等 ✓
- WIKI_SLUGS 后端常量 5 值 vs 前端 WIKI_PAGES 5 项 ✓ slug 字符串完全相同

无发现需要修正的不一致项。

---

**计划完成,共 16 个 Task / ~130 个 step,已保存到 `docs/superpowers/plans/2026-05-25-iter1-product-docs.md`。**

两种执行模式可选:

**1. Subagent-Driven(推荐)** — 我每个 Task 派一个全新 subagent 实现,Task 间我做 review,迭代快,主上下文不被实现细节淹没
**2. Inline Execution** — 当前 session 内连续执行,按 checkpoint 暂停 review

请选一种:🤖 / 🖋️
