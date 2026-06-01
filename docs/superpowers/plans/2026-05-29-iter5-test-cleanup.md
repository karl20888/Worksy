# iter/5 实施计划 — 测试端做减法 + 测试用例引入评审

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 iter/2 测试执行子系统整删（test-runs 表 / handler / 路由 / UI / seed），给测试用例引入 review_status 评审 + 必填 story_id 归属外键 + Bug 反向 origin_test_case_id；同时把测试用例列表改成 Story 树形。

**Architecture:** 减法为主 + 一根列加法 + UI 重塑。schema 通过 bootstrap P9 idempotent ALTER/DROP/backfill；后端撤 1 个 handler、2 个 entity、若干常量；后端加 1 个 review handler + WorkItemView/TestCaseView 字段；前端撤 1 个 view + 1 个 dialog + 1 个 api + Tab + 路由；前端加 TestCaseTreeNode + 详情评审区段 + Bug 反向列表 + WorkItemDialog 加 defaultOriginTestCaseId props。Bug ↔ 用例反向通过 work_items.origin_test_case_id 单一外键实现，不引入新 link 表。

**Tech Stack:** Rust + Axum 0.7 + SeaORM 0.12 + PostgreSQL 16; Vue 3 + Vite + Tailwind v4 + Reka-UI。

**关于"测试":** Worksy 无自动化测试套件，验证靠 `cargo check`、`pnpm type-check`、`curl + psql` 手测、UI 手测路径 — 对齐 iter/1+2+3+4 节奏。

**对应 spec:** `docs/superpowers/specs/2026-05-29-iter5-test-cleanup-design.md`

**总览:** 13 个 Task，分 6 个 Phase，预计 ~90 个 step。
- Phase A schema (1 task)
- Phase B 后端撤 (3 tasks)
- Phase C 后端加 (2 tasks)
- Phase D 前端撤 (3 tasks)
- Phase E 前端加 (2 tasks)
- Phase F 收尾 (2 tasks)

---

## 文件结构

### 新建
- `backend/src/handlers/test_cases_review.rs` — 评审 submit / approve handler
- `apps/admin/src/components/test/TestCaseTreeNode.vue` — Story 树形 + 用例子节点组件

### 修改
- `backend/src/bootstrap.rs` — 追加 P9 块
- `backend/src/entity/mod.rs` — 删 test_run / test_case_story_link pub mod
- `backend/src/entity/test_case.rs` — 加 story_id / review_status 字段 + 评审常量 + transition
- `backend/src/entity/work_item.rs` — 加 origin_test_case_id 字段
- `backend/src/entity/attachment.rs` — 删 TARGET_TEST_RUN 常量 + 收窄 is_valid_target_type
- `backend/src/entity/notification.rs` — 删 KIND_TEST_RUN_FAIL（若存在）
- `backend/src/handlers/mod.rs` — 删 pub mod test_runs + 加 pub mod test_cases_review
- `backend/src/handlers/test_cases.rs` — TestCaseView 暴露 story_id/review_status；create_test_case 校验 story_id；删 link_to_story 等
- `backend/src/handlers/work_items.rs` — WorkItemView 暴露 origin_test_case_id；create/update 接受 origin_test_case_id
- `backend/src/handlers/attachments.rs` — 删 TARGET_TEST_RUN 分支
- `backend/src/main.rs` — 删 test-runs/test-case-links 路由；加 test-cases review/bugs 路由
- `backend/src/services/audit.rs` — 删 ACTION_TEST_RUN_* / TARGET_TEST_RUN / ACTION_TEST_CASE_LINK 等；加 ACTION_TEST_CASE_REVIEW_*
- `apps/admin/src/api/workItems.ts` — 加 origin_test_case_id 字段 + 改 createWorkItem 支持
- `apps/admin/src/api/testCases.ts` — 加 story_id/review_status；加 submitReview/approveReview/listTestCaseBugs；删 LinkedStory/link/unlink
- `apps/admin/src/api/attachments.ts` — AttachmentTarget 删 test_run 字面量
- `apps/admin/src/router/index.ts` — 删 ProjectTestRuns import + project-test-runs 路由
- `apps/admin/src/views/project/ProjectLayout.vue` — 删 project-test-runs Tab + e 键 binding
- `apps/admin/src/views/project/ProjectTestCases.vue` — 改树形渲染
- `apps/admin/src/views/project/TestCaseDetail.vue` — 加归属/评审/Bug 反向 + 删 run 历史/verify
- `apps/admin/src/components/test/TestCaseDialog.vue` — story_id 必填 + 改归属交互
- `apps/admin/src/components/test/BugTransitionDialog.vue` — 删 verify-run 引导分支
- `apps/admin/src/components/WorkItemDialog.vue` — 删关联 runs section + 加 defaultOriginTestCaseId props + 加源自用例 section
- `scripts/seed-demo.py` — 删 ensure_test_runs_and_bug + ensure_test_case 加 story_id 必填 + demo Bug 挂 origin_test_case_id

### 删除
- `backend/src/entity/test_run.rs`
- `backend/src/entity/test_case_story_link.rs`
- `backend/src/handlers/test_runs.rs`
- `apps/admin/src/api/testRuns.ts`
- `apps/admin/src/views/project/ProjectTestRuns.vue`
- `apps/admin/src/components/test/TestRunDialog.vue`

---

## Phase A — schema 迁移

### Task 1: bootstrap P9 块（DROP + ALTER + backfill + NOT NULL + INDEX）

**Files:**
- Modify: `backend/src/bootstrap.rs`（在 `apply_migrations` 末尾追加 P9 块）

P9 是 iter/5 schema 改造的统一入口，幂等可重跑（NOT NULL 部分不重新设置已生效列）。

- [ ] **Step 1: 追加 P9 块**

打开 `backend/src/bootstrap.rs`，定位到 `apply_migrations` 函数 migrations 数组末尾（P8 块之后、`];` 之前），追加：

```rust
        // ============ P9 iter/5 测试端做减法 + 用例评审 ============
        // 1) test_cases 加 review_status + story_id（先可空）
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS story_id BIGINT",

        // 2) backfill story_id：取 link 表第一条（仅在 link 表仍存在时执行——保证 P9 块二次启动安全）
        //    PostgreSQL parse 时若直接引用 test_case_story_links，删表后 backend 重启会爆 "relation does not exist"，
        //    所以包到 PL/pgSQL DO 块里走运行时查表存在性。
        r#"DO $$
           BEGIN
             IF to_regclass('public.test_case_story_links') IS NOT NULL THEN
               UPDATE test_cases tc SET story_id = (
                 SELECT work_item_id FROM test_case_story_links
                 WHERE test_case_id = tc.id LIMIT 1
               ) WHERE tc.story_id IS NULL;
             END IF;
           END $$"#,

        // 3) 先 DROP test_runs + link 表（它们对 test_cases 有 FK，挡住后续 DELETE 孤儿用例）
        //    test_runs.test_case_id 和 test_case_story_links.test_case_id 都 FK 到 test_cases(id) 无 CASCADE。
        "DROP TABLE IF EXISTS test_runs",
        "DROP TABLE IF EXISTS test_case_story_links",

        // 4) 没挂 Story 的孤儿用例清除（demo seed 可重建）
        "DELETE FROM test_cases WHERE story_id IS NULL",

        // 5) story_id NOT NULL + 索引
        "ALTER TABLE test_cases ALTER COLUMN story_id SET NOT NULL",
        "CREATE INDEX IF NOT EXISTS test_cases_story_id_idx ON test_cases(story_id)",

        // 6) work_items 加 origin_test_case_id + 部分索引
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS origin_test_case_id BIGINT",
        "CREATE INDEX IF NOT EXISTS work_items_origin_tc_idx ON work_items(origin_test_case_id) WHERE origin_test_case_id IS NOT NULL",
```

- [ ] **Step 2: cargo check（暂时还有 unused，entity 没删）**

```bash
cd backend && cargo check 2>&1 | tail -3
```

预期: 0 errors。可能 warn `entity::test_run` 还在但表已删 — 运行时才报错，cargo check 编译期看不到。

- [ ] **Step 3: 启动 backend 让 P9 生效（如 docker 可用）**

```bash
./scripts/start-services.sh status 2>&1 | grep -E "5434|18090"
```

如果 `:18090 backend UP`，说明 backend 已经在跑 iter/5 之前的代码，需要 restart：

```bash
./scripts/start-services.sh stop 2>&1 | tail -5
./scripts/start-services.sh start --no-db --no-admin 2>&1 | tail -15
```

预期：backend UP，启动日志显示 P9 statements applied（看 `tail /tmp/worksy-logs/backend.log | grep "schema migrations"`）。

如果 docker 不可用，跳过 Step 3，仅依靠 cargo check 静态校验。

- [ ] **Step 4: psql 验证 schema**（如 backend 已起）

```bash
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\dt" 2>&1 | grep -E "test_run|test_case_story_link"
# 预期: 无输出（2 张表都删了）

PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d test_cases" 2>&1 | grep -E "story_id|review_status"
# 预期: story_id bigint NOT NULL + review_status varchar(16)

PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d work_items" 2>&1 | grep origin_test_case_id
# 预期: origin_test_case_id bigint
```

- [ ] **Step 5: Commit**

```bash
git add backend/src/bootstrap.rs
git commit -m "feat(backend): P9 测试端 schema 收尾(删 test_runs + 加 story_id/review_status/origin_test_case_id)"
```

**重要提示**：此时 entity 和 handler 引用 `test_run` / `test_case_story_link` 还在 → 后端 cargo check 仍能过但 runtime 会 panic（启动 backend 时 entity 想 select 已删表）。这是中间态，Task 2-3 处理。

---

## Phase B — 后端撤 test_runs / link 表

### Task 2: 删 test_run / test_case_story_link entity + handler 文件

**Files:**
- Delete: `backend/src/entity/test_run.rs`
- Delete: `backend/src/entity/test_case_story_link.rs`
- Delete: `backend/src/handlers/test_runs.rs`
- Modify: `backend/src/entity/mod.rs`（删 2 个 pub mod）
- Modify: `backend/src/handlers/mod.rs`（删 1 个 pub mod）

- [ ] **Step 1: 删 3 个文件**

```bash
rm backend/src/entity/test_run.rs
rm backend/src/entity/test_case_story_link.rs
rm backend/src/handlers/test_runs.rs
```

- [ ] **Step 2: 改 entity/mod.rs 删 2 行 pub mod**

定位：
```bash
grep -nE "pub mod test_run|pub mod test_case_story_link" backend/src/entity/mod.rs
```

应该看到 2 行：
- `pub mod test_run;`
- `pub mod test_case_story_link;`

用 Edit 删除这 2 行（其它 pub mod 保留）。

- [ ] **Step 3: 改 handlers/mod.rs 删 pub mod test_runs**

定位：
```bash
grep -n "pub mod test_runs" backend/src/handlers/mod.rs
```

用 Edit 删除 `pub mod test_runs;` 这一行。

- [ ] **Step 4: cargo check（中间态，预期有大量 downstream error）**

```bash
cd backend && cargo check 2>&1 | tail -20
```

预期：报错来自：
- `main.rs` 引用 `handlers::test_runs::*`
- `handlers::attachments` 仍 import `entity::test_run` 或 `TARGET_TEST_RUN`
- `services::audit` 常量 `ACTION_TEST_RUN_*` 仍在用
- `handlers::test_cases` 引用 `entity::test_case_story_link`

所有 errors 应集中在 main.rs / handlers/{attachments,test_cases}.rs / services/audit.rs，**不应**指向被改动的 entity/mod.rs 或 handlers/mod.rs 本身。这些 Task 3-5 清理。

- [ ] **Step 5: Commit 中间态**

```bash
git add backend/src/entity/ backend/src/handlers/
git commit -m "feat(backend): 删 test_run/test_case_story_link entity + handlers/test_runs"
```

---

### Task 3: 删 main.rs test-runs/link 路由 + audit/notify 常量

**Files:**
- Modify: `backend/src/main.rs`（删 test-runs 路由 + test_cases links 路由）
- Modify: `backend/src/services/audit.rs`（删 ACTION_TEST_RUN_* / TARGET_TEST_RUN / ACTION_TEST_CASE_LINK / ACTION_TEST_CASE_UNLINK 等）
- Modify: `backend/src/entity/notification.rs`（删 KIND_TEST_RUN_FAIL 如有）
- Modify: `backend/src/handlers/test_cases.rs`（删 link_to_story / unlink_from_story / list_work_item_test_cases handler 函数 + 顶部 test_case_story_link 引用）

- [ ] **Step 1: 定位 main.rs 路由**

```bash
grep -nE "test_runs::|test_cases::link|test_cases::unlink|test_cases::list_work_item" backend/src/main.rs
grep -nE "/test-runs|/test-cases/.*links|/work-items/.*test-cases" backend/src/main.rs
```

应该列出 test-runs 相关 7 条 + test_cases links 相关 3 条 `.route(...)`。

- [ ] **Step 2: Edit main.rs 删除路由**

依次删除：
- `// test runs` 注释 + 整个 test-runs 路由块（CRUD + create-bug）
- `// test case links` 注释 + 3 个 link/unlink/反向 路由

注意 `.route(...).route(...)` 链式调用，删除后保证前后链不断。

- [ ] **Step 3: 改 services/audit.rs 删常量**

```bash
grep -nE "ACTION_TEST_RUN|TARGET_TEST_RUN|ACTION_TEST_CASE_LINK|ACTION_TEST_CASE_UNLINK" backend/src/services/audit.rs
```

依次用 Edit 删除（可能 4-6 行）：
- `pub const ACTION_TEST_RUN_CREATE: ...`
- `pub const ACTION_TEST_RUN_UPDATE: ...`
- `pub const ACTION_TEST_RUN_FAIL_CREATE_BUG: ...` （如有）
- `pub const TARGET_TEST_RUN: ...`
- `pub const ACTION_TEST_CASE_LINK: ...`
- `pub const ACTION_TEST_CASE_UNLINK: ...`

保留 `ACTION_TEST_CASE_*` 中 CREATE / UPDATE / ARCHIVE 等业务常量。

- [ ] **Step 4: 改 entity/notification.rs**

```bash
grep -n "KIND_TEST_RUN" backend/src/entity/notification.rs
```

如有 `pub const KIND_TEST_RUN_FAIL: ...` 用 Edit 删除该行。如果 grep 无输出，跳过。

- [ ] **Step 5: 改 handlers/test_cases.rs 删 link handler 函数**

```bash
grep -nE "fn link_to_story|fn unlink_from_story|fn list_work_item_test_cases|test_case_story_link" backend/src/handlers/test_cases.rs
```

定位后用 Edit 删除：
- 顶部 `use crate::entity::{..., test_case_story_link, ...}` 中删 `test_case_story_link`
- `link_to_story` async fn 整个函数
- `unlink_from_story` async fn 整个函数
- `list_work_item_test_cases` async fn 整个函数
- 任何 `ACTION_TEST_CASE_LINK / UNLINK` 的引用

注意：仅删上述函数和引用，**保留** `list_test_cases / create_test_case / get_test_case / update_test_case / delete_test_case / archive_test_case / reactivate_test_case`。

- [ ] **Step 6: cargo check（应该接近干净，剩 attachments.rs 的 TARGET_TEST_RUN）**

```bash
cd backend && cargo check 2>&1 | tail -15
```

预期：error 集中在 `handlers/attachments.rs` 引用 `TARGET_TEST_RUN` / `entity::test_run` 那块。Task 4 处理。

- [ ] **Step 7: Commit**

```bash
git add backend/src/main.rs backend/src/services/audit.rs backend/src/entity/notification.rs backend/src/handlers/test_cases.rs
git commit -m "feat(backend): 删 test_runs/test_case_links 路由 + audit/notify 相关常量"
```

---

### Task 4: attachments 收窄 target_type（删 test_run 分支 + 常量）

**Files:**
- Modify: `backend/src/handlers/attachments.rs`（删 TEST_RUN match arm + import）
- Modify: `backend/src/entity/attachment.rs`（删 TARGET_TEST_RUN 常量 + is_valid_target_type 收回 3 种）

- [ ] **Step 1: 定位**

```bash
grep -nE "TARGET_TEST_RUN|test_run::|TEST_RUN" backend/src/handlers/attachments.rs backend/src/entity/attachment.rs
```

`handlers/attachments.rs` 应该有：
- 顶部 use 块里 `TARGET_TEST_RUN` 和 `test_run`
- `resolve_project_id` 函数 `TARGET_TEST_RUN =>` arm
- `upload_attachment` 函数 role gate `TARGET_TEST_CASE | TARGET_TEST_RUN =>` arm（删 TEST_RUN，保留 TEST_CASE）

`entity/attachment.rs` 应该有：
- `pub const TARGET_TEST_RUN: ...` 行
- `is_valid_target_type` 函数中 `|| t == TARGET_TEST_RUN` 子句

- [ ] **Step 2: Edit handlers/attachments.rs**

删除：
- 顶部 use 块中 `TARGET_TEST_RUN` 和 `test_run`
- `resolve_project_id` 中 `TARGET_TEST_RUN => { ... Ok(run.project_id) }` 整个 arm（约 5-8 行）
- `upload_attachment` 中 role gate arm 把 `TARGET_TEST_CASE | TARGET_TEST_RUN => { ... }` 改成 `TARGET_TEST_CASE => { ... }`（保留 ROLE_OWNER/PM/QA/DEV 不变）

剩余 4 种 target_type 应为：`TARGET_WORK_ITEM / TARGET_DOCUMENT / TARGET_TEST_CASE` + `_` fallback。

- [ ] **Step 3: Edit entity/attachment.rs**

删除：
- `pub const TARGET_TEST_RUN: &str = "test_run";` 一行
- `is_valid_target_type` 函数中 `|| t == TARGET_TEST_RUN` 一行

剩余 `is_valid_target_type`：
```rust
pub fn is_valid_target_type(t: &str) -> bool {
    t == TARGET_WORK_ITEM
        || t == TARGET_DOCUMENT
        || t == TARGET_TEST_CASE
}
```

- [ ] **Step 4: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -10
```

预期: 0 errors。可能 1-2 unused warnings（如 `ROLE_QA` 在 attachments.rs 内已无 TEST_RUN 后 grep 看是否仍被 TEST_CASE 用到 — TEST_CASE arm 用 OWNER/PM/QA/DEV，所以 ROLE_QA 仍用）。

- [ ] **Step 5: Commit**

```bash
git add backend/src/handlers/attachments.rs backend/src/entity/attachment.rs
git commit -m "feat(backend): attachments target_type 收窄到 3 种(删 test_run)"
```

后端撤 iter/2 至此干净。

---

## Phase C — 后端加 review + 外键约束

### Task 5: test_case entity 加 story_id + review_status + 评审常量 + handler 校验

**Files:**
- Modify: `backend/src/entity/test_case.rs`（加字段 + 常量 + 函数）
- Modify: `backend/src/handlers/test_cases.rs`（TestCaseView 暴露字段；create_test_case 校验 story_id；update_test_case 允许改 story_id）

- [ ] **Step 1: 改 entity/test_case.rs 加字段**

定位 Model struct：
```bash
grep -nE "pub struct Model|pub priority|pub module" backend/src/entity/test_case.rs
```

在 `pub module: Option<String>,` 之后（或 Model 末尾时间字段之前的合适位置）插入：

```rust
    /// 归属 Story（iter/5）。FK work_items.id (type='story')，必填。
    pub story_id: i64,

    /// 评审状态（iter/5）。`pending` / `approved` / NULL=未提交。
    pub review_status: Option<String>,
```

字段顺序：保持紧邻其它业务字段，时间字段（created_at/updated_at/deleted_at）仍在末尾。

- [ ] **Step 2: 改 entity/test_case.rs 末尾追加评审常量 + 函数**

定位现有常量区（如 `STATUS_ACTIVE / STATUS_ARCHIVED`）末尾，在文件末尾追加：

```rust
// ============ 评审状态(iter/5) ============
pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_APPROVED: &str = "approved";

#[allow(dead_code)]
pub const ALL_REVIEW_STATUSES: &[&str] = &[REVIEW_PENDING, REVIEW_APPROVED];

#[allow(dead_code)]
pub fn is_valid_review_status(s: &str) -> bool {
    ALL_REVIEW_STATUSES.contains(&s)
}

/// 评审状态机：3 条合法迁移
/// - NULL → pending      (submit)
/// - approved → pending  (resubmit)
/// - pending → approved  (approve)
pub fn review_can_transition(from: Option<&str>, to: &str) -> bool {
    matches!(
        (from, to),
        (None | Some(REVIEW_APPROVED), REVIEW_PENDING)
            | (Some(REVIEW_PENDING), REVIEW_APPROVED)
    )
}
```

注意 `ALL_REVIEW_STATUSES` 和 `is_valid_review_status` 不会被 Task 6 的 handler 用（handler 只用 `REVIEW_PENDING/APPROVED` + `review_can_transition`），所以预先标 `#[allow(dead_code)]` 对齐 iter/4 同款做法。

- [ ] **Step 3: 改 handlers/test_cases.rs TestCaseView struct**

定位：
```bash
grep -nE "pub struct TestCaseView|pub priority|pub status: |pub author_id" backend/src/handlers/test_cases.rs
```

TestCaseView 加字段（紧邻 `pub status: String` 或 `pub module: ...`）：

```rust
    pub story_id: i64,
    pub review_status: Option<String>,
```

在 `impl From<test_case::Model> for TestCaseView` 中加映射：

```rust
            story_id: m.story_id,
            review_status: m.review_status,
```

- [ ] **Step 4: 改 create_test_case 校验 story_id**

定位 `create_test_case` async fn。在 payload 解析后、insert 前增加：

```rust
    // 校验 story_id 对应 work_item 存在 + 未软删 + 同项目 + type='story'
    let story = work_item::Entity::find_by_id(payload.story_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::BadRequest("story_id 不存在或已删除".into()))?;
    if story.project_id != project_id {
        return Err(ApiError::BadRequest("story_id 不属于本项目".into()));
    }
    if story.r#type != work_item::TYPE_STORY {
        return Err(ApiError::BadRequest("story_id 必须指向 type='story' 的工作项".into()));
    }
```

并将 ActiveModel 增加 `story_id: Set(payload.story_id)`。如果 `work_item::TYPE_STORY` 未在 use 块中导入，确保顶部加 `use crate::entity::work_item;` 或合并到现有 use。

CreateTestCaseInput / payload struct 加 `pub story_id: i64,` 字段（如果之前用单独 struct）。

- [ ] **Step 5: 改 update_test_case 允许改 story_id**

UpdatePayload struct 加 `pub story_id: Option<i64>,`（可选意为不传不改）。

在 update_test_case 中，如果 `payload.story_id.is_some()`：

```rust
    if let Some(new_story_id) = payload.story_id {
        let story = work_item::Entity::find_by_id(new_story_id)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(&state.db).await?
            .ok_or(ApiError::BadRequest("story_id 不存在或已删除".into()))?;
        if story.project_id != row.project_id {
            return Err(ApiError::BadRequest("story_id 不属于本项目".into()));
        }
        if story.r#type != work_item::TYPE_STORY {
            return Err(ApiError::BadRequest("story_id 必须指向 type='story' 的工作项".into()));
        }
        am.story_id = Set(new_story_id);
    }
```

- [ ] **Step 6: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -10
```

预期: 0 errors。可能 unused warning（review 常量/函数尚未引用）已 allow，应该干净。

- [ ] **Step 7: Commit**

```bash
git add backend/src/entity/test_case.rs backend/src/handlers/test_cases.rs
git commit -m "feat(backend): test_case 加 story_id/review_status 字段 + 评审常量 + create/update 校验"
```

---

### Task 6: review handler + main.rs 路由 + audit 常量 + WorkItemView 暴露 origin_test_case_id + GET /test-cases/:id/bugs

**Files:**
- Create: `backend/src/handlers/test_cases_review.rs`
- Modify: `backend/src/handlers/mod.rs`（加 pub mod test_cases_review）
- Modify: `backend/src/main.rs`（加 3 条路由：review/submit、review/approve、bugs）
- Modify: `backend/src/services/audit.rs`（加 2 个 action 常量）
- Modify: `backend/src/entity/work_item.rs`（加 origin_test_case_id 字段）
- Modify: `backend/src/handlers/work_items.rs`（WorkItemView 暴露 origin_test_case_id；create/update 接受 + 校验）
- Modify: `backend/src/handlers/test_cases.rs`（新增 list_test_case_bugs handler）

- [ ] **Step 1: 加 audit 常量**

打开 `backend/src/services/audit.rs`，找现有 `ACTION_WORK_ITEM_REVIEW_*`（iter/4 加的）附近，追加：

```rust
pub const ACTION_TEST_CASE_REVIEW_SUBMIT: &str = "test_case.review.submit";
pub const ACTION_TEST_CASE_REVIEW_APPROVE: &str = "test_case.review.approve";
```

- [ ] **Step 2: 改 entity/work_item.rs 加 origin_test_case_id 字段**

定位 Model struct 中 `bug_status` / `review_status` 字段（iter/2 + iter/4 加的）之后位置，插入：

```rust
    /// 源自测试用例的 Bug（iter/5）。仅 type='bug' 时有意义。
    pub origin_test_case_id: Option<i64>,
```

- [ ] **Step 3: 改 handlers/work_items.rs WorkItemView 暴露字段**

定位 `pub struct WorkItemView` + `pub bug_status: ...` 那行附近，加：

```rust
    pub origin_test_case_id: Option<i64>,
```

在 `impl From<work_item::Model>` 中对应位置加映射：

```rust
            origin_test_case_id: m.origin_test_case_id,
```

- [ ] **Step 4: create_work_item / update_work_item 接受 origin_test_case_id**

CreateWorkItemInput / UpdatePayload struct 加 `pub origin_test_case_id: Option<i64>,`。

在 create_work_item 校验逻辑里（在保存前），如果 type='bug' 且 origin_test_case_id is_some：

```rust
    if let Some(tc_id) = payload.origin_test_case_id {
        if payload.r#type != work_item::TYPE_BUG {
            return Err(ApiError::BadRequest("origin_test_case_id 仅 type='bug' 可设置".into()));
        }
        let tc = test_case::Entity::find_by_id(tc_id)
            .filter(test_case::Column::DeletedAt.is_null())
            .one(&state.db).await?
            .ok_or(ApiError::BadRequest("origin_test_case_id 不存在或已删除".into()))?;
        if tc.project_id != project_id {
            return Err(ApiError::BadRequest("origin_test_case_id 不属于本项目".into()));
        }
    }
```

ActiveModel 加 `origin_test_case_id: Set(payload.origin_test_case_id)`。

update_work_item 同样：如果 payload 携带 `Some(Some(tc_id))` 改值、`Some(None)` 清空、`None` 不动。serde 默认行为下，可用 `Option<Option<i64>>` 或 `#[serde(default, skip_serializing_if = "Option::is_none")]` 配合 helper enum 实现 — 为简化，本任务采纳"PATCH 传 0 等价于清空、传正值校验后更新、不传不动"约定：

```rust
    if let Some(tc_id) = payload.origin_test_case_id {
        if tc_id == 0 {
            am.origin_test_case_id = Set(None);
        } else {
            if row.r#type != work_item::TYPE_BUG {
                return Err(ApiError::BadRequest("origin_test_case_id 仅 type='bug' 可设置".into()));
            }
            let tc = test_case::Entity::find_by_id(tc_id)
                .filter(test_case::Column::DeletedAt.is_null())
                .one(&state.db).await?
                .ok_or(ApiError::BadRequest("origin_test_case_id 不存在或已删除".into()))?;
            if tc.project_id != row.project_id {
                return Err(ApiError::BadRequest("origin_test_case_id 不属于本项目".into()));
            }
            am.origin_test_case_id = Set(Some(tc_id));
        }
    }
```

确保顶部 use 包含 `crate::entity::test_case`。

- [ ] **Step 5: 新增 handlers/test_cases_review.rs**

创建 `backend/src/handlers/test_cases_review.rs`：

```rust
use axum::{extract::{Path, State}, Json};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, EntityTrait};
use serde_json::json;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        test_case::{self, review_can_transition, REVIEW_APPROVED, REVIEW_PENDING},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

pub async fn submit_review(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    if row.deleted_at.is_some() { return Err(ApiError::NotFound("测试用例")); }
    ensure_member(&state.db, row.project_id, &user).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_PENDING) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: test_case::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_PENDING.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(&state.db, AuditEntry {
        org_id: user.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_CASE_REVIEW_SUBMIT,
        target_type: audit::TARGET_TEST_CASE,
        target_id: tc_id,
        project_id: Some(row_pid),
        summary: format!("提交测试用例 {} 评审", row_key),
        before: Some(json!({"review_status": from_str})),
        after: Some(json!({"review_status": REVIEW_PENDING})),
    }).await;

    Ok(Json(json!({"review_status": REVIEW_PENDING})))
}

pub async fn approve_review(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = test_case::Entity::find_by_id(tc_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    if row.deleted_at.is_some() { return Err(ApiError::NotFound("测试用例")); }
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_APPROVED) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: test_case::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_APPROVED.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(&state.db, AuditEntry {
        org_id: user.org_id, actor_id: user.id,
        action: audit::ACTION_TEST_CASE_REVIEW_APPROVE,
        target_type: audit::TARGET_TEST_CASE,
        target_id: tc_id,
        project_id: Some(row_pid),
        summary: format!("批准测试用例 {} 评审", row_key),
        before: Some(json!({"review_status": from_str})),
        after: Some(json!({"review_status": REVIEW_APPROVED})),
    }).await;

    Ok(Json(json!({"review_status": REVIEW_APPROVED})))
}
```

**注意检查** `audit::TARGET_TEST_CASE` 是否已存在于 audit.rs。若不存在，加：

```rust
pub const TARGET_TEST_CASE: &str = "test_case";
```

(iter/2 应该已经加过，确认下。)

- [ ] **Step 6: 改 handlers/mod.rs 加新模块**

打开 `backend/src/handlers/mod.rs`，找 `pub mod test_cases;` 那行下方加：

```rust
pub mod test_cases_review;
```

保持字母顺序。

- [ ] **Step 7: 新增 list_test_case_bugs handler**

打开 `backend/src/handlers/test_cases.rs`，末尾追加：

```rust
/// GET /test-cases/:id/bugs — 该用例发现的所有 Bug（type='bug' AND origin_test_case_id=:id）。
pub async fn list_test_case_bugs(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<crate::handlers::work_items::WorkItemView>>> {
    let tc = test_case::Entity::find_by_id(tc_id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db).await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_member(&state.db, tc.project_id, &user).await?;

    let bugs = work_item::Entity::find()
        .filter(work_item::Column::OriginTestCaseId.eq(tc_id))
        .filter(work_item::Column::Type.eq(work_item::TYPE_BUG))
        .filter(work_item::Column::DeletedAt.is_null())
        .order_by_desc(work_item::Column::CreatedAt)
        .all(&state.db).await?;

    Ok(Json(bugs.into_iter().map(crate::handlers::work_items::WorkItemView::from).collect()))
}
```

确保顶部 use 块含 `ColumnTrait, QueryOrder, EntityTrait, QueryFilter`。

- [ ] **Step 8: 改 main.rs 注册 3 个新路由**

定位 `/test-cases/:id` 路由附近，追加：

```rust
        .route("/test-cases/:id/review/submit", post(handlers::test_cases_review::submit_review))
        .route("/test-cases/:id/review/approve", post(handlers::test_cases_review::approve_review))
        .route("/test-cases/:id/bugs", get(handlers::test_cases::list_test_case_bugs))
```

- [ ] **Step 9: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -15
```

预期: 0 errors。

可能的问题：
- `OriginTestCaseId` Column variant 不存在 → SeaORM 会自动从 Model 字段名生成，确认字段已加（Step 2）。
- `audit::TARGET_TEST_CASE` 未定义 → Step 5 已补。

- [ ] **Step 10: Commit**

```bash
git add backend/src/handlers/ backend/src/entity/work_item.rs backend/src/main.rs backend/src/services/audit.rs
git commit -m "feat(backend): test_case review endpoint + origin_test_case_id + GET /test-cases/:id/bugs"
```

后端 iter/5 改造至此完成。

---

## Phase D — 前端撤 test-runs

### Task 7: 删 ProjectTestRuns + TestRunDialog + api/testRuns + router + ProjectLayout Tab

**Files:**
- Delete: `apps/admin/src/views/project/ProjectTestRuns.vue`
- Delete: `apps/admin/src/components/test/TestRunDialog.vue`
- Delete: `apps/admin/src/api/testRuns.ts`
- Modify: `apps/admin/src/router/index.ts`（删 ProjectTestRuns import + project-test-runs 路由）
- Modify: `apps/admin/src/views/project/ProjectLayout.vue`（删 project-test-runs Tab + e binding）

- [ ] **Step 1: 删 3 个文件**

```bash
rm apps/admin/src/views/project/ProjectTestRuns.vue
rm apps/admin/src/components/test/TestRunDialog.vue
rm apps/admin/src/api/testRuns.ts
```

- [ ] **Step 2: 改 router/index.ts**

```bash
grep -nE "ProjectTestRuns|project-test-runs" apps/admin/src/router/index.ts
```

应该看到：
- 顶部 `import ProjectTestRuns from '@/views/project/ProjectTestRuns.vue'`
- 路由块 `{ path: 'test-runs', name: 'project-test-runs', component: ProjectTestRuns },`

用 Edit 删除这 2 项。

- [ ] **Step 3: 改 ProjectLayout.vue**

```bash
grep -nE "project-test-runs|测试执行|^\s+e: " apps/admin/src/views/project/ProjectLayout.vue
```

依次用 Edit 删除：
- TAB_ITEMS 中 `{ value: 'project-test-runs', label: '测试执行' },` 一项
- TAB_BINDINGS 中 `e: { name: 'project-test-runs', label: '测试执行' },` 一项

不复用 `e` 键，避免肌肉记忆冲突。

- [ ] **Step 4: pnpm type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期: 报错指向：
- `WorkItemDialog.vue` 引用 `listWorkItemTestRuns` 或 `testRuns` api
- `BugTransitionDialog.vue` 引用 verify-run 相关函数
- 任何其它引用已删 `@/api/testRuns` 的文件

如果是上述 Task 8 范围的错误，记下来，本任务直接 commit 中间态。

- [ ] **Step 5: Commit 中间态**

```bash
git add apps/admin/src/views/project/ProjectTestRuns.vue apps/admin/src/components/test/TestRunDialog.vue apps/admin/src/api/testRuns.ts apps/admin/src/router/index.ts apps/admin/src/views/project/ProjectLayout.vue
git commit -m "feat(admin): 删 ProjectTestRuns + TestRunDialog + api/testRuns + Tab/route"
```

---

### Task 8: 清 WorkItemDialog 关联 runs + BugTransitionDialog verify-run 引导

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`（删关联 runs section + 相关 ref/function/import）
- Modify: `apps/admin/src/components/test/BugTransitionDialog.vue`（删 fixed→verified 生成 run 引导分支）

- [ ] **Step 1: 定位 WorkItemDialog.vue**

```bash
grep -nE "listWorkItemTestRuns|linkedRuns|关联 runs|关联.*运行|@/api/testRuns" apps/admin/src/components/WorkItemDialog.vue
```

应找到：
- 顶部 import `{ listWorkItemTestRuns } from '@/api/testRuns'`（或类似）
- `const linkedRuns = ref<...>([])` 之类的 ref
- `async function loadLinkedRuns()` 函数
- 主 loadEdit 流程里 `await loadLinkedRuns()` 调用
- reset() 里 `linkedRuns.value = []` 行
- 模板中 `<section>` 显示关联 runs

- [ ] **Step 2: Edit 删除上述全部命中**

按倒序删除（避免 line 漂移）：
1. 模板中关联 runs `<section>` 整段
2. `reset()` 中 `linkedRuns.value = []`
3. `loadEdit` 中 `await loadLinkedRuns()`
4. `loadLinkedRuns` 函数体
5. `linkedRuns` ref 声明
6. 顶部 testRuns import

- [ ] **Step 3: 定位 BugTransitionDialog.vue**

```bash
grep -nE "verify|生成验证|run|testRuns" apps/admin/src/components/test/BugTransitionDialog.vue
```

iter/2 实施时为 fixed → verified 流转添加了"是否生成一个验证 run"的引导。可能形态：
- 一个 v-if 显示的 section 提示用户创建验证 run
- 函数 `generateVerifyRun(...)`
- import from `@/api/testRuns`

如果整个 BugTransitionDialog 只是简单的"选目标状态 + 备注 + 提交"，可能只需要删 import + 调用；如果有专门 section，连 UI 一起删。

**注意**：5 态状态机本身（OPEN / IN_PROGRESS / FIXED / VERIFIED / CLOSED 之间的合法迁移）保留不动。本步只删 verify 后联动创建 run 的引导，保留 verify 按钮和状态切换逻辑。

- [ ] **Step 4: 用 Edit 删除**

依据 Step 3 grep 结果，逐处 Edit：
- 删 import `testRuns`
- 删 `generateVerifyRun` 函数（如有）
- 删模板中"生成验证 run"section（如有）
- 删 watcher / submit 里调 `generateVerifyRun` 的代码

- [ ] **Step 5: pnpm type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期: 0 或仍剩 Task 9 范围的错误（attachments.ts / testCases.ts 引用未删 link 相关导出）。

- [ ] **Step 6: Commit**

```bash
git add apps/admin/src/components/WorkItemDialog.vue apps/admin/src/components/test/BugTransitionDialog.vue
git commit -m "feat(admin): WorkItemDialog 删关联 runs section + BugTransitionDialog 删 verify-run 引导"
```

---

### Task 9: api/attachments 收窄 + api/testCases 删 link + api/workItems 加 origin_test_case_id

**Files:**
- Modify: `apps/admin/src/api/attachments.ts`（AttachmentTarget 删 'test_run' 字面量）
- Modify: `apps/admin/src/api/testCases.ts`（删 LinkedStory/linkTestCaseToStory/unlinkTestCaseFromStory/listWorkItemTestCases；加 story_id/review_status 字段；加 submitReview/approveReview/listTestCaseBugs 函数 + ReviewStatus 复用 workItems.ts）
- Modify: `apps/admin/src/api/workItems.ts`（WorkItem interface 加 origin_test_case_id；createWorkItem/updateWorkItem 支持）

- [ ] **Step 1: 改 api/attachments.ts**

定位：
```bash
grep -nE "AttachmentTarget" apps/admin/src/api/attachments.ts
```

应该有一行：
```ts
export type AttachmentTarget = 'work_item' | 'document' | 'test_case' | 'test_run'
```

改为：
```ts
export type AttachmentTarget = 'work_item' | 'document' | 'test_case'
```

- [ ] **Step 2: 改 api/testCases.ts 添加 story_id / review_status 字段**

定位 TestCase interface：
```bash
grep -nE "export interface TestCase" apps/admin/src/api/testCases.ts
```

在 interface 内适当位置（紧邻 priority/module 字段附近）添加：

```ts
  story_id: number
  review_status: ReviewStatus | null
```

确保顶部从 workItems.ts import 类型：

```ts
import type { ReviewStatus } from './workItems'
```

(`ReviewStatus` 是 iter/4 在 workItems.ts 加的 'pending' | 'approved'，testCases 直接复用。)

- [ ] **Step 3: 改 api/testCases.ts 删 link 相关**

定位：
```bash
grep -nE "LinkedStory|linkTestCaseToStory|unlinkTestCaseFromStory|listWorkItemTestCases" apps/admin/src/api/testCases.ts
```

依次用 Edit 删除：
- `export interface LinkedStory { ... }` 整段
- `export async function linkTestCaseToStory(...)` 整段
- `export async function unlinkTestCaseFromStory(...)` 整段
- `export async function listWorkItemTestCases(...)` 整段

- [ ] **Step 4: 改 api/testCases.ts createTestCase / updateTestCase 加 story_id 参数**

定位现有 createTestCase 函数。Body payload type 加 `story_id: number` 必填。updateTestCase Body 加 `story_id?: number` 可选。例：

```ts
export async function createTestCase(
  projectId: number,
  payload: {
    story_id: number          // 必填
    title: string
    priority: Priority
    module?: string | null
    preconditions?: string | null
    steps: TestStep[]
    postconditions?: string | null
  }
): Promise<TestCase> {
  const { data } = await client.post<TestCase>(`/projects/${projectId}/test-cases`, payload)
  return data
}

export async function updateTestCase(
  tcId: number,
  payload: Partial<{
    story_id: number
    title: string
    priority: Priority
    module: string | null
    preconditions: string | null
    steps: TestStep[]
    postconditions: string | null
    status: TestCaseStatus
  }>
): Promise<TestCase> {
  const { data } = await client.patch<TestCase>(`/test-cases/${tcId}`, payload)
  return data
}
```

(保留原 createTestCase/updateTestCase 的其它字段，本步只改 signature 让 story_id 显式化。)

- [ ] **Step 5: 改 api/testCases.ts 加 review/bugs 函数**

文件末尾追加：

```ts
export async function submitReview(tcId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/test-cases/${tcId}/review/submit`)
  return data
}

export async function approveReview(tcId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/test-cases/${tcId}/review/approve`)
  return data
}

export async function listTestCaseBugs(tcId: number): Promise<WorkItem[]> {
  const { data } = await client.get<WorkItem[]>(`/test-cases/${tcId}/bugs`)
  return data
}
```

确保 `WorkItem` 类型已 import：

```ts
import type { WorkItem } from './workItems'
```

- [ ] **Step 6: 改 api/workItems.ts 加 origin_test_case_id 字段**

定位 WorkItem interface 中 `bug_status` / `review_status` 字段附近，加：

```ts
  origin_test_case_id: number | null
```

定位 createWorkItem / updateWorkItem Body payload，加 `origin_test_case_id?: number | null`（对齐后端 PATCH 0 等价于清空、正值校验、不传不动的约定，前端 TS 类型用 `number | null`，null 翻译为 0 由 axios 序列化时手动转）。

实际更简单：前端默认不传 → 不动；要清空 → 传 0；要设置 → 传正值。例：

```ts
export interface CreateWorkItemPayload {
  type: WorkItemType
  title: string
  // ...其它字段
  origin_test_case_id?: number | null    // 仅 type='bug' 有意义
}
```

- [ ] **Step 7: pnpm type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期：0 errors。可能还剩 ProjectTestCases / TestCaseDetail / TestCaseDialog 中现有列表呈现的 link 相关代码报错，那是 Task 10/11 范围。

如果有不在这三个文件的错误，记下来手动修。

- [ ] **Step 8: Commit**

```bash
git add apps/admin/src/api/
git commit -m "feat(admin): api/testCases 加 review/bugs + 删 link 相关；attachments 收窄；workItems 加 origin_test_case_id"
```

前端 api 层 iter/5 改造完成。

---

## Phase E — 前端加（树形 + 评审 + Bug 反向 + dialog）

### Task 10: 新建 TestCaseTreeNode + 改 ProjectTestCases 为树形

**Files:**
- Create: `apps/admin/src/components/test/TestCaseTreeNode.vue`
- Modify: `apps/admin/src/views/project/ProjectTestCases.vue`

- [ ] **Step 1: 新建 TestCaseTreeNode.vue**

创建 `apps/admin/src/components/test/TestCaseTreeNode.vue`：

```vue
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { ChevronRight, ChevronDown } from 'lucide-vue-next'
import type { TestCase } from '@/api/testCases'
import type { WorkItem } from '@/api/workItems'
import { REVIEW_STATUS_META } from '@/api/workItems'

const props = defineProps<{
  story: WorkItem
  cases: TestCase[]
  collapsed: boolean
}>()
const emit = defineEmits<{
  (e: 'toggle', storyId: number): void
}>()

const router = useRouter()

function toggle() {
  emit('toggle', props.story.id)
}

function goToStory() {
  router.push({ name: 'work-item-page', params: { id: props.story.id } })
}

function goToCase(tcId: number) {
  router.push({
    name: 'project-test-case-detail',
    params: { id: String(props.story.project_id), tcId: String(tcId) },
  })
}

const reviewSummary = computed(() => {
  const stats = { pending: 0, approved: 0, none: 0 }
  for (const tc of props.cases) {
    if (tc.review_status === 'pending') stats.pending++
    else if (tc.review_status === 'approved') stats.approved++
    else stats.none++
  }
  return stats
})
</script>

<template>
  <div class="border-b border-[var(--color-border)]">
    <!-- Story 节点 -->
    <div
      class="flex items-center gap-2 px-3 py-2 hover:bg-[var(--color-surface-hover)] cursor-pointer select-none"
      @click="toggle"
    >
      <component :is="collapsed ? ChevronRight : ChevronDown" :size="14" class="shrink-0 text-[var(--color-text-muted)]" />

      <span
        class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
        @click.stop="goToStory"
      >
        {{ story.key }}
      </span>

      <span class="font-medium text-sm flex-1 truncate">{{ story.title }}</span>

      <span class="text-xs text-[var(--color-text-muted)]">
        {{ cases.length }} 用例
      </span>

      <span
        v-if="reviewSummary.pending > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-amber-200 text-amber-800"
      >🟡 {{ reviewSummary.pending }}</span>
      <span
        v-if="reviewSummary.approved > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-emerald-200 text-emerald-800"
      >🟢 {{ reviewSummary.approved }}</span>
      <span
        v-if="reviewSummary.none > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-zinc-200 text-zinc-700"
      >⚪ {{ reviewSummary.none }}</span>
    </div>

    <!-- 用例子节点 -->
    <div v-if="!collapsed && cases.length > 0" class="pl-9 pr-3 pb-2">
      <div
        v-for="tc in cases"
        :key="tc.id"
        class="flex items-center gap-2 py-1.5 hover:bg-[var(--color-surface-hover)] rounded px-2 cursor-pointer"
        @click="goToCase(tc.id)"
      >
        <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ tc.key }}</span>
        <span class="text-sm flex-1 truncate">{{ tc.title }}</span>
        <span class="text-xs text-[var(--color-text-muted)]">{{ tc.priority }}</span>
        <span v-if="tc.module" class="text-xs px-1.5 py-0.5 rounded bg-zinc-100 text-zinc-600">{{ tc.module }}</span>
        <span v-if="tc.review_status" class="text-xs px-2 py-0.5 rounded"
          :class="REVIEW_STATUS_META[tc.review_status].color">
          {{ REVIEW_STATUS_META[tc.review_status].label }}
        </span>
        <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>
      </div>
    </div>

    <div v-else-if="!collapsed && cases.length === 0" class="pl-9 pr-3 pb-2 text-xs text-[var(--color-text-faint)] py-1.5">
      （无用例）
    </div>
  </div>
</template>
```

- [ ] **Step 2: 改 ProjectTestCases.vue 为树形渲染**

打开 `apps/admin/src/views/project/ProjectTestCases.vue`，整体重构 `<script setup>` + `<template>`。完整文件示例：

```vue
<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { Plus, RefreshCw, Search } from 'lucide-vue-next'
import { UiButton, UiSelect, type SelectOption } from '@/ui'
import { TestCaseDialog } from '@/components/test'
import TestCaseTreeNode from '@/components/test/TestCaseTreeNode.vue'
import {
  listTestCases,
  type Priority,
  type TestCase,
  type TestCaseStatus,
} from '@/api/testCases'
import { listWorkItems, type WorkItem } from '@/api/workItems'

const route = useRoute()
const projectId = computed(() => Number(route.params.id))

const list = ref<TestCase[]>([])
const stories = ref<WorkItem[]>([])
const loading = ref(false)

const filter = reactive({
  q: '',
  status: '' as TestCaseStatus | '',
  priority: '' as Priority | '',
  module: '',
  review: '' as 'pending' | 'approved' | 'none' | '',
})

const showDialog = ref(false)
const editingId = ref<number | null>(null)

const PRIORITY_OPTIONS: SelectOption[] = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高' },
  { value: 'p2', label: 'P2 中' },
  { value: 'p3', label: 'P3 低' },
]
const REVIEW_OPTIONS: SelectOption[] = [
  { value: 'pending', label: '待审' },
  { value: 'approved', label: '已审' },
  { value: 'none', label: '未提交' },
]

// 折叠态：localStorage 持久化
const COLLAPSE_KEY = 'worksy_tc_tree_collapsed'
const collapsed = ref<Set<number>>(new Set())

function loadCollapsed() {
  try {
    const raw = localStorage.getItem(COLLAPSE_KEY)
    if (raw) collapsed.value = new Set(JSON.parse(raw) as number[])
  } catch { /* ignore */ }
}
function saveCollapsed() {
  localStorage.setItem(COLLAPSE_KEY, JSON.stringify(Array.from(collapsed.value)))
}
function onToggle(storyId: number) {
  if (collapsed.value.has(storyId)) collapsed.value.delete(storyId)
  else collapsed.value.add(storyId)
  saveCollapsed()
}

async function refresh() {
  if (!Number.isFinite(projectId.value) || projectId.value <= 0) return
  loading.value = true
  try {
    const [tcs, wis] = await Promise.all([
      listTestCases(projectId.value, {}),
      listWorkItems(projectId.value, { type: 'story' }),
    ])
    list.value = tcs
    stories.value = wis
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  loadCollapsed()
  refresh()
})
watch(() => projectId.value, refresh)

const filtered = computed(() => list.value.filter((tc) => {
  if (filter.q.trim() && !tc.title.includes(filter.q.trim()) && !tc.key.includes(filter.q.trim())) return false
  if (filter.status && tc.status !== filter.status) return false
  if (filter.priority && tc.priority !== filter.priority) return false
  if (filter.module.trim() && tc.module !== filter.module.trim()) return false
  if (filter.review === 'pending' && tc.review_status !== 'pending') return false
  if (filter.review === 'approved' && tc.review_status !== 'approved') return false
  if (filter.review === 'none' && tc.review_status !== null) return false
  return true
}))

const storyGroups = computed(() => {
  return stories.value.map((story) => ({
    story,
    cases: filtered.value
      .filter((tc) => tc.story_id === story.id)
      .sort((a, b) => a.key.localeCompare(b.key)),
  }))
})

function onSaved() {
  showDialog.value = false
  editingId.value = null
  refresh()
}

function onNew() {
  editingId.value = null
  showDialog.value = true
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- 筛选 + 工具栏 -->
    <div class="flex flex-wrap gap-2 items-center px-3 py-2 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)]">
      <div class="relative">
        <Search :size="14" class="absolute left-2 top-1/2 -translate-y-1/2 text-[var(--color-text-muted)]" />
        <input
          v-model="filter.q"
          placeholder="搜 key/title"
          class="pl-7 pr-2 py-1 text-sm rounded border border-[var(--color-border)] bg-transparent w-44"
        />
      </div>
      <UiSelect
        v-model="filter.priority"
        :options="PRIORITY_OPTIONS"
        placeholder="优先级"
        class="w-28"
      />
      <UiSelect
        v-model="filter.review"
        :options="REVIEW_OPTIONS"
        placeholder="评审"
        class="w-28"
      />
      <input
        v-model="filter.module"
        placeholder="module"
        class="px-2 py-1 text-sm rounded border border-[var(--color-border)] bg-transparent w-32"
      />
      <div class="flex-1"></div>
      <UiButton size="sm" variant="ghost" @click="refresh">
        <RefreshCw :size="14" />
      </UiButton>
      <UiButton size="sm" variant="primary" @click="onNew">
        <Plus :size="14" /> 新建用例
      </UiButton>
    </div>

    <!-- Story 树 -->
    <div class="rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)] overflow-hidden">
      <div v-if="loading && list.length === 0" class="text-center py-6 text-sm text-[var(--color-text-muted)]">
        加载中…
      </div>
      <div v-else-if="storyGroups.length === 0" class="text-center py-6 text-sm text-[var(--color-text-muted)]">
        没有 Story（先去工作项里创建 Story）
      </div>
      <TestCaseTreeNode
        v-for="group in storyGroups"
        :key="group.story.id"
        :story="group.story"
        :cases="group.cases"
        :collapsed="collapsed.has(group.story.id)"
        @toggle="onToggle"
      />
    </div>

    <TestCaseDialog
      v-model="showDialog"
      :project-id="projectId"
      :editing-id="editingId"
      @saved="onSaved"
    />
  </div>
</template>
```

注意：`listWorkItems` 函数需 import `from '@/api/workItems'`，并支持 `{ type: 'story' }` 过滤参数。如果当前签名不支持，需要在 `api/workItems.ts` 的 `listWorkItems` 函数 query 参数加可选 `type` 字段。如有改动，本任务一并改。

- [ ] **Step 3: pnpm type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期: 0 errors（剩 TestCaseDetail/TestCaseDialog 是 Task 11 范围）。

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/components/test/TestCaseTreeNode.vue apps/admin/src/views/project/ProjectTestCases.vue apps/admin/src/api/workItems.ts
git commit -m "feat(admin): TestCaseTreeNode + ProjectTestCases 改 Story 树形渲染"
```

---

### Task 11: 改 TestCaseDetail + TestCaseDialog + WorkItemDialog defaultOriginTestCaseId

**Files:**
- Modify: `apps/admin/src/views/project/TestCaseDetail.vue`
- Modify: `apps/admin/src/components/test/TestCaseDialog.vue`
- Modify: `apps/admin/src/components/WorkItemDialog.vue`

- [ ] **Step 1: 改 TestCaseDetail.vue —— 删 run 历史/verify、加归属/评审/Bug 反向**

定位现有：
```bash
grep -nE "linkedStories|test_runs|TestRunDialog|verify|run.*history|fixed_to_verified" apps/admin/src/views/project/TestCaseDetail.vue
```

删除：
- `linkedStories` ref + load 函数 + 模板 section（改为单一 `story_id` 顶部显示）
- "Run 历史" 整段 section + 相关 ref/load
- "Bug verify 回跳" 按钮 + 逻辑
- 顶部 `TestRunDialog` import + 任何 `testRuns` api import

新增：
- 顶部加 imports：
  ```ts
  import { REVIEW_STATUS_META } from '@/api/workItems'
  import { submitReview, approveReview, listTestCaseBugs } from '@/api/testCases'
  import { WorkItemDialog } from '@/components'   // 已存在
  import type { WorkItem } from '@/api/workItems'
  ```
- `linkedBugs` ref + `loadLinkedBugs()` 函数：
  ```ts
  const linkedBugs = ref<WorkItem[]>([])
  async function loadLinkedBugs() {
    if (!tcId.value) return
    try {
      linkedBugs.value = await listTestCaseBugs(tcId.value)
    } catch { linkedBugs.value = [] }
  }
  ```
- 评审 handler：
  ```ts
  async function onSubmitReview() {
    if (!tc.value) return
    const r = await submitReview(tc.value.id)
    toast.success('已提交审核')
    tc.value.review_status = r.review_status
  }
  async function onApproveReview() {
    if (!tc.value) return
    try {
      const r = await approveReview(tc.value.id)
      toast.success('已审核通过')
      tc.value.review_status = r.review_status
    } catch {
      toast.error('审核失败（仅 owner/pm/po 可批准）')
    }
  }
  ```
- "在此用例上提 Bug" 状态：
  ```ts
  const showBugDialog = ref(false)
  function onCreateBug() {
    showBugDialog.value = true
  }
  function onBugSaved() {
    showBugDialog.value = false
    loadLinkedBugs()  // 刷新该用例 Bug 列表
  }
  ```
- 在 onMounted / 加载 TC 完成后调 `loadLinkedBugs()`

模板新增：

```vue
<!-- 归属 Story（紧贴顶部 TC key + title 之后） -->
<div class="flex items-center gap-2 text-sm text-[var(--color-text-muted)]">
  归属：
  <RouterLink
    v-if="story"
    :to="{ name: 'work-item-page', params: { id: story.id } }"
    class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
  >
    {{ story.key }}
  </RouterLink>
  <span v-if="story">{{ story.title }}</span>
</div>

<!-- 评审区段 -->
<section class="flex items-center gap-2 border-t border-[var(--color-border)] pt-3 mt-3">
  <h4 class="text-sm font-medium m-0">评审</h4>
  <span
    v-if="tc?.review_status"
    class="text-xs px-2 py-0.5 rounded"
    :class="REVIEW_STATUS_META[tc.review_status].color"
  >
    {{ REVIEW_STATUS_META[tc.review_status].label }}
  </span>
  <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>

  <div class="flex-1" />

  <UiButton
    v-if="tc?.review_status !== 'pending'"
    size="sm"
    variant="primary"
    @click="onSubmitReview"
  >
    {{ tc?.review_status === 'approved' ? '重新提交' : '提交审核' }}
  </UiButton>
  <UiButton
    v-if="tc?.review_status === 'pending'"
    size="sm"
    variant="primary"
    @click="onApproveReview"
  >
    标为已审
  </UiButton>
</section>

<!-- 该用例发现的 Bug -->
<section class="border-t border-[var(--color-border)] pt-3 mt-3">
  <div class="flex items-center gap-2 mb-2">
    <h4 class="text-sm font-medium m-0">该用例发现的 Bug ({{ linkedBugs.length }})</h4>
    <div class="flex-1" />
    <UiButton size="sm" variant="primary" @click="onCreateBug">
      + 在此用例上提 Bug
    </UiButton>
  </div>
  <ul v-if="linkedBugs.length > 0" class="list-none p-0 m-0 space-y-1">
    <li
      v-for="b in linkedBugs"
      :key="b.id"
      class="flex items-center gap-2 text-sm"
    >
      <RouterLink
        :to="{ name: 'work-item-page', params: { id: b.id } }"
        class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
      >
        {{ b.key }}
      </RouterLink>
      <span class="flex-1 truncate">{{ b.title }}</span>
      <span class="text-xs text-[var(--color-text-muted)]">{{ b.bug_status || '—' }}</span>
    </li>
  </ul>
  <div v-else class="text-sm text-[var(--color-text-faint)] py-2">尚无 Bug</div>
</section>

<!-- Bug 创建 dialog -->
<WorkItemDialog
  v-model="showBugDialog"
  :project-id="projectId"
  default-type="bug"
  :default-origin-test-case-id="tcId"
  @saved="onBugSaved"
/>
```

`story` 是另一个 ref，存当前 TC 归属的 Story（通过 `getWorkItem(tc.value.story_id)` 加载）。

- [ ] **Step 2: 改 TestCaseDialog.vue —— story_id 必填**

定位现有 dialog 表单。加 Story 选择字段：

```ts
// imports
import { listWorkItems, type WorkItem } from '@/api/workItems'

// 新 reactive
const stories = ref<WorkItem[]>([])
async function loadStories() {
  stories.value = await listWorkItems(props.projectId, { type: 'story' })
}
onMounted(loadStories)

// form 字段（form reactive 里加）
form.story_id = 0  // 0 表未选

// 编辑模式只读 + 改归属
const storyEditUnlocked = ref(false)

// validation
if (!form.story_id) errors.story_id = '请选择归属 Story'

// save：把 form.story_id 一并传给 createTestCase / updateTestCase
```

模板加：

```vue
<div>
  <label class="block text-xs text-[var(--color-text-muted)] mb-1">归属 Story *</label>
  <div class="flex gap-2 items-center">
    <UiSelect
      v-if="!isEdit || storyEditUnlocked"
      v-model.number="form.story_id"
      :options="stories.map((s) => ({ value: s.id, label: `${s.key} ${s.title}` }))"
      placeholder="选择 Story"
      class="flex-1"
    />
    <div v-else class="flex-1 text-sm">
      <RouterLink
        v-if="currentStory"
        :to="{ name: 'work-item-page', params: { id: currentStory.id } }"
        class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
      >
        {{ currentStory.key }}
      </RouterLink>
      {{ currentStory?.title }}
    </div>
    <UiButton
      v-if="isEdit && !storyEditUnlocked"
      size="sm"
      variant="ghost"
      @click="storyEditUnlocked = true"
    >改归属</UiButton>
  </div>
  <p v-if="errors.story_id" class="text-xs text-red-500 mt-1">{{ errors.story_id }}</p>
</div>
```

`currentStory` 是 computed：`computed(() => stories.value.find((s) => s.id === form.story_id))`。

- [ ] **Step 3: 改 WorkItemDialog.vue 加 defaultOriginTestCaseId props + 源自用例 section**

定位 defineProps：

```bash
grep -nE "defineProps|defaultType|defaultIterationId" apps/admin/src/components/WorkItemDialog.vue
```

在 props 中加：
```ts
  defaultOriginTestCaseId?: number | null
```

在 reset() / loadEdit() 处理：
```ts
// reset() 里加：
form.origin_test_case_id = props.defaultOriginTestCaseId ?? null

// loadEdit 后：
form.origin_test_case_id = loadedWi.value?.origin_test_case_id ?? null
```

(form reactive 里也要加 `origin_test_case_id: null as number | null`。)

save 函数把 `form.origin_test_case_id` 传给 createWorkItem / updateWorkItem。

新增"源自测试用例"显示 section（仅 type='bug' 且非空时显示）：

```vue
<section
  v-if="form.type === 'bug' && form.origin_test_case_id"
  class="border-t border-[var(--color-border)] pt-3 mt-3"
>
  <div class="flex items-center gap-2">
    <h4 class="text-sm font-medium m-0">源自测试用例</h4>
    <span v-if="originTcLoading" class="text-xs text-[var(--color-text-muted)]">加载中…</span>
    <RouterLink
      v-else-if="originTc"
      :to="{
        name: 'project-test-case-detail',
        params: { id: String(route.params.id), tcId: String(originTc.id) },
      }"
      class="text-sm font-mono px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
    >
      {{ originTc.key }}
    </RouterLink>
    <span v-if="originTc" class="text-sm">{{ originTc.title }}</span>
  </div>
</section>
```

`originTc` ref + watch on `form.origin_test_case_id`：
```ts
import { getTestCase, type TestCase } from '@/api/testCases'

const originTc = ref<TestCase | null>(null)
const originTcLoading = ref(false)

watch(() => form.origin_test_case_id, async (id) => {
  if (!id) { originTc.value = null; return }
  originTcLoading.value = true
  try {
    originTc.value = await getTestCase(id)
  } catch { originTc.value = null }
  finally { originTcLoading.value = false }
}, { immediate: true })
```

- [ ] **Step 4: pnpm type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期: 0 errors。

如果有错可能：
- `listWorkItems(projectId, { type: 'story' })` 签名不匹配 → 改 api/workItems.ts 让 listWorkItems 第二参数支持 `{ type?: WorkItemType }`
- `RouterLink` 未 import → Vue Router 全局组件，应该不用 import；如有报错按现有惯例 import
- `route.params.id` 类型问题 → 加 `String(route.params.id)`

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/views/project/TestCaseDetail.vue apps/admin/src/components/test/TestCaseDialog.vue apps/admin/src/components/WorkItemDialog.vue apps/admin/src/api/workItems.ts
git commit -m "feat(admin): TestCaseDetail 归属/评审/Bug反向 + TestCaseDialog story_id 必填 + WorkItemDialog defaultOriginTestCaseId"
```

前端 iter/5 至此完成。

---

## Phase F — 收尾

### Task 12: seed-demo.py 改造

**Files:**
- Modify: `scripts/seed-demo.py`

- [ ] **Step 1: 删 ensure_test_runs_and_bug 函数 + 主循环调用**

```bash
grep -nE "ensure_test_runs_and_bug|test_run" scripts/seed-demo.py
```

依次 Edit 删除：
- `def ensure_test_runs_and_bug(...)` 整个函数
- 主循环里 `ensure_test_runs_and_bug(...)` 调用
- 其他任何 test_run 相关 helper / DEMO_TEST_RUNS（如有）

- [ ] **Step 2: 改 ensure_test_case 接受 story_id**

定位：
```bash
grep -nE "def ensure_test_case|DEMO_TEST_CASES" scripts/seed-demo.py
```

`ensure_test_case` 函数签名加 `story_id`，POST body 加该字段：

```python
def ensure_test_case(token: str, project_id: int, project_key: str,
                     title: str, priority: str, module: str,
                     preconditions: str, steps: list[tuple[str, str]],
                     postconditions: str,
                     story_id: int) -> dict | None:
    """创建一条测试用例；同名已存在则跳过并返回 None。"""
    code, existing = http("GET", f"/projects/{project_id}/test-cases", token=token)
    if code == 200 and isinstance(existing, list):
        if any(tc.get("title") == title for tc in existing):
            print(f"  ⏩ test_case '{title}' 已存在,跳过")
            return None
    body = {
        "story_id": story_id,
        "title": title,
        "priority": priority,
        "module": module if module else None,
        "preconditions": preconditions if preconditions else None,
        "steps": [{"action": a, "expected": e} for a, e in steps],
        "postconditions": postconditions if postconditions else None,
    }
    code, resp = http("POST", f"/projects/{project_id}/test-cases", token=token, body=body)
    if code == 200:
        print(f"  ✓ test_case {resp.get('key')} 已创建")
        return resp
    print(f"  ⚠ test_case '{title}' 创建失败: {code} {resp}")
    return None
```

(如果原签名 `priority: Priority` 是 Pythonic enum，保持。如果是 str 字面量，保持 str。)

- [ ] **Step 3: 改主循环 — 每个 demo test_case 关联到某个 Story**

定位主循环里调 `ensure_test_case(...)` 的地方。修改 DEMO_TEST_CASES 数据 + 主循环逻辑：

DEMO_TEST_CASES 结构改为 `(title, priority, module, preconditions, steps[], postconditions, story_title_substring)`。最后字段是用来在主循环里查 Story id 用的字符串匹配。

例：
```python
DEMO_TEST_CASES: dict[str, list[tuple[str, str, str, str, list[tuple[str, str]], str, str]]] = {
    "FE": [
        ("用户中心改版-登录入口", "p1", "auth", "已注册账号 testuser",
         [("访问 /login", "看到登录表单"), ("输入正确账号密码", "进入工作台")],
         "退出登录", "用户中心"),  # ← 匹配 Story title 含 "用户中心"
        # ...
    ],
}
```

主循环里：
```python
        # iter/2 demo: 测试用例（iter/5 改造后须挂 story_id）
        stories_resp = http("GET", f"/projects/{pid}/work-items", token=admin_token,
                            query={"type": "story"})
        stories = stories_resp[1] if stories_resp[0] == 200 else []

        for tc_tuple in DEMO_TEST_CASES.get(key, []):
            title, priority, module, pre, steps, post, story_hint = tc_tuple
            target_story = next((s for s in stories if story_hint in s.get("title", "")), None)
            if not target_story:
                print(f"  ⚠ 跳过 test_case '{title}'：未找到匹配 '{story_hint}' 的 Story")
                continue
            ensure_test_case(admin_token, pid, key, title, priority, module,
                             pre, steps, post, target_story["id"])
```

- [ ] **Step 4: 给 demo Bug 挂 origin_test_case_id（演示反向查询）**

定位 demo Bug 工作项创建逻辑（如果在 seed_work_items 里）。改成：在创建几个 Bug 时，POST body 加 `origin_test_case_id` 指向已 seed 出的某个 test_case。

简化做法：在主循环 ensure_test_case 跑完后，把 case 返回的 id 存起来；后续创建 Bug 用：

```python
        # 给几个 Bug 挂上 origin_test_case_id
        bugs = http("GET", f"/projects/{pid}/work-items", token=admin_token,
                    query={"type": "bug"})
        if bugs[0] == 200 and len(bugs[1]) > 0 and len(seeded_tcs) > 0:
            for i, bug in enumerate(bugs[1][:3]):  # 最多挂 3 个
                tc = seeded_tcs[i % len(seeded_tcs)]
                http("PATCH", f"/work-items/{bug['id']}", token=admin_token,
                     body={"origin_test_case_id": tc["id"]})
                print(f"  ✓ Bug {bug['key']} 挂载 origin_test_case_id={tc['id']}")
```

(`seeded_tcs` 是循环里累积的 list，记录每个 ensure_test_case 返回的非 None 结果。)

- [ ] **Step 5: 语法验证**

```bash
python3 -m py_compile scripts/seed-demo.py && echo "syntax OK"
```

预期: `syntax OK`。

- [ ] **Step 6: 残留扫描**

```bash
grep -nE "test_run|ensure_test_runs" scripts/seed-demo.py || echo "✅ 无 test_run 残留"
```

- [ ] **Step 7: Commit**

```bash
git add scripts/seed-demo.py
git commit -m "chore(seed): 删 ensure_test_runs_and_bug + ensure_test_case 挂 story_id + demo Bug 挂 origin_test_case_id"
```

---

### Task 13: 完整验收（13 条手测路径）

**Files:** 无代码改动，纯验证。

- [ ] **Step 1: 启动栈 + 刷 schema**

```bash
./scripts/start-services.sh status 2>&1 | tail -5
```

如 backend DOWN：
```bash
./scripts/start-services.sh start --no-db --no-admin 2>&1 | tail -10
sleep 4
```

如 backend UP 但还跑老代码（iter/4 状态），需 restart：
```bash
./scripts/start-services.sh stop 2>&1 | tail -5
./scripts/start-services.sh start --no-db --no-admin 2>&1 | tail -10
```

- [ ] **Step 2: 取 token + project id**

```bash
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | python3 -c "import sys,json;print(json.load(sys.stdin)['token'])")
PROJ_ID=$(curl -s http://localhost:18090/api/projects -H "authorization: Bearer $TOKEN" | python3 -c "import sys,json;d=json.load(sys.stdin);print(d[0]['id'] if d else 0)")
echo "TOKEN=${TOKEN:0:20}... PROJ_ID=$PROJ_ID"
```

- [ ] **Step 3: 验收 13 条路径**

逐条 ✓：

(1) ✅ `\dt` 无 `test_runs` / `test_case_story_links`
```bash
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\dt" | grep -E "test_run|test_case_story_link"
# 预期: 无输出
```

(2) ✅ `\d test_cases` 含 `story_id NOT NULL` + `review_status varchar(16)`
```bash
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d test_cases" | grep -E "story_id|review_status"
```

(3) ✅ `\d work_items` 含 `origin_test_case_id bigint`
```bash
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d work_items" | grep origin_test_case_id
```

(4) ✅ 后端 `cargo check` 0 errors / 0 worksy-backend warnings
```bash
cd backend && cargo check 2>&1 | tail -5
```

(5) ✅ 前端 `pnpm type-check` 0 errors
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -5
```

(6) ✅ 删除路由 404
```bash
curl -s -o /dev/null -w "/projects/$PROJ_ID/test-runs: %{http_code}\n" "http://localhost:18090/api/projects/$PROJ_ID/test-runs" -H "authorization: Bearer $TOKEN"
# 预期: 404
```

(7) ✅ POST test-cases 不带 story_id → 400
```bash
curl -s -X POST "http://localhost:18090/api/projects/$PROJ_ID/test-cases" \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"title":"test no story","priority":"p2","steps":[]}' \
  -o /tmp/resp.json -w "%{http_code}\n"
cat /tmp/resp.json
# 预期: 400 + error message about story_id
```

(8) ✅ POST test-cases story_id 指向 Task → 400
```bash
# 先取一个 Task 类型的工作项 id
TASK_ID=$(curl -s "http://localhost:18090/api/projects/$PROJ_ID/work-items?type=task" -H "authorization: Bearer $TOKEN" | python3 -c "import sys,json;d=json.load(sys.stdin);print(d[0]['id'] if d else 0)")
curl -s -X POST "http://localhost:18090/api/projects/$PROJ_ID/test-cases" \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d "{\"story_id\":$TASK_ID,\"title\":\"bad story\",\"priority\":\"p2\",\"steps\":[]}" \
  -o /tmp/resp.json -w "%{http_code}\n"
cat /tmp/resp.json
# 预期: 400 + error about type='story'
```

(9) ✅ 评审 4 步流转
```bash
# 取一个用例 id
TC_ID=$(curl -s "http://localhost:18090/api/projects/$PROJ_ID/test-cases" -H "authorization: Bearer $TOKEN" | python3 -c "import sys,json;d=json.load(sys.stdin);print(d[0]['id'] if d else 0)")

# submit
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/submit" -H "authorization: Bearer $TOKEN"
# 预期: {"review_status":"pending"}

# approve
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/approve" -H "authorization: Bearer $TOKEN"
# 预期: {"review_status":"approved"}

# resubmit
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/submit" -H "authorization: Bearer $TOKEN"
# 预期: {"review_status":"pending"}
```

(10) ✅ 非法迁移 409
```bash
# 已 pending 再 submit （NULL/approved → pending OK，但 pending → pending 非法）
# 实际状态机：当前 pending，再 submit 走 NULL/approved → pending 规则，from=pending 不在允许集，应 409
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/submit" -H "authorization: Bearer $TOKEN" -w "%{http_code}\n"
# 预期: 409 + "当前状态不允许此操作"
```

(11) ✅ 非 OWNER/PM/PO 调 approve → 403
```bash
BOB_TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' -d '{"account":"bob","password":"bobpwd"}' | python3 -c "import sys,json;print(json.load(sys.stdin).get('token',''))")
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/approve" -H "authorization: Bearer $BOB_TOKEN" -w "%{http_code}\n"
# 预期: 403
```

(12) ✅ 创建 Bug 带 origin_test_case_id + GET /test-cases/:id/bugs 反向查询
```bash
# 先把用例 review status 恢复到 approved
curl -s -X POST "http://localhost:18090/api/test-cases/$TC_ID/review/approve" -H "authorization: Bearer $TOKEN" > /dev/null

# 创建 Bug
BUG_RESP=$(curl -s -X POST "http://localhost:18090/api/projects/$PROJ_ID/work-items" \
  -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d "{\"type\":\"bug\",\"title\":\"测试用例反向 Bug 验证\",\"origin_test_case_id\":$TC_ID}")
echo "BUG: $BUG_RESP" | head -c 200; echo
BUG_ID=$(echo "$BUG_RESP" | python3 -c "import sys,json;print(json.load(sys.stdin)['id'])")
echo "BUG_ID=$BUG_ID"

# 反向查询
curl -s "http://localhost:18090/api/test-cases/$TC_ID/bugs" -H "authorization: Bearer $TOKEN" | python3 -c "
import sys, json
d = json.load(sys.stdin)
print(f'反向查询到 {len(d)} 个 Bug')
for b in d: print(f'  - {b[\"key\"]} {b[\"title\"]}')"
# 预期: 至少 1 个 Bug，包含刚才创建的
```

(13) ✅ seed-demo.py 跑通 + 无 test_run 字眼
```bash
python3 scripts/seed-demo.py --api http://localhost:18090 2>&1 | tail -10
python3 scripts/seed-demo.py --api http://localhost:18090 2>&1 | grep -i "test_run" || echo "✅ 无 test_run 残留"
```

- [ ] **Step 4: 浏览器手测（如可达）**

打开 `http://localhost:5273`：
- 进项目 → 测试用例 Tab → 看到 Story 树形 + 用例子节点
- 折叠/展开节点 → 刷新页面 → 状态保持
- 点 Story key → 跳工作项详情
- 点用例 → 进用例详情
- 详情页：评审区段 + 该用例发现的 Bug 列表
- 点 [+ 在此用例上提 Bug] → WorkItemDialog 弹出，type=bug 预填
- 保存 → 详情页 Bug 列表刷新

- [ ] **Step 5: 清理测试 Bug（保持 demo 数据干净）**

```bash
curl -s -X DELETE "http://localhost:18090/api/work-items/$BUG_ID" -H "authorization: Bearer $TOKEN" -w "%{http_code}\n"
```

- [ ] **Step 6: 无 commit**（纯验证）

---

## Self-Review 结果

**1. Spec 覆盖检查**

| Spec 节 | 实现位置 |
|---|---|
| §0-§1 背景 + 15 决策 | 全 plan 实现 |
| §2.1 减法清单 | Task 2 (entity) + Task 3 (handler/audit/main.rs/notify) + Task 4 (attachments) + Task 7 (前端 view/dialog/api/router/Tab) + Task 8 (WorkItemDialog/BugTransitionDialog) + Task 9 (api/testCases 删 link) |
| §2.2 加法 review_status + story_id + origin_test_case_id | Task 5 (entity test_case) + Task 6 (review handler / WorkItem entity / WorkItemView / GET bugs) |
| §2.3 UI 重塑 | Task 10 (TestCaseTreeNode + ProjectTestCases) + Task 11 (TestCaseDetail / TestCaseDialog / WorkItemDialog) |
| §3 bootstrap P9 | Task 1 |
| §4.1 删除 endpoint | Task 3 (main.rs 删路由) |
| §4.2 新增 endpoint | Task 6 |
| §4.3 attachments 收窄 | Task 4 + Task 9 (前端类型) |
| §4.4 test_cases CRUD 增强 | Task 5 |
| §4.5 work_items 接受 origin_test_case_id | Task 6 |
| §5 前端 UI 补充细节 | Task 10 + Task 11 |
| §6 权限 | Task 6 (review handler 内 ensure_role_in OWNER/PM/PO) |
| §7 风险 | Task 1/2/4/11 等各 step 注释处理 |
| §8 测试要点 | Task 13 |
| §9 实施工作流 | Phase 顺序 1→2→...→13 |
| §11 验收清单 | Task 13 |

**2. Placeholder 扫描**

- 无 TBD / TODO / "implement later" / "handle edge cases" 类描述
- 所有代码块完整
- "如果 docker 不可用则跳过 DB 验证" 是条件分支，不是 placeholder
- "如果 grep 无输出，跳过" 是条件分支

**3. 类型一致性**

- `ReviewStatus` 前后端字符串一致（'pending' | 'approved'），前端复用 iter/4 在 workItems.ts 的定义，testCases.ts 通过 `import type { ReviewStatus } from './workItems'` 引入
- `REVIEW_PENDING / REVIEW_APPROVED` Rust 常量 + 前端字面量类型同值
- audit `ACTION_TEST_CASE_REVIEW_SUBMIT` / `_APPROVE` 常量名前后一致
- endpoint 路径 `/test-cases/:id/review/{submit,approve}` 和 `/test-cases/:id/bugs` 在 Task 6 main.rs 注册和前端 api 调用一致
- `review_can_transition` 3 条迁移与 spec §2.2 完全一致
- `origin_test_case_id: Option<i64>` (Rust) ↔ `origin_test_case_id: number | null` (TS) 一致
- `story_id: i64` (Rust NOT NULL) ↔ `story_id: number` (TS 必填) 一致

**4. 命名冲突检查**

- `TestCaseTreeNode` ≠ `DocsTreeNode`（独立组件）
- `submitReview / approveReview` 前端函数名与 iter/4 workItems.ts 重名 — 但分别在 testCases.ts 和 workItems.ts 各自 export，前端调用方按文件路径明确，无冲突
- `REVIEW_STATUS_META` 前端只在 workItems.ts 定义，testCases.ts import — 单一来源

无修正项。

---

**计划完成，13 个 Task / ~90 个 step，已保存到 `docs/superpowers/plans/2026-05-29-iter5-test-cleanup.md`。**

两种执行模式可选：

**1. Subagent-Driven（推荐）** — 每个 Task 派 fresh subagent，Task 间走 spec compliance + code quality 双关 review，主上下文不被实现细节淹没（对齐 iter/4 成功节奏）。

**2. Inline Execution** — 当前 session 内连续执行，按 checkpoint 暂停 review。

iter/5 工作量介于 iter/4 (12 task) 和 iter/2 (21 task) 之间。删除 + 加列 + UI 重塑混合，subagent-driven 适合。

哪种？🤖 / 🖋️
