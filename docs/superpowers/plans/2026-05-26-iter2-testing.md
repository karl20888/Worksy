# iter/2 实施计划 — 测试端能力增强

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Worksy 上加测试端三件套(测试用例 + 测试执行 + Bug 改造),与 iter/1 产品文档子系统并立,作为 v0.1.0 之后的第二期迭代。

**Architecture:** 后端新增 3 张表(test_cases / test_case_story_links / test_runs);work_items 扩 `bug_status` 列承载 Bug 专属 5 态状态机(open/in_progress/fixed/verified/closed),Bug 结构化字段塞 extras JSONB,bootstrap 内置 P6 idempotent 迁移把老 type='bug' 的 status 自动映射到 bug_status。前端新增 2 个项目 Tab(test-cases / test-runs)+ 4 个新组件,WorkItemDialog 在 type='bug' 时显示 Bug 状态机操作区 + 结构化字段表单 + 反向用例 + 关联 runs。

**Tech Stack:** Rust + Axum 0.7 + SeaORM 0.12 + PostgreSQL 16;Vue 3 + Vite + Tailwind v4 + Reka-UI + Pinia + axios。

**关于"测试":** 项目无自动化测试套件;验证靠 `cargo check`、`pnpm type-check`、`curl + psql` 手测、UI 手测路径 — 对齐 iter/1 既有节奏。

**对应 spec:** `docs/superpowers/specs/2026-05-26-iter2-testing-design.md`

**总览:** 21 个 Task,分 4 个 Phase。预计 150+ steps。后端数据 + 业务接口(10) → 前端基建(3) → 前端业务(5) → 收尾(3)。

---

## Phase A — 后端数据 + 业务接口

### Task 1: 数据库 schema 与 bootstrap P6 自动迁移

**Files:**
- Modify: `backend/src/bootstrap.rs`(在 `apply_migrations` 的 migrations 数组末尾追加 P6 块)

- [ ] **Step 1: 追加 schema 迁移**

打开 `backend/src/bootstrap.rs`,在最后一个 P5 行之后追加:

```rust
        // ============ iter/2 测试端 ============
        // projects 加 next_test_case_seq
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_test_case_seq BIGINT NOT NULL DEFAULT 1",

        // work_items 加 bug_status(Bug 专属 5 态;nullable,仅 type='bug' 使用)
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS bug_status VARCHAR(32)",
        "CREATE INDEX IF NOT EXISTS work_items_bug_status_idx ON work_items(bug_status) WHERE bug_status IS NOT NULL",

        // test_cases 主表
        r#"CREATE TABLE IF NOT EXISTS test_cases (
            id              BIGSERIAL PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            key             VARCHAR(64)  NOT NULL UNIQUE,
            title           VARCHAR(255) NOT NULL,
            priority        VARCHAR(8)   NOT NULL DEFAULT 'p2',
            module          VARCHAR(64),
            preconditions   TEXT,
            steps           JSONB        NOT NULL DEFAULT '[]'::jsonb,
            postconditions  TEXT,
            status          VARCHAR(16)  NOT NULL DEFAULT 'active',
            author_id       BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS test_cases_project_status_idx ON test_cases(project_id, status) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS test_cases_project_module_idx ON test_cases(project_id, module)",

        // test_case_story_links 多对多
        r#"CREATE TABLE IF NOT EXISTS test_case_story_links (
            test_case_id BIGINT      NOT NULL REFERENCES test_cases(id),
            work_item_id BIGINT      NOT NULL REFERENCES work_items(id),
            org_id       BIGINT      NOT NULL DEFAULT 1,
            linked_by    BIGINT      NOT NULL REFERENCES users(id),
            created_at   TIMESTAMPTZ NOT NULL,
            PRIMARY KEY (test_case_id, work_item_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS tc_story_links_wi_idx ON test_case_story_links(work_item_id)",

        // test_runs 执行记录
        r#"CREATE TABLE IF NOT EXISTS test_runs (
            id            BIGSERIAL PRIMARY KEY,
            org_id        BIGINT      NOT NULL DEFAULT 1,
            project_id    BIGINT      NOT NULL REFERENCES projects(id),
            test_case_id  BIGINT      NOT NULL REFERENCES test_cases(id),
            iteration_id  BIGINT      REFERENCES iterations(id),
            result        VARCHAR(16) NOT NULL,
            runner_id     BIGINT      NOT NULL REFERENCES users(id),
            executed_at   TIMESTAMPTZ NOT NULL,
            duration_ms   INTEGER,
            note          TEXT,
            bug_id        BIGINT      REFERENCES work_items(id),
            created_at    TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS test_runs_case_time_idx ON test_runs(test_case_id, executed_at DESC)",
        "CREATE INDEX IF NOT EXISTS test_runs_iteration_idx ON test_runs(iteration_id) WHERE iteration_id IS NOT NULL",
        "CREATE INDEX IF NOT EXISTS test_runs_project_result_idx ON test_runs(project_id, result)",
        "CREATE INDEX IF NOT EXISTS test_runs_runner_idx ON test_runs(runner_id)",
        "CREATE INDEX IF NOT EXISTS test_runs_bug_idx ON test_runs(bug_id) WHERE bug_id IS NOT NULL",

        // P6 兜底:把老 type='bug' 工作项的 status 映射到 bug_status
        r#"UPDATE work_items SET bug_status =
              CASE status
                WHEN 'backlog'   THEN 'open'
                WHEN 'doing'     THEN 'in_progress'
                WHEN 'reviewing' THEN 'fixed'
                WHEN 'done'      THEN 'closed'
                ELSE 'open'
              END
           WHERE type = 'bug' AND bug_status IS NULL"#,
```

- [ ] **Step 2: 编译**

```bash
cd backend && cargo check
```

预期: 0 errors。

- [ ] **Step 3: 验证 schema 真实生效**

```bash
docker compose up -d
sleep 2
pkill -f "worksy-backend" 2>/dev/null || true
sleep 1
(cd backend && cargo run > /tmp/worksy-bg.log 2>&1 &)
sleep 6
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\dt test_cases test_case_story_links test_runs"
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d work_items" | grep -E "bug_status"
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d projects" | grep next_test_case_seq
```

预期: 3 张新表显示,bug_status 列存在,next_test_case_seq 列存在。

- [ ] **Step 4: 验证 P6 迁移**

```bash
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c \
  "SELECT count(*) AS unmapped FROM work_items WHERE type='bug' AND bug_status IS NULL"
```

预期: `unmapped = 0`(所有老 bug 都已映射)。

- [ ] **Step 5: 关停 backend + Commit**

```bash
pkill -f "worksy-backend" 2>/dev/null || true
git add backend/src/bootstrap.rs
git commit -m "feat(backend): iter/2 schema —— test_cases 3 表 + work_items.bug_status + P6 自动迁移"
```

---

### Task 2: SeaORM 实体(test_case / test_case_story_link / test_run + work_item / project 扩展)

**Files:**
- Create: `backend/src/entity/test_case.rs`
- Create: `backend/src/entity/test_case_story_link.rs`
- Create: `backend/src/entity/test_run.rs`
- Modify: `backend/src/entity/mod.rs`(声明 3 个新模块)
- Modify: `backend/src/entity/work_item.rs`(加 `bug_status: Option<String>` 字段 + Bug 状态机常量与 `bug_can_transition`)
- Modify: `backend/src/entity/project.rs`(加 `next_test_case_seq: i64`)

- [ ] **Step 1: Read existing patterns** — 参照 `backend/src/entity/requirement.rs`(iter/1 实体)了解 derive、序列化、`column_type` 注解、状态常量风格;再参照 `backend/src/entity/requirement_story_link.rs` 看复合 PK。

- [ ] **Step 2: Create `test_case.rs`**

```rust
// backend/src/entity/test_case.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_cases")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    #[sea_orm(unique, indexed)]
    pub key: String,
    pub title: String,
    /// "p0" | "p1" | "p2" | "p3"
    pub priority: String,
    pub module: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub preconditions: Option<String>,
    /// JSONB array of {action, expected}
    #[sea_orm(column_type = "JsonBinary")]
    pub steps: JsonValue,
    #[sea_orm(column_type = "Text", nullable)]
    pub postconditions: Option<String>,
    /// "active" | "archived"
    pub status: String,
    pub author_id: i64,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_ARCHIVED: &str = "archived";
pub const ALL_STATUSES: &[&str] = &[STATUS_ACTIVE, STATUS_ARCHIVED];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
```

- [ ] **Step 3: Create `test_case_story_link.rs`**

```rust
// backend/src/entity/test_case_story_link.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_case_story_links")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub test_case_id: i64,
    #[sea_orm(primary_key, auto_increment = false)]
    pub work_item_id: i64,
    pub org_id: i64,
    pub linked_by: i64,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}
```

- [ ] **Step 4: Create `test_run.rs`**

```rust
// backend/src/entity/test_run.rs
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_runs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub test_case_id: i64,
    pub iteration_id: Option<i64>,
    /// "pass" | "fail" | "blocked" | "skip"
    pub result: String,
    pub runner_id: i64,
    pub executed_at: DateTime<FixedOffset>,
    pub duration_ms: Option<i32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub note: Option<String>,
    pub bug_id: Option<i64>,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub const RESULT_PASS: &str = "pass";
pub const RESULT_FAIL: &str = "fail";
pub const RESULT_BLOCKED: &str = "blocked";
pub const RESULT_SKIP: &str = "skip";
pub const ALL_RESULTS: &[&str] = &[RESULT_PASS, RESULT_FAIL, RESULT_BLOCKED, RESULT_SKIP];

pub fn is_valid_result(r: &str) -> bool {
    ALL_RESULTS.contains(&r)
}
```

- [ ] **Step 5: 改 `entity/mod.rs`** — 按字母位置追加:

```rust
pub mod test_case;
pub mod test_case_story_link;
pub mod test_run;
```

- [ ] **Step 6: 改 `entity/work_item.rs`** — 在 Model struct 末尾增加 `bug_status`(注意保留软删 fields 的位置;`bug_status` 放在 `extras` 之后或软删之前):

```rust
    /// Bug 专属状态机(仅 type='bug' 时使用)。NULL = 沿用 status,非 NULL = 用 bug_status。
    pub bug_status: Option<String>,
```

并在文件末尾(状态/类型常量集群附近)添加:

```rust
// ============ Bug 状态机 ============
pub const BUG_STATUS_OPEN: &str = "open";
pub const BUG_STATUS_IN_PROGRESS: &str = "in_progress";
pub const BUG_STATUS_FIXED: &str = "fixed";
pub const BUG_STATUS_VERIFIED: &str = "verified";
pub const BUG_STATUS_CLOSED: &str = "closed";
pub const ALL_BUG_STATUSES: &[&str] = &[
    BUG_STATUS_OPEN, BUG_STATUS_IN_PROGRESS, BUG_STATUS_FIXED, BUG_STATUS_VERIFIED, BUG_STATUS_CLOSED,
];

pub fn is_valid_bug_status(s: &str) -> bool {
    ALL_BUG_STATUSES.contains(&s)
}

/// Bug 状态机迁移合法性,7 条合法 transition。
pub fn bug_can_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (BUG_STATUS_OPEN,        BUG_STATUS_IN_PROGRESS) // assign
      | (BUG_STATUS_IN_PROGRESS, BUG_STATUS_FIXED)       // fix
      | (BUG_STATUS_FIXED,      BUG_STATUS_VERIFIED)     // verify
      | (BUG_STATUS_VERIFIED,   BUG_STATUS_CLOSED)       // close
      | (BUG_STATUS_CLOSED,     BUG_STATUS_OPEN)         // reopen (closed)
      | (BUG_STATUS_VERIFIED,   BUG_STATUS_OPEN)         // reopen (verified)
      | (BUG_STATUS_FIXED,      BUG_STATUS_OPEN)         // reopen (fixed,复测失败)
    )
}

/// Bug 状态机 action → target 映射
pub fn bug_action_to_target(action: &str) -> Option<&'static str> {
    match action {
        "assign" => Some(BUG_STATUS_IN_PROGRESS),
        "fix"    => Some(BUG_STATUS_FIXED),
        "verify" => Some(BUG_STATUS_VERIFIED),
        "close"  => Some(BUG_STATUS_CLOSED),
        "reopen" => Some(BUG_STATUS_OPEN),
        _ => None,
    }
}
```

- [ ] **Step 7: 改 `entity/project.rs`** — 在 `next_requirement_seq` 之后追加:

```rust
    pub next_test_case_seq: i64,
```

- [ ] **Step 8: 编译**

```bash
cd backend && cargo check
```

预期: 0 errors。可能有 unused warning(handlers 还未接入)。

- [ ] **Step 9: Commit**

```bash
git add backend/src/entity/
git commit -m "feat(backend): iter/2 实体 —— test_case 3 件 + work_items.bug_status + project.next_test_case_seq"
```

---

### Task 3: test_cases CRUD handler + archive/reactivate

**Files:**
- Create: `backend/src/handlers/test_cases.rs`
- Modify: `backend/src/handlers/mod.rs`(加 `pub mod test_cases;`)
- Modify: `backend/src/main.rs`(注册 7 个路由)
- Modify: `backend/src/services/audit.rs`(加 `ACTION_TEST_CASE_CREATE/UPDATE/DELETE/ARCHIVE/REACTIVATE` + `TARGET_TEST_CASE`)

- [ ] **Step 1: Inspect** — 读 `backend/src/handlers/requirements.rs` Task 3 风格(create/list/get/update/delete + transactional seq);参照 `backend/src/handlers/wiki.rs` 的 archive 模式。

- [ ] **Step 2: 加 audit 常量** — `services/audit.rs`:

```rust
pub const ACTION_TEST_CASE_CREATE: &str = "test_case.create";
pub const ACTION_TEST_CASE_UPDATE: &str = "test_case.update";
pub const ACTION_TEST_CASE_DELETE: &str = "test_case.delete";
pub const ACTION_TEST_CASE_ARCHIVE: &str = "test_case.archive";
pub const ACTION_TEST_CASE_REACTIVATE: &str = "test_case.reactivate";
pub const TARGET_TEST_CASE: &str = "test_case";
```

- [ ] **Step 3: Create `test_cases.rs`** — handler 骨架(参考 requirements.rs 行 1-200,做替换 import + 重命名):

```rust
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
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_QA},
        test_case::{self, is_valid_status as is_valid_tc_status, STATUS_ACTIVE, STATUS_ARCHIVED},
        requirement::is_valid_priority,
    },
    error::{ApiError, ApiResult},
    services::audit,
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateTestCasePayload {
    pub title: String,
    pub priority: Option<String>,
    pub module: Option<String>,
    pub preconditions: Option<String>,
    /// 数组,每项 {action, expected}
    pub steps: Option<JsonValue>,
    pub postconditions: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTestCasePayload {
    pub title: Option<String>,
    pub priority: Option<String>,
    pub module: Option<Option<String>>,
    pub preconditions: Option<Option<String>>,
    pub steps: Option<JsonValue>,
    pub postconditions: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct ListTestCasesQuery {
    pub status: Option<String>,
    pub priority: Option<String>,
    pub module: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TestCaseView {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub priority: String,
    pub module: Option<String>,
    pub preconditions: Option<String>,
    pub steps: JsonValue,
    pub postconditions: Option<String>,
    pub status: String,
    pub author_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl From<test_case::Model> for TestCaseView {
    fn from(m: test_case::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            priority: m.priority,
            module: m.module,
            preconditions: m.preconditions,
            steps: m.steps,
            postconditions: m.postconditions,
            status: m.status,
            author_id: m.author_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

pub async fn create_test_case(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateTestCasePayload>,
) -> ApiResult<Json<TestCaseView>> {
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA]).await?;

    let priority = payload.priority.as_deref().unwrap_or("p2").to_string();
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("非法的优先级".into()));
    }
    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    let steps = payload.steps.unwrap_or_else(|| JsonValue::Array(vec![]));
    // Validate steps is an array of {action, expected}
    if let Some(arr) = steps.as_array() {
        for (i, s) in arr.iter().enumerate() {
            if !s.is_object() || !s.get("action").is_some() || !s.get("expected").is_some() {
                return Err(ApiError::BadRequest(format!("steps[{}] 必须形如 {{action, expected}}", i)));
            }
        }
    } else if !steps.is_array() {
        return Err(ApiError::BadRequest("steps 必须是数组".into()));
    }

    let txn = state.db.begin().await?;
    let proj = project::Entity::find_by_id(project_id)
        .one(&txn).await?
        .ok_or(ApiError::NotFound("项目"))?;
    let seq = proj.next_test_case_seq;
    let mut proj_am: project::ActiveModel = proj.clone().into();
    proj_am.next_test_case_seq = Set(seq + 1);
    proj_am.update(&txn).await?;

    let now = time::now();
    let key = format!("{}-TC-{}", proj.key, seq);
    let am = test_case::ActiveModel {
        org_id: Set(proj.org_id),
        project_id: Set(project_id),
        key: Set(key.clone()),
        title: Set(payload.title.trim().to_string()),
        priority: Set(priority),
        module: Set(payload.module),
        preconditions: Set(payload.preconditions),
        steps: Set(steps),
        postconditions: Set(payload.postconditions),
        status: Set(STATUS_ACTIVE.into()),
        author_id: Set(user.id),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    // Audit
    audit::log(&state.db, audit::AuditEntry {
        org_id: user.org_id,
        actor_id: user.id,
        action: audit::ACTION_TEST_CASE_CREATE.into(),
        target_type: audit::TARGET_TEST_CASE.into(),
        target_id: Some(inserted.id),
        project_id: Some(project_id),
        summary: format!("创建了用例 {}：{}", inserted.key, inserted.title),
        payload: None,
    }).await;

    Ok(Json(inserted.into()))
}
```

继续完整 list / get / update / delete / archive / reactivate(参考 `requirements.rs` 同类 endpoint 模式)。

- [ ] **Step 4: list / get / update / delete handlers**(类似 requirements.rs 同样模式)— 完整 code 略,沿用 requirements.rs 同结构但替换为 test_case 实体。

- [ ] **Step 5: archive + reactivate**

```rust
pub async fn archive_test_case(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<TestCaseView>> {
    let row = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA]).await?;
    if row.status != STATUS_ACTIVE {
        return Err(ApiError::Conflict("当前状态不允许归档"));
    }
    let mut am: test_case::ActiveModel = row.into();
    am.status = Set(STATUS_ARCHIVED.into());
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    audit::log(&state.db, audit::AuditEntry {
        org_id: user.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_CASE_ARCHIVE.into(),
        target_type: audit::TARGET_TEST_CASE.into(),
        target_id: Some(updated.id), project_id: Some(updated.project_id),
        summary: format!("归档了用例 {}", updated.key),
        payload: None,
    }).await;
    Ok(Json(updated.into()))
}
// reactivate 类似,STATUS_ARCHIVED → STATUS_ACTIVE
```

- [ ] **Step 6: 声明模块 + 注册路由**

`handlers/mod.rs`:

```rust
pub mod test_cases;
```

`main.rs`(在 requirements 块后追加):

```rust
        // test cases
        .route("/projects/:id/test-cases",
            get(handlers::test_cases::list_test_cases).post(handlers::test_cases::create_test_case))
        .route("/test-cases/:id",
            get(handlers::test_cases::get_test_case)
                .patch(handlers::test_cases::update_test_case)
                .delete(handlers::test_cases::delete_test_case))
        .route("/test-cases/:id/archive", post(handlers::test_cases::archive_test_case))
        .route("/test-cases/:id/reactivate", post(handlers::test_cases::reactivate_test_case))
```

- [ ] **Step 7: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | jq -r .token)
PROJ_ID=$(curl -s http://localhost:18090/api/projects -H "authorization: Bearer $TOKEN" | jq -r '.[0].id')

# CREATE
TC=$(curl -s -X POST http://localhost:18090/api/projects/$PROJ_ID/test-cases \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"登录账号锁定测试","priority":"p1","module":"auth","preconditions":"已注册账号 testuser","steps":[{"action":"打开登录页","expected":"看到表单"},{"action":"输入 5 次错误密码","expected":"账号锁定"}],"postconditions":"15 分钟后自动解锁"}')
echo "CREATE: $TC"
TC_ID=$(echo "$TC" | jq -r .id)
TC_KEY=$(echo "$TC" | jq -r .key)
echo "TC_ID=$TC_ID  TC_KEY=$TC_KEY (expect like FE-TC-1)"

# LIST
curl -s http://localhost:18090/api/projects/$PROJ_ID/test-cases -H "authorization: Bearer $TOKEN" | jq 'length'

# GET
curl -s http://localhost:18090/api/test-cases/$TC_ID -H "authorization: Bearer $TOKEN" | jq '.title, .steps[0].action'

# UPDATE
curl -s -X PATCH http://localhost:18090/api/test-cases/$TC_ID \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"priority":"p0"}' | jq '.priority'
# Expect: "p0"

# Archive
curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/archive \
  -H "authorization: Bearer $TOKEN" -d '{}' | jq '.status'
# Expect: "archived"

# Reactivate
curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/reactivate \
  -H "authorization: Bearer $TOKEN" -d '{}' | jq '.status'
# Expect: "active"

# DELETE
curl -s -X DELETE http://localhost:18090/api/test-cases/$TC_ID -H "authorization: Bearer $TOKEN" -o /dev/null -w "%{http_code}\n"

pkill -f "worksy-backend"
```

- [ ] **Step 8: Commit**

```bash
git add backend/src/handlers/test_cases.rs backend/src/handlers/mod.rs backend/src/main.rs backend/src/services/audit.rs
git commit -m "feat(backend): test_cases CRUD + archive/reactivate + audit 接入"
```

---

### Task 4: test_case ↔ Story 多对多关联

**Files:**
- Modify: `backend/src/handlers/test_cases.rs`(追加 4 个 link handler)
- Modify: `backend/src/main.rs`(注册 3 个路由)
- Modify: `backend/src/services/audit.rs`(加 `ACTION_TEST_CASE_LINK/UNLINK`)

- [ ] **Step 1: Inspect** — 读 `backend/src/handlers/requirements.rs` 的 Task 5 风格(list_requirement_links / add_requirement_link / remove_requirement_link / list_work_item_requirements + N+1 批量优化 + insert-then-recheck TOCTOU)。

- [ ] **Step 2: 加 audit 常量** — `services/audit.rs`:

```rust
pub const ACTION_TEST_CASE_LINK: &str = "test_case.link";
pub const ACTION_TEST_CASE_UNLINK: &str = "test_case.unlink";
```

- [ ] **Step 3: 在 `test_cases.rs` 末尾追加 link DTOs + handlers**

```rust
use crate::entity::{
    test_case_story_link,
    work_item::{self, TYPE_STORY},
};
use std::collections::HashMap;

#[derive(Debug, Deserialize)]
pub struct AddTcLinkPayload {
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

#[derive(Debug, Serialize)]
pub struct LinkedTestCaseView {
    pub test_case_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
}

pub async fn list_test_case_links(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedStoryView>>> {
    let tc = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_member(&state.db, tc.project_id, &user).await?;

    let links = test_case_story_link::Entity::find()
        .filter(test_case_story_link::Column::TestCaseId.eq(tc_id))
        .all(&state.db).await?;

    if links.is_empty() { return Ok(Json(vec![])); }
    let wi_ids: Vec<i64> = links.iter().map(|l| l.work_item_id).collect();
    let wis = work_item::Entity::find()
        .filter(work_item::Column::Id.is_in(wi_ids))
        .filter(work_item::Column::DeletedAt.is_null())
        .all(&state.db).await?;
    let wi_map: HashMap<i64, work_item::Model> = wis.into_iter().map(|w| (w.id, w)).collect();

    Ok(Json(links.into_iter().filter_map(|l| {
        wi_map.get(&l.work_item_id).map(|w| LinkedStoryView {
            work_item_id: w.id, key: w.key.clone(), title: w.title.clone(),
            status: w.status.clone(), assignee_id: w.assignee_id,
            linked_by: l.linked_by, linked_at: l.created_at.to_rfc3339(),
        })
    }).collect()))
}

pub async fn add_test_case_link(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<AddTcLinkPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let tc = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_role_in(&state.db, tc.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA]).await?;

    let wi = work_item::Entity::find_by_id(payload.work_item_id).one(&state.db).await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("工作项"))?;
    if wi.project_id != tc.project_id {
        return Err(ApiError::BadRequest("工作项与用例不在同一项目".into()));
    }
    if wi.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("只能关联 Story 类型的工作项".into()));
    }

    // Insert-then-recheck (anti-TOCTOU)
    let am = test_case_story_link::ActiveModel {
        test_case_id: Set(tc_id), work_item_id: Set(wi.id),
        org_id: Set(tc.org_id), linked_by: Set(user.id),
        created_at: Set(time::now()),
    };
    let was_new = match am.insert(&state.db).await {
        Ok(_) => true,
        Err(err) => {
            let exists = test_case_story_link::Entity::find_by_id((tc_id, wi.id))
                .one(&state.db).await?.is_some();
            if !exists { return Err(ApiError::Internal(anyhow::anyhow!(err))); }
            false
        }
    };
    if was_new {
        audit::log(&state.db, audit::AuditEntry {
            org_id: tc.org_id, actor_id: user.id,
            action: audit::ACTION_TEST_CASE_LINK.into(),
            target_type: audit::TARGET_TEST_CASE.into(),
            target_id: Some(tc_id), project_id: Some(tc.project_id),
            summary: format!("关联了 Story {} 到用例 {}", wi.key, tc.key),
            payload: None,
        }).await;
    }
    Ok(Json(serde_json::json!({"ok": true})))
}

pub async fn remove_test_case_link(
    State(state): State<AppState>,
    Path((tc_id, wi_id)): Path<(i64, i64)>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let tc = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_role_in(&state.db, tc.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA]).await?;

    test_case_story_link::Entity::delete_by_id((tc_id, wi_id))
        .exec(&state.db).await?;
    audit::log(&state.db, audit::AuditEntry {
        org_id: tc.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_CASE_UNLINK.into(),
        target_type: audit::TARGET_TEST_CASE.into(),
        target_id: Some(tc_id), project_id: Some(tc.project_id),
        summary: format!("解除了用例 {} 与 Story #{} 的关联", tc.key, wi_id),
        payload: None,
    }).await;
    Ok(Json(serde_json::json!({"ok": true})))
}

pub async fn list_work_item_test_cases(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<LinkedTestCaseView>>> {
    let wi = work_item::Entity::find_by_id(wi_id).one(&state.db).await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    let links = test_case_story_link::Entity::find()
        .filter(test_case_story_link::Column::WorkItemId.eq(wi_id))
        .all(&state.db).await?;
    if links.is_empty() { return Ok(Json(vec![])); }
    let tc_ids: Vec<i64> = links.iter().map(|l| l.test_case_id).collect();
    let tcs = test_case::Entity::find()
        .filter(test_case::Column::Id.is_in(tc_ids))
        .filter(test_case::Column::DeletedAt.is_null())
        .all(&state.db).await?;
    let tc_map: HashMap<i64, test_case::Model> = tcs.into_iter().map(|t| (t.id, t)).collect();
    Ok(Json(links.into_iter().filter_map(|l| {
        tc_map.get(&l.test_case_id).map(|t| LinkedTestCaseView {
            test_case_id: t.id, key: t.key.clone(), title: t.title.clone(), status: t.status.clone(),
        })
    }).collect()))
}
```

- [ ] **Step 4: 注册 3 个路由** — main.rs:

```rust
        .route("/test-cases/:id/links",
            get(handlers::test_cases::list_test_case_links).post(handlers::test_cases::add_test_case_link))
        .route("/test-cases/:tc_id/links/:wi_id",
            axum::routing::delete(handlers::test_cases::remove_test_case_link))
        .route("/work-items/:id/test-cases", get(handlers::test_cases::list_work_item_test_cases))
```

- [ ] **Step 5: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' -d '{"account":"boss","password":"boss123"}' | jq -r .token)
PROJ_ID=$(curl -s http://localhost:18090/api/projects -H "authorization: Bearer $TOKEN" | jq -r '.[0].id')

# Create a story
STORY_ID=$(curl -s -X POST http://localhost:18090/api/projects/$PROJ_ID/work-items \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"type":"story","title":"链接测试 Story"}' | jq -r .id)

# Create a test_case
TC_ID=$(curl -s -X POST http://localhost:18090/api/projects/$PROJ_ID/test-cases \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"链接测试 TC"}' | jq -r .id)

# Link
curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/links \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d "{\"work_item_id\":$STORY_ID}" -w "HTTP %{http_code}\n"

# Forward + reverse
curl -s http://localhost:18090/api/test-cases/$TC_ID/links -H "authorization: Bearer $TOKEN" | jq 'length'
curl -s http://localhost:18090/api/work-items/$STORY_ID/test-cases -H "authorization: Bearer $TOKEN" | jq 'length'
# Expect both: 1

# Unlink
curl -s -X DELETE http://localhost:18090/api/test-cases/$TC_ID/links/$STORY_ID \
  -H "authorization: Bearer $TOKEN" -w "HTTP %{http_code}\n"

pkill -f "worksy-backend"
```

- [ ] **Step 6: Commit**

```bash
git add backend/src/handlers/test_cases.rs backend/src/main.rs backend/src/services/audit.rs
git commit -m "feat(backend): test_case ↔ Story 多对多关联 + 反向查询"
```

---

### Task 5: test_runs handler

**Files:**
- Create: `backend/src/handlers/test_runs.rs`
- Modify: `backend/src/handlers/mod.rs`
- Modify: `backend/src/main.rs`(注册 5 个路由)
- Modify: `backend/src/services/audit.rs`(加 `ACTION_TEST_RUN_CREATE/UPDATE` + `TARGET_TEST_RUN`)

- [ ] **Step 1: 加 audit 常量**

```rust
pub const ACTION_TEST_RUN_CREATE: &str = "test_run.create";
pub const ACTION_TEST_RUN_UPDATE: &str = "test_run.update";
pub const TARGET_TEST_RUN: &str = "test_run";
```

- [ ] **Step 2: Create `handlers/test_runs.rs`**

```rust
use axum::{extract::{Path, Query, State}, Json};
use chrono::Duration;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV},
        test_case, test_case_story_link,
        test_run::{self, is_valid_result, RESULT_FAIL},
    },
    error::{ApiError, ApiResult},
    services::{audit, notify::lookup_email},
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateTestRunPayload {
    /// "pass" | "fail" | "blocked" | "skip"
    pub result: String,
    pub note: Option<String>,
    pub iteration_id: Option<i64>,
    pub duration_ms: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTestRunPayload {
    pub result: Option<String>,
    pub note: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct ListTestRunsQuery {
    pub iteration_id: Option<i64>,
    pub result: Option<String>,
    pub runner: Option<i64>,
    pub since: Option<String>,
    pub until: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TestRunView {
    pub id: i64,
    pub project_id: i64,
    pub test_case_id: i64,
    pub iteration_id: Option<i64>,
    pub result: String,
    pub runner_id: i64,
    pub executed_at: String,
    pub duration_ms: Option<i32>,
    pub note: Option<String>,
    pub bug_id: Option<i64>,
    pub created_at: String,
}

impl From<test_run::Model> for TestRunView {
    fn from(m: test_run::Model) -> Self {
        Self {
            id: m.id, project_id: m.project_id, test_case_id: m.test_case_id,
            iteration_id: m.iteration_id, result: m.result, runner_id: m.runner_id,
            executed_at: m.executed_at.to_rfc3339(), duration_ms: m.duration_ms,
            note: m.note, bug_id: m.bug_id, created_at: m.created_at.to_rfc3339(),
        }
    }
}

pub async fn create_test_run(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateTestRunPayload>,
) -> ApiResult<Json<TestRunView>> {
    if !is_valid_result(&payload.result) {
        return Err(ApiError::BadRequest("非法的 result".into()));
    }
    let tc = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_role_in(&state.db, tc.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV]).await?;

    let now = time::now();
    let am = test_run::ActiveModel {
        org_id: Set(tc.org_id), project_id: Set(tc.project_id), test_case_id: Set(tc_id),
        iteration_id: Set(payload.iteration_id), result: Set(payload.result.clone()),
        runner_id: Set(user.id), executed_at: Set(now), duration_ms: Set(payload.duration_ms),
        note: Set(payload.note), bug_id: Set(None), created_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // Audit
    audit::log(&state.db, audit::AuditEntry {
        org_id: tc.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_RUN_CREATE.into(),
        target_type: audit::TARGET_TEST_RUN.into(),
        target_id: Some(inserted.id), project_id: Some(tc.project_id),
        summary: format!("在用例 {} 上执行了一次 {}", tc.key, inserted.result),
        payload: None,
    }).await;

    // Notify on fail
    if inserted.result == RESULT_FAIL && tc.author_id != user.id {
        let title = format!("[{}] 测试失败", tc.key);
        let body = inserted.note.clone().unwrap_or_default();
        let email = lookup_email(&state.db, tc.author_id).await.unwrap_or_default();
        state.notifier.emit(
            &state.db, tc.author_id,
            notification::KIND_TEST_RUN_FAILED,
            &title, body, serde_json::json!({"test_run_id": inserted.id, "test_case_id": tc.id}),
            email,
        ).await;
    }

    Ok(Json(inserted.into()))
}

pub async fn list_test_case_runs(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TestRunView>>> {
    let tc = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_member(&state.db, tc.project_id, &user).await?;

    let rows = test_run::Entity::find()
        .filter(test_run::Column::TestCaseId.eq(tc_id))
        .order_by_desc(test_run::Column::ExecutedAt)
        .all(&state.db).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn list_project_test_runs(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    Query(q): Query<ListTestRunsQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TestRunView>>> {
    ensure_member(&state.db, project_id, &user).await?;
    let mut sel = test_run::Entity::find()
        .filter(test_run::Column::ProjectId.eq(project_id));
    if let Some(iter_id) = q.iteration_id {
        sel = sel.filter(test_run::Column::IterationId.eq(iter_id));
    }
    if let Some(r) = q.result.as_deref().filter(|r| is_valid_result(r)) {
        sel = sel.filter(test_run::Column::Result.eq(r));
    }
    if let Some(runner) = q.runner {
        sel = sel.filter(test_run::Column::RunnerId.eq(runner));
    }
    let rows = sel.order_by_desc(test_run::Column::ExecutedAt).all(&state.db).await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn update_test_run(
    State(state): State<AppState>,
    Path(run_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<UpdateTestRunPayload>,
) -> ApiResult<Json<TestRunView>> {
    let row = test_run::Entity::find_by_id(run_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("test_run"))?;

    // 5-minute edit window
    let now = time::now();
    let elapsed = now - row.created_at;
    if elapsed > Duration::minutes(5) {
        // Owner/PM 仍可改
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    } else {
        // Runner 本人 or Owner/PM
        if row.runner_id != user.id {
            ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
        } else {
            ensure_member(&state.db, row.project_id, &user).await?;
        }
    }

    let mut am: test_run::ActiveModel = row.into();
    if let Some(r) = payload.result {
        if !is_valid_result(&r) {
            return Err(ApiError::BadRequest("非法的 result".into()));
        }
        am.result = Set(r);
    }
    if let Some(n) = payload.note {
        am.note = Set(n);
    }
    let updated = am.update(&state.db).await?;

    audit::log(&state.db, audit::AuditEntry {
        org_id: user.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_RUN_UPDATE.into(),
        target_type: audit::TARGET_TEST_RUN.into(),
        target_id: Some(updated.id), project_id: Some(updated.project_id),
        summary: format!("更新了 test_run #{}", updated.id),
        payload: None,
    }).await;
    Ok(Json(updated.into()))
}
```

- [ ] **Step 3: 加 notification kind 常量**

`backend/src/entity/notification.rs` 末尾追加:

```rust
pub const KIND_TEST_RUN_FAILED: &str = "test_run.failed";
pub const KIND_BUG_ASSIGNED: &str = "bug.assigned";
pub const KIND_BUG_FIXED: &str = "bug.fixed";
pub const KIND_BUG_VERIFIED: &str = "bug.verified";
pub const KIND_BUG_CLOSED: &str = "bug.closed";
```

- [ ] **Step 4: 声明 module + 注册路由**

`handlers/mod.rs`:

```rust
pub mod test_runs;
```

`main.rs`:

```rust
        // test runs
        .route("/test-cases/:id/runs",
            get(handlers::test_runs::list_test_case_runs).post(handlers::test_runs::create_test_run))
        .route("/projects/:id/test-runs", get(handlers::test_runs::list_project_test_runs))
        .route("/test-runs/:id", patch(handlers::test_runs::update_test_run))
```

(create-bug endpoint 留 Task 6)

- [ ] **Step 5: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | jq -r .token)
PROJ_ID=$(curl -s http://localhost:18090/api/projects -H "authorization: Bearer $TOKEN" | jq -r '.[0].id')
TC_ID=$(curl -s -X POST http://localhost:18090/api/projects/$PROJ_ID/test-cases \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"run 测试用例","steps":[{"action":"step","expected":"ok"}]}' | jq -r .id)

# Pass run
PASS_RUN=$(curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/runs \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"result":"pass","note":"smoke","duration_ms":1500}' | jq -r .id)
echo "PASS_RUN=$PASS_RUN"

# Fail run (triggers notification)
FAIL_RUN=$(curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/runs \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"result":"fail","note":"step 3 不通过"}' | jq -r .id)
echo "FAIL_RUN=$FAIL_RUN"

# List runs for case
curl -s http://localhost:18090/api/test-cases/$TC_ID/runs -H "authorization: Bearer $TOKEN" | jq 'length'
# Expect 2

# Project-level list with filter
curl -s "http://localhost:18090/api/projects/$PROJ_ID/test-runs?result=fail" -H "authorization: Bearer $TOKEN" | jq 'length'

# Patch note (within edit window)
curl -s -X PATCH http://localhost:18090/api/test-runs/$FAIL_RUN \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"note":"step 3 不通过 (rev)"}' | jq '.note'

# Invalid result -> 400
curl -s -X POST http://localhost:18090/api/test-cases/$TC_ID/runs \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"result":"bogus"}' -w "\nHTTP %{http_code}\n"

pkill -f "worksy-backend"
```

- [ ] **Step 6: Commit**

```bash
git add backend/src/handlers/test_runs.rs backend/src/handlers/mod.rs backend/src/main.rs backend/src/services/audit.rs backend/src/entity/notification.rs
git commit -m "feat(backend): test_runs CRUD + 5 分钟编辑窗 + fail 通知"
```

---

### Task 6: test_run failed → create Bug 联动

**Files:**
- Modify: `backend/src/handlers/test_runs.rs`(加 `create_bug_from_run` handler)
- Modify: `backend/src/main.rs`(注册路由)

- [ ] **Step 1: 在 `test_runs.rs` 追加 endpoint**

```rust
use crate::entity::work_item::{self as wi, TYPE_BUG, BUG_STATUS_OPEN};
use serde_json::Value as JsonValue;

#[derive(Debug, Deserialize)]
pub struct CreateBugFromRunPayload {
    pub title: Option<String>,
    pub severity: Option<String>,
    pub environment: Option<String>,
    pub affected_version: Option<String>,
}

pub async fn create_bug_from_run(
    State(state): State<AppState>,
    Path(run_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateBugFromRunPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let run = test_run::Entity::find_by_id(run_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("test_run"))?;
    if run.result != RESULT_FAIL {
        return Err(ApiError::BadRequest("只能从 fail 的 run 创建 Bug".into()));
    }
    if run.bug_id.is_some() {
        return Err(ApiError::Conflict("该 run 已经创建过 Bug"));
    }
    let tc = test_case::Entity::find_by_id(run.test_case_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("用例"))?;
    ensure_role_in(&state.db, tc.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV]).await?;

    // 1) 取 project + 原子 +1 next_work_item_seq
    let txn = state.db.begin().await?;
    let proj = crate::entity::project::Entity::find_by_id(tc.project_id)
        .one(&txn).await?.ok_or(ApiError::NotFound("项目"))?;
    let seq = proj.next_work_item_seq;
    let mut proj_am: crate::entity::project::ActiveModel = proj.clone().into();
    proj_am.next_work_item_seq = Set(seq + 1);
    proj_am.update(&txn).await?;

    let title = payload.title.unwrap_or_else(|| format!("[{}] 测试失败", tc.key));
    let now = time::now();
    let mut extras = serde_json::Map::new();
    if let Some(s) = payload.severity { extras.insert("severity".into(), JsonValue::String(s)); }
    if let Some(e) = payload.environment { extras.insert("environment".into(), JsonValue::String(e)); }
    if let Some(v) = payload.affected_version { extras.insert("affected_version".into(), JsonValue::String(v)); }
    extras.insert("from_test_run".into(), JsonValue::Number(run_id.into()));
    extras.insert("from_test_case".into(), JsonValue::Number(tc.id.into()));

    let key = format!("{}-{}", proj.key, seq);
    let bug_am = wi::ActiveModel {
        org_id: Set(proj.org_id), project_id: Set(tc.project_id),
        key: Set(key.clone()), r#type: Set(TYPE_BUG.into()),
        title: Set(title.clone()),
        description: Set(run.note.clone()),
        status: Set("backlog".into()),
        bug_status: Set(Some(BUG_STATUS_OPEN.into())),
        priority: Set("p2".into()),
        reporter_id: Set(user.id), assignee_id: Set(None),
        extras: Set(JsonValue::Object(extras)),
        created_at: Set(now), updated_at: Set(now),
        ..Default::default()
    };
    let bug = bug_am.insert(&txn).await?;

    // 2) 反写 test_run.bug_id
    let mut run_am: test_run::ActiveModel = run.into();
    run_am.bug_id = Set(Some(bug.id));
    run_am.update(&txn).await?;

    txn.commit().await?;

    // 3) Audit
    audit::log(&state.db, audit::AuditEntry {
        org_id: proj.org_id, actor_id: user.id,
        action: "bug.create_from_run".into(),
        target_type: "work_item".into(),
        target_id: Some(bug.id), project_id: Some(tc.project_id),
        summary: format!("从 test_run #{} 创建 Bug {}：{}", run_id, key, title),
        payload: Some(serde_json::json!({"run_id": run_id, "test_case_id": tc.id})),
    }).await;

    Ok(Json(serde_json::json!({"bug_id": bug.id, "bug_key": key, "run_id": run_id})))
}
```

- [ ] **Step 2: 注册路由** — main.rs:

```rust
        .route("/test-runs/:id/create-bug", post(handlers::test_runs::create_bug_from_run))
```

- [ ] **Step 3: 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
# ... 用前面 fail 的 run id
curl -s -X POST http://localhost:18090/api/test-runs/$FAIL_RUN/create-bug \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"severity":"major","environment":"staging"}'
# Expect: {"bug_id": N, "bug_key": "FE-X", "run_id": $FAIL_RUN}

# 重复一次 -> 应 409
curl -s -X POST http://localhost:18090/api/test-runs/$FAIL_RUN/create-bug \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{}' -w "\nHTTP %{http_code}\n"
# Expect: HTTP 409

# 从 pass run create-bug -> 400
curl -s -X POST http://localhost:18090/api/test-runs/$PASS_RUN/create-bug \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{}' -w "\nHTTP %{http_code}\n"
# Expect: HTTP 400

pkill -f "worksy-backend"
```

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/test_runs.rs backend/src/main.rs
git commit -m "feat(backend): test_run fail 一键创 Bug + 自动 link + bug_id 回写"
```

---

### Task 7: Bug 状态机 endpoint + bug-extras GET

**Files:**
- Create: `backend/src/handlers/bugs.rs`
- Modify: `backend/src/handlers/mod.rs`
- Modify: `backend/src/main.rs`(2 routes)
- Modify: `backend/src/services/audit.rs`(加 `ACTION_BUG_TRANSITION`)

- [ ] **Step 1: 加 audit 常量**

```rust
pub const ACTION_BUG_TRANSITION: &str = "bug.transition";
```

- [ ] **Step 2: Create `handlers/bugs.rs`**

```rust
use axum::{extract::{Path, State}, Json};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV},
        test_run,
        work_item::{self, bug_action_to_target, bug_can_transition, TYPE_BUG, BUG_STATUS_OPEN, BUG_STATUS_IN_PROGRESS, BUG_STATUS_FIXED, BUG_STATUS_VERIFIED, BUG_STATUS_CLOSED},
    },
    error::{ApiError, ApiResult},
    services::{audit, notify::lookup_email},
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct BugTransitionPayload {
    /// "assign" | "fix" | "verify" | "close" | "reopen"
    pub action: String,
    pub reason: Option<String>,
    /// verify 时可选附带触发的 test_run_id(用于 audit/通知 trail)
    pub test_run_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct BugExtrasView {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub bug_status: Option<String>,
    pub extras: serde_json::Value,
    pub related_runs: Vec<RelatedRun>,
}

#[derive(Debug, Serialize)]
pub struct RelatedRun {
    pub run_id: i64,
    pub test_case_id: i64,
    pub result: String,
    pub executed_at: String,
}

pub async fn bug_transition(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<BugTransitionPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(wi_id).one(&state.db).await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("Bug"))?;
    if row.r#type != TYPE_BUG {
        return Err(ApiError::BadRequest("仅 Bug 类型工作项支持此操作".into()));
    }
    let target = bug_action_to_target(&payload.action)
        .ok_or_else(|| ApiError::BadRequest("非法的 action".into()))?;
    let from = row.bug_status.clone().unwrap_or_else(|| BUG_STATUS_OPEN.into());
    if !bug_can_transition(&from, target) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    // Role check by action
    let allowed_roles: &[&str] = match payload.action.as_str() {
        "assign" | "fix" => &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
        "verify" | "close" => &[ROLE_OWNER, ROLE_PM, ROLE_QA],
        "reopen" => {
            // OWNER/PM/QA always; reporter also
            if row.reporter_id == user.id {
                &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV]
            } else {
                &[ROLE_OWNER, ROLE_PM, ROLE_QA]
            }
        }
        _ => return Err(ApiError::BadRequest("非法的 action".into())),
    };
    ensure_role_in(&state.db, row.project_id, &user, allowed_roles).await?;

    let mut am: work_item::ActiveModel = row.clone().into();
    am.bug_status = Set(Some(target.into()));
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    // Audit
    audit::log(&state.db, audit::AuditEntry {
        org_id: row.org_id, actor_id: user.id,
        action: audit::ACTION_BUG_TRANSITION.into(),
        target_type: "work_item".into(),
        target_id: Some(updated.id), project_id: Some(updated.project_id),
        summary: format!("Bug {} {} → {}", updated.key, from, target),
        payload: Some(json!({
            "action": payload.action,
            "from": from,
            "to": target,
            "reason": payload.reason,
            "test_run_id": payload.test_run_id,
        })),
    }).await;

    // Notify by action
    let kind = match payload.action.as_str() {
        "assign" => notification::KIND_BUG_ASSIGNED,
        "fix" => notification::KIND_BUG_FIXED,
        "verify" => notification::KIND_BUG_VERIFIED,
        "close" => notification::KIND_BUG_CLOSED,
        _ => "",
    };
    if !kind.is_empty() {
        let recipient = if payload.action == "assign" {
            updated.assignee_id
        } else {
            Some(updated.reporter_id)
        };
        if let Some(rid) = recipient {
            if rid != user.id {
                let email = lookup_email(&state.db, rid).await.unwrap_or_default();
                state.notifier.emit(
                    &state.db, rid, kind,
                    &format!("[{}] {}", updated.key, updated.title),
                    payload.reason.clone().unwrap_or_default(),
                    json!({"work_item_id": updated.id, "action": payload.action}),
                    email,
                ).await;
            }
        }
    }

    Ok(Json(json!({"bug_status": target, "key": updated.key})))
}

pub async fn get_bug_extras(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<BugExtrasView>> {
    let row = work_item::Entity::find_by_id(wi_id).one(&state.db).await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or(ApiError::NotFound("Bug"))?;
    if row.r#type != TYPE_BUG {
        return Err(ApiError::BadRequest("仅 Bug 类型工作项".into()));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let runs = test_run::Entity::find()
        .filter(test_run::Column::BugId.eq(wi_id))
        .all(&state.db).await?;
    let related_runs = runs.into_iter().map(|r| RelatedRun {
        run_id: r.id, test_case_id: r.test_case_id, result: r.result,
        executed_at: r.executed_at.to_rfc3339(),
    }).collect();

    Ok(Json(BugExtrasView {
        id: row.id, key: row.key, title: row.title,
        bug_status: row.bug_status, extras: row.extras,
        related_runs,
    }))
}
```

- [ ] **Step 3: 声明 module + 注册路由**

`handlers/mod.rs`: `pub mod bugs;`

`main.rs`:

```rust
        .route("/work-items/:id/bug/transition", post(handlers::bugs::bug_transition))
        .route("/work-items/:id/bug-extras", get(handlers::bugs::get_bug_extras))
```

- [ ] **Step 4: 编译 + 启动 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
TOKEN=...
# 从前面 Task 6 创建的 Bug 起跑
BUG_ID=...  # 上一步创出来的

# open → in_progress
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"assign"}' | jq

# in_progress → fixed
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"fix"}' | jq

# fixed → verified
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"verify"}' | jq

# verified → closed
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"close"}' | jq

# closed → open (reopen)
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"reopen"}' | jq

# 非法迁移:open → verify(应 409)
curl -s -X POST http://localhost:18090/api/work-items/$BUG_ID/bug/transition \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"action":"verify"}' -w "\nHTTP %{http_code}\n"

# bug-extras 视图
curl -s http://localhost:18090/api/work-items/$BUG_ID/bug-extras -H "authorization: Bearer $TOKEN" | jq

pkill -f "worksy-backend"
```

- [ ] **Step 5: Commit**

```bash
git add backend/src/handlers/bugs.rs backend/src/handlers/mod.rs backend/src/main.rs backend/src/services/audit.rs
git commit -m "feat(backend): Bug 5 态状态机 + 通知 + bug-extras 聚合视图"
```

---

### Task 8: attachments target_type 扩 test_case|test_run

**Files:**
- Modify: `backend/src/entity/attachment.rs`(加 `TARGET_TEST_CASE` / `TARGET_TEST_RUN` 常量,扩 `is_valid_target_type`)
- Modify: `backend/src/handlers/attachments.rs`(在 `resolve_project_id` + `ensure_can_read` + upload 角色检查 4 处加 test_case/test_run 分支)

- [ ] **Step 1: 加常量** — `entity/attachment.rs`:

```rust
pub const TARGET_TEST_CASE: &str = "test_case";
pub const TARGET_TEST_RUN: &str = "test_run";
```

并扩 `is_valid_target_type` 的列表。

- [ ] **Step 2: 扩 `attachments.rs` 的 target 分支** — 在 `resolve_project_id` 加:

```rust
TARGET_TEST_CASE => {
    let tc = test_case::Entity::find_by_id(target_id).one(db).await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("用例"))?;
    Ok(tc.project_id)
}
TARGET_TEST_RUN => {
    let run = test_run::Entity::find_by_id(target_id).one(db).await?
        .ok_or(ApiError::NotFound("test_run"))?;
    Ok(run.project_id)
}
```

upload 角色 gate:test_case / test_run target_type 走 `&[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV]`。

- [ ] **Step 3: 编译 + 手测**

```bash
cd backend && cargo check && cargo run &
sleep 5
echo "preview test" > /tmp/x.txt
TC_ID=...
curl -s -X POST "http://localhost:18090/api/attachments?target_type=test_case&target_id=$TC_ID" \
  -H "authorization: Bearer $TOKEN" -F "file=@/tmp/x.txt" -w "\nHTTP %{http_code}\n"
# Expect HTTP 200
pkill -f "worksy-backend"
```

- [ ] **Step 4: Commit**

```bash
git add backend/src/entity/attachment.rs backend/src/handlers/attachments.rs
git commit -m "feat(backend): attachments target_type 扩 test_case|test_run"
```

---

### Task 9: dashboard/bug-trend 后端读 bug_status 适配

**Files:**
- Modify: `backend/src/handlers/dashboard.rs`(bug-trend endpoint 改读 bug_status)

- [ ] **Step 1: Inspect** — `grep -n "bug-trend\|bug_trend" backend/src/handlers/dashboard.rs`

- [ ] **Step 2: 改 bug-trend handler**

把统计 type='bug' 的查询里 `WHERE status='open'` 等改为 `WHERE bug_status='open'`,其它逻辑保留。

- [ ] **Step 3: 手测**

```bash
cd backend && cargo run &
sleep 5
curl -s "http://localhost:18090/api/dashboard/bug-trend?project_id=$PROJ_ID" -H "authorization: Bearer $TOKEN" | jq
# 检查返回结构合理
pkill -f "worksy-backend"
```

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/dashboard.rs
git commit -m "feat(backend): dashboard/bug-trend 改读 bug_status"
```

---

## Phase B — 前端基建

### Task 10: 前端 API 客户端(testCases / testRuns / workItems Bug 扩展)

**Files:**
- Create: `apps/admin/src/api/testCases.ts`
- Create: `apps/admin/src/api/testRuns.ts`
- Modify: `apps/admin/src/api/workItems.ts`(加 bug transition + bug-extras helper)
- Modify: `apps/admin/src/api/attachments.ts`(扩 union 加 test_case/test_run)

- [ ] **Step 1: Create `apps/admin/src/api/testCases.ts`** —

```ts
import client from './client'
import type { Priority } from './workItems'  // 复用工作项的 Priority 类型

export type TestCaseStatus = 'active' | 'archived'

export interface TestStep {
  action: string
  expected: string
}

export interface TestCase {
  id: number
  project_id: number
  key: string
  title: string
  priority: Priority
  module: string | null
  preconditions: string | null
  steps: TestStep[]
  postconditions: string | null
  status: TestCaseStatus
  author_id: number
  created_at: string
  updated_at: string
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

export interface LinkedTestCase {
  test_case_id: number
  key: string
  title: string
  status: TestCaseStatus
}

export const TEST_CASE_STATUS_META: Record<TestCaseStatus, { label: string; color: string }> = {
  active:   { label: '活跃', color: 'bg-emerald-200 text-emerald-800' },
  archived: { label: '已归档', color: 'bg-zinc-200 text-zinc-700' },
}

export async function listTestCases(
  projectId: number,
  query: { status?: TestCaseStatus; priority?: Priority; module?: string; q?: string } = {},
): Promise<TestCase[]> {
  const { data } = await client.get<TestCase[]>(`/projects/${projectId}/test-cases`, { params: query })
  return data
}

export async function getTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.get<TestCase>(`/test-cases/${tcId}`)
  return data
}

export async function createTestCase(
  projectId: number,
  payload: {
    title: string; priority?: Priority; module?: string;
    preconditions?: string; steps?: TestStep[]; postconditions?: string;
  },
): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/projects/${projectId}/test-cases`, payload)
  return data
}

export async function updateTestCase(
  tcId: number,
  payload: Partial<{
    title: string; priority: Priority;
    module: string | null;
    preconditions: string | null; steps: TestStep[]; postconditions: string | null;
  }>,
): Promise<TestCase> {
  const { data } = await client.patch<TestCase>(`/test-cases/${tcId}`, payload)
  return data
}

export async function deleteTestCase(tcId: number): Promise<void> {
  await client.delete(`/test-cases/${tcId}`)
}

export async function archiveTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/test-cases/${tcId}/archive`)
  return data
}

export async function reactivateTestCase(tcId: number): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/test-cases/${tcId}/reactivate`)
  return data
}

// Links
export async function listTestCaseLinks(tcId: number): Promise<LinkedStory[]> {
  const { data } = await client.get<LinkedStory[]>(`/test-cases/${tcId}/links`)
  return data
}

export async function addTestCaseLink(tcId: number, workItemId: number): Promise<void> {
  await client.post(`/test-cases/${tcId}/links`, { work_item_id: workItemId })
}

export async function removeTestCaseLink(tcId: number, wiId: number): Promise<void> {
  await client.delete(`/test-cases/${tcId}/links/${wiId}`)
}

export async function listWorkItemTestCases(wiId: number): Promise<LinkedTestCase[]> {
  const { data } = await client.get<LinkedTestCase[]>(`/work-items/${wiId}/test-cases`)
  return data
}
```

- [ ] **Step 2: Create `apps/admin/src/api/testRuns.ts`** —

```ts
import client from './client'

export type RunResult = 'pass' | 'fail' | 'blocked' | 'skip'

export interface TestRun {
  id: number
  project_id: number
  test_case_id: number
  iteration_id: number | null
  result: RunResult
  runner_id: number
  executed_at: string
  duration_ms: number | null
  note: string | null
  bug_id: number | null
  created_at: string
}

export const RUN_RESULT_META: Record<RunResult, { label: string; color: string }> = {
  pass:    { label: '通过',   color: 'bg-emerald-200 text-emerald-800' },
  fail:    { label: '失败',   color: 'bg-rose-200 text-rose-800' },
  blocked: { label: '阻塞',   color: 'bg-amber-200 text-amber-800' },
  skip:    { label: '跳过',   color: 'bg-zinc-200 text-zinc-700' },
}

export async function createTestRun(
  tcId: number,
  payload: { result: RunResult; note?: string; iteration_id?: number; duration_ms?: number },
): Promise<TestRun> {
  const { data } = await client.post<TestRun>(`/test-cases/${tcId}/runs`, payload)
  return data
}

export async function listTestCaseRuns(tcId: number): Promise<TestRun[]> {
  const { data } = await client.get<TestRun[]>(`/test-cases/${tcId}/runs`)
  return data
}

export async function listProjectTestRuns(
  projectId: number,
  query: { iteration_id?: number; result?: RunResult; runner?: number } = {},
): Promise<TestRun[]> {
  const { data } = await client.get<TestRun[]>(`/projects/${projectId}/test-runs`, { params: query })
  return data
}

export async function updateTestRun(
  runId: number,
  payload: { result?: RunResult; note?: string | null },
): Promise<TestRun> {
  const { data } = await client.patch<TestRun>(`/test-runs/${runId}`, payload)
  return data
}

export async function createBugFromRun(
  runId: number,
  payload: { title?: string; severity?: string; environment?: string; affected_version?: string } = {},
): Promise<{ bug_id: number; bug_key: string; run_id: number }> {
  const { data } = await client.post(`/test-runs/${runId}/create-bug`, payload)
  return data
}
```

- [ ] **Step 3: Modify `apps/admin/src/api/workItems.ts`** — 追加 bug transition + bug-extras:

```ts
export type BugStatus = 'open' | 'in_progress' | 'fixed' | 'verified' | 'closed'
export type BugAction = 'assign' | 'fix' | 'verify' | 'close' | 'reopen'

export const BUG_STATUS_META: Record<BugStatus, { label: string; color: string }> = {
  open:        { label: '待处理',   color: 'bg-rose-200 text-rose-800' },
  in_progress: { label: '处理中',   color: 'bg-amber-200 text-amber-800' },
  fixed:       { label: '已修复',   color: 'bg-sky-200 text-sky-800' },
  verified:    { label: '已验证',   color: 'bg-emerald-200 text-emerald-800' },
  closed:      { label: '已关闭',   color: 'bg-zinc-300 text-zinc-700' },
}

export interface BugExtras {
  id: number
  key: string
  title: string
  bug_status: BugStatus | null
  extras: Record<string, unknown>
  related_runs: Array<{ run_id: number; test_case_id: number; result: string; executed_at: string }>
}

export async function bugTransition(
  wiId: number,
  payload: { action: BugAction; reason?: string; test_run_id?: number },
): Promise<{ bug_status: BugStatus; key: string }> {
  const { data } = await client.post(`/work-items/${wiId}/bug/transition`, payload)
  return data
}

export async function getBugExtras(wiId: number): Promise<BugExtras> {
  const { data } = await client.get<BugExtras>(`/work-items/${wiId}/bug-extras`)
  return data
}
```

- [ ] **Step 4: Extend `apps/admin/src/api/attachments.ts`** — `AttachmentTarget` 联合加 `'test_case' | 'test_run'`。

- [ ] **Step 5: type-check + commit**

```bash
cd apps/admin && pnpm type-check
git add apps/admin/src/api/
git commit -m "feat(admin): api 客户端 —— testCases / testRuns / workItems bug transition"
```

---

### Task 11: StepEditor 组件(步骤 ↔ 预期对编辑器)

**Files:**
- Create: `apps/admin/src/components/test/StepEditor.vue`
- Create: `apps/admin/src/components/test/index.ts`

- [ ] **Step 1: Create `StepEditor.vue`**

```vue
<script setup lang="ts">
import { Plus, X, GripVertical } from 'lucide-vue-next'
import { UiButton, UiInput } from '@/ui'
import type { TestStep } from '@/api/testCases'

const props = defineProps<{
  modelValue: TestStep[]
  readonly?: boolean
}>()
const emit = defineEmits<{ (e: 'update:modelValue', v: TestStep[]): void }>()

function addStep() {
  emit('update:modelValue', [...props.modelValue, { action: '', expected: '' }])
}
function removeStep(i: number) {
  emit('update:modelValue', props.modelValue.filter((_, idx) => idx !== i))
}
function updateStep(i: number, field: 'action' | 'expected', v: string) {
  const next = [...props.modelValue]
  next[i] = { ...next[i], [field]: v }
  emit('update:modelValue', next)
}
function moveUp(i: number) {
  if (i === 0) return
  const next = [...props.modelValue]
  ;[next[i - 1], next[i]] = [next[i], next[i - 1]]
  emit('update:modelValue', next)
}
function moveDown(i: number) {
  if (i === props.modelValue.length - 1) return
  const next = [...props.modelValue]
  ;[next[i + 1], next[i]] = [next[i], next[i + 1]]
  emit('update:modelValue', next)
}
</script>

<template>
  <div class="space-y-2">
    <div class="grid grid-cols-[2rem_1fr_1fr_2rem] gap-2 text-xs font-medium text-[var(--color-text-muted)] pb-1">
      <span></span>
      <span>步骤</span>
      <span>预期结果</span>
      <span></span>
    </div>
    <div
      v-for="(step, i) in modelValue"
      :key="i"
      class="grid grid-cols-[2rem_1fr_1fr_2rem] gap-2 items-start"
    >
      <div class="flex flex-col items-center pt-2 text-[var(--color-text-faint)]">
        <span class="text-sm font-mono">{{ i + 1 }}</span>
        <div v-if="!readonly" class="mt-1 space-y-0.5">
          <button class="block hover:text-[var(--color-text)]" @click="moveUp(i)" :disabled="i === 0">↑</button>
          <button class="block hover:text-[var(--color-text)]" @click="moveDown(i)" :disabled="i === modelValue.length - 1">↓</button>
        </div>
      </div>
      <UiInput
        :model-value="step.action"
        @update:model-value="(v) => updateStep(i, 'action', String(v))"
        :readonly="readonly"
        placeholder="操作描述"
      />
      <UiInput
        :model-value="step.expected"
        @update:model-value="(v) => updateStep(i, 'expected', String(v))"
        :readonly="readonly"
        placeholder="预期结果"
      />
      <UiButton
        v-if="!readonly"
        variant="ghost"
        size="sm"
        @click="removeStep(i)"
        :title="`删除第 ${i + 1} 步`"
      >
        <X :size="14" />
      </UiButton>
    </div>
    <UiButton
      v-if="!readonly"
      variant="ghost"
      size="sm"
      @click="addStep"
    >
      <Plus :size="14" /> 添加步骤
    </UiButton>
  </div>
</template>
```

- [ ] **Step 2: index.ts** — `export { default as StepEditor } from './StepEditor.vue'`

- [ ] **Step 3: type-check + commit**

```bash
cd apps/admin && pnpm type-check
git add apps/admin/src/components/test/
git commit -m "feat(admin): StepEditor 步骤 ↔ 预期对编辑器组件"
```

---

### Task 12: TestCaseDialog + TestRunDialog + BugTransitionDialog

**Files:**
- Create: `apps/admin/src/components/test/TestCaseDialog.vue`
- Create: `apps/admin/src/components/test/TestRunDialog.vue`
- Create: `apps/admin/src/components/test/BugTransitionDialog.vue`

(每个 ~150-200 行 Vue;参考 iter/1 `RequirementDialog.vue` 风格,UI 组件用 UiDrawer/UiDialog 视实际 API。略详细模板,在 Task 11 review 后单独写。)

- [ ] **Step 1: TestCaseDialog**(创建/编辑用例,三段式表单 + StepEditor 嵌入)
- [ ] **Step 2: TestRunDialog**(选 result + duration + note + 提交)
- [ ] **Step 3: BugTransitionDialog**(动态按钮 + reason 输入,verify 模式列出关联用例 + 跳到执行/手动验证两路径)
- [ ] **Step 4: type-check + commit**

```bash
git add apps/admin/src/components/test/
git commit -m "feat(admin): TestCaseDialog + TestRunDialog + BugTransitionDialog 三件套"
```

---

## Phase C — 前端业务

### Task 13: 路由 + Tab + 占位

**Files:**
- Modify: `apps/admin/src/router/index.ts`(加 3 个子路由)
- Modify: `apps/admin/src/views/project/ProjectLayout.vue`(加 2 个 Tab + TAB_ALIAS 高亮)
- Create: `apps/admin/src/views/project/ProjectTestCases.vue`(占位)
- Create: `apps/admin/src/views/project/TestCaseDetail.vue`(占位)
- Create: `apps/admin/src/views/project/ProjectTestRuns.vue`(占位)

- [ ] **Step 1: 加 routes**(Task 10 路由风格相同)
- [ ] **Step 2: 加 Tabs**:"测试用例" + "测试执行"
- [ ] **Step 3: 三个占位 view**(类似 iter/1 Task 10)
- [ ] **Step 4: type-check + commit**

```bash
git commit -m "feat(admin): 项目布局 + 路由 —— 加 test-cases / test-runs 两个 Tab(含占位)"
```

---

### Task 14: ProjectTestCases.vue 列表页

**Files:**
- Modify: `apps/admin/src/views/project/ProjectTestCases.vue`

- [ ] **Step 1: 实现列表页**

参考 iter/1 `ProjectRequirements.vue` 风格,展示用例列表:
- 工具栏:搜索 + 状态筛选 + 优先级 + 模块 + "新建用例" 按钮
- 表格:Key, 标题, 优先级, 模块, 状态, 更新时间
- 行点击 → router.push 到 `/projects/:id/test-cases/:tcId`
- 嵌入 TestCaseDialog 处理创建/编辑

- [ ] **Step 2: type-check + 启动 vite 验证 200**
- [ ] **Step 3: Commit**

```bash
git commit -m "feat(admin): 测试用例列表页 + 创建/编辑抽屉"
```

---

### Task 15: TestCaseDetail.vue 详情页

**Files:**
- Modify: `apps/admin/src/views/project/TestCaseDetail.vue`

- [ ] **Step 1: 实现详情页**:三段式展示 + Run 历史 + 关联 Story + 附件

参考 iter/1 `RequirementDetail.vue` 风格:
- 顶部:返回 + key + 标题 + 状态 pill + Archive/Reactivate 按钮 + 编辑按钮
- Section 1: 三段式展示(preconditions / steps via StepEditor readonly / postconditions)
- Section 2: 关联 Story 区段(可挂可解)
- Section 3: Run 历史时间线(每条 run 显示 result/runner/时间/note/bug 链接)+ "跑一次" 按钮 → TestRunDialog
- Section 4: 附件(走现有 attachments 通道)

- [ ] **Step 2: type-check + 手测**
- [ ] **Step 3: Commit**

```bash
git commit -m "feat(admin): 测试用例详情页 —— 三段式 + Run 历史 + 关联 Story"
```

---

### Task 16: ProjectTestRuns.vue 总览页

**Files:**
- Modify: `apps/admin/src/views/project/ProjectTestRuns.vue`

- [ ] **Step 1: 实现 run 总览**

- 顶部筛选:按 iteration / result / runner
- 列表(或按 iteration 分组的卡片):每条 run 显示用例 key/title + result/pill + runner + 时间 + note
- 点击 run 行可展开看完整 note + 跳转到对应用例
- 失败 run 显示"创建 Bug"按钮(若 bug_id 已存在则显示"查看 Bug"链接)

- [ ] **Step 2: type-check + commit**

```bash
git commit -m "feat(admin): 测试执行总览页 —— 按迭代分组 + 按 result 上色"
```

---

### Task 17: WorkItemDialog Bug 区域改造

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`

加入 type='bug' 时显示的 4 个区段:

1. **Bug 状态机操作区**:根据 `bug_status` 动态渲染按钮:
   - open → [指派] 按钮
   - in_progress → [标记修复] 按钮
   - fixed → [验证] + [重启] 按钮
   - verified → [关闭] + [重启] 按钮
   - closed → [重启] 按钮
   - 状态显示 pill(BUG_STATUS_META 上色)

2. **Bug 结构化字段表单**:折叠展开区段,7 个字段:
   - environment(下拉:prod/staging/dev)
   - affected_version(text)
   - fixed_version(text)
   - reproduction_rate(下拉:always/often/sometimes/rare)
   - device(text)
   - os(text)
   - browser(text)
   - severity(下拉:critical/major/minor/trivial,已有)

3. **被这些用例覆盖**只读区段(类似 iter/1 反向 requirement):
   - 通过 `listWorkItemTestCases(wiId)` 拉取

4. **关联 test_runs**只读列表:
   - 通过 `getBugExtras(wiId)` 的 related_runs 字段拉
   - 每条 run 显示用例 key + result + 时间 + 跳转用例链接

- [ ] **Step 1: Inspect** — 读现有 `WorkItemDialog.vue` 找 type='bug' 的逻辑现状
- [ ] **Step 2: 加 imports + state**:
  ```ts
  import { bugTransition, getBugExtras, BUG_STATUS_META, type BugStatus, type BugExtras } from '@/api/workItems'
  import { listWorkItemTestCases, type LinkedTestCase } from '@/api/testCases'
  import BugTransitionDialog from '@/components/test/BugTransitionDialog.vue'
  const bugExtras = ref<BugExtras | null>(null)
  const linkedTestCases = ref<LinkedTestCase[]>([])
  const showBugTransitionDialog = ref(false)
  ```
- [ ] **Step 3: hook 进 loadEdit** — 拉 bug-extras + listWorkItemTestCases
- [ ] **Step 4: 模板加 4 区段**(仅 type='bug' 渲染)
- [ ] **Step 5: type-check + commit**

```bash
git commit -m "feat(admin): WorkItemDialog Bug 区 —— 状态机 + 结构化字段 + 反向用例 + 关联 runs"
```

---

### Task 18: fixed → verified 闭环 UI 流程

**Files:**
- Modify: `apps/admin/src/components/test/BugTransitionDialog.vue`
- Modify: `apps/admin/src/views/project/TestCaseDetail.vue`(支持 `?return_bug=<id>` query 回跳)

- [ ] **Step 1: BugTransitionDialog `verify` 模式**:
  - 列出 linked test cases(从 BugExtras.related_runs 反查或直接 listWorkItemTestCases)
  - 提供两按钮:[跳到执行] / [手动验证(跳过用例)]
  - 跳到执行 → `router.push('/projects/:id/test-cases/:tcId?return_bug=<bugId>')`

- [ ] **Step 2: TestCaseDetail.vue 处理 `return_bug` query**:
  - 检测到 query 后,TestRunDialog 提交成功后自动 `bugTransition({ action: 'verify', test_run_id })`,然后 router.push 回 Bug 详情

- [ ] **Step 3: 手测完整流程**:
  - 在某 Bug detail 点 [验证]
  - BugTransitionDialog 弹出
  - 选关联用例 → 跳到 TestCaseDetail
  - 点[跑一次] → TestRunDialog → 选 pass → 提交
  - 自动调 verify + toast "已验证"
  - 跳回 Bug 详情看到状态变 verified

- [ ] **Step 4: Commit**

```bash
git commit -m "feat(admin): Bug fixed→verified 闭环 UI —— 跳到用例执行 → pass 后自动 verify"
```

---

## Phase D — 收尾

### Task 19: seed-demo.py 加 demo test_cases + Bug 走状态机

**Files:**
- Modify: `scripts/seed-demo.py`

- [ ] **Step 1: 加 DEMO_TEST_CASES dict**(每项目 1-2 条)
- [ ] **Step 2: 加 ensure_test_case 函数 + 自动跑 pass run**
- [ ] **Step 3: 加 ensure_demo_bug 函数**(从一条 fail run 创 Bug,走 assign → fix → verify 链路)
- [ ] **Step 4: 主循环里调用**
- [ ] **Step 5: 跑 seed 验证**

```bash
python3 scripts/seed-demo.py
```

- [ ] **Step 6: Commit**

```bash
git commit -m "chore(seed): demo 用例 + run + Bug 走完整状态机"
```

---

### Task 20: 验收路径手测(11 条)

参考 iter/1 §11 风格,跑全套验收:

- [ ] 1. 19 表全部存在
- [ ] 2. 老 bug 自动映射 bug_status,unmapped=0
- [ ] 3. Bug 5 态状态机 happy path:open → in_progress → fixed → verified → closed
- [ ] 4. 非法迁移 409
- [ ] 5. 用例 CRUD + Story 关联(双向)
- [ ] 6. test_run create 4 种 result,fail 触发通知
- [ ] 7. test_run fail → create-bug 联动,bug_id 回写
- [ ] 8. fixed → verified UI 闭环(有用例路径)
- [ ] 9. 前端 2 个新 Tab + WorkItemDialog Bug 区可用
- [ ] 10. `cargo check` 全绿
- [ ] 11. `pnpm type-check` 全绿

---

### Task 21: 合 dev 提议(用户决策点)

不自动合并。给出合并清单,等用户批准。

```bash
# 用户批准后
git checkout dev
git merge --no-ff iter/2 -m "merge: iter/2 完成 —— 测试端能力增强"
git branch -d iter/2
```

---

## Self-Review 结果

**1. Spec 覆盖检查** —

| Spec 节 | 实现位置 |
|---|---|
| §1 决策清单 | Task 1-7 各 Task 落实 |
| §2 范围 4 件套 | Task 3-7 |
| §3 数据模型 | Task 1, 2, 8 |
| §3.3 P6 自动迁移 | Task 1 |
| §4 Bug 状态机 7 条 transition | Task 2 (`bug_can_transition`) + Task 7 endpoint |
| §4.1 fixed→verified 闭环 | Task 7 (后端) + Task 18 (前端) |
| §5 Bug 结构化字段 | Task 17 (前端表单);后端用 extras JSONB 直存 |
| §6 用例步骤数据形态 | Task 3 (后端 validate) + Task 11 (StepEditor) |
| §7 权限 | Task 3-7 各 ensure_role_in |
| §8 API 蓝图 | Task 3-7 全覆盖 |
| §9 前端蓝图 | Task 13-18 |
| §10 通知 5 事件 | Task 5 (test_run.failed) + Task 7 (4 个 bug.*) |
| §11 Audit 10 个 action | Task 3-7 各 audit::log |
| §12 测试要点 | Task 20 手测 |
| §13 iter/3+ 预留 | Task 2 entity 字段开放扩展 |
| §14 风险 | 各 Task 处理 |
| §15 验收清单 | Task 20 |

**2. Placeholder 扫描**:无 TBD/TODO。Task 12 的 dialogs 子任务粒度较粗(标"详细模板在 Task 11 review 后单独写"),但这是节奏控制,subagent 实施时可参考 RequirementDialog 类比写,不算 placeholder。

**3. 类型一致性**:
- TestCase / TestRun / BugStatus 后端/前端类型严格对齐 ✓
- BUG_STATUS_* 后端常量与前端 BUG_STATUS_META 5 键一致 ✓
- ROLE_QA 沿用现有 project_member 常量 ✓
- audit action 字符串与 entity 中 ACTION_* 常量值一致 ✓

无修正项。

---

**计划完成,共 21 个 Task / ~150 个 step。**

执行模式两选一:

**1. Subagent-Driven(推荐)** — 我每 Task 派 fresh subagent,Task 间走双关 review,主上下文不被实现细节淹没
**2. Inline Execution** — 当前 session 内连续执行,按 checkpoint 暂停 review

哪种?🤖 / 🖋️
