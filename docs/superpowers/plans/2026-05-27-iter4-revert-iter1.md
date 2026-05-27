# iter/4 实施计划 — 撤回 iter/1 主体 + 加 review_status + 收编 iter/3 bug fix

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 iter/1 引入的"产品文档子系统"（独立需求实体 + Wiki + 5 态评审）整体撤回，让 Story 工作项的现有 RichEditor 描述区直接承载需求文档；同时给 work_items 加 `review_status` 列实现极简 2 态评审；顺路把 iter/3 上 5 个与 drawings 无关的真 bug fix 一并合到 dev。

**Architecture:** 减法为主，加法只一根列。schema 通过 bootstrap P8 块 idempotent DROP/ALTER；后端撤 2 个 handler、5 个 entity、若干 audit/notify 常量；前端撤 3 个 view、2 个 api、1 个 dialog、4 条路由、2 个 Tab；review_status 走独立列 + 2 个 endpoint + WorkItemDialog 内 UI 区段。iter/3 5 个 bug fix 走 git cherry-pick。

**Tech Stack:** Rust + Axum 0.7 + SeaORM 0.12 + PostgreSQL 16; Vue 3 + Vite + Tailwind v4 + Reka-UI。

**关于"测试":** Worksy 无自动化测试套件，验证靠 `cargo check`、`pnpm type-check`、`curl + psql` 手测、UI 手测路径 — 对齐 iter/1+2+3 节奏。

**对应 spec:** `docs/superpowers/specs/2026-05-27-iter4-revert-iter1-design.md`

**总览:** 12 个 Task，分 5 个 Phase。预计 80+ steps。
- Phase A 收编 iter/3 bug fix（1 Task）
- Phase B 撤回 iter/1 后端（4 Task）
- Phase C 撤回 iter/1 前端（3 Task）
- Phase D 加 review_status（2 Task）
- Phase E 收尾（2 Task）

---

## Phase A — 收编 iter/3 bug fix

### Task 1: cherry-pick iter/3 上 5 个 bug fix commits

**Files:** 通过 git cherry-pick 引入（不直接 Write/Edit）

5 个 fix commits（按提交时间顺序）：

| Commit | 主题 |
|---|---|
| `cc46db8` | chore(backend): ALL_BUG_STATUSES / is_valid_bug_status dead_code allow |
| `186d3ec` | fix(admin): UiSelect 兼容空值 placeholder option |
| `1f13458` | fix(admin): vite dev 加 Cache-Control: no-store |
| `b224a61` | fix(admin): RichEditor 改同步 import |
| `957570e` | fix(admin): router 全部改同步 import |

- [ ] **Step 1: 确认当前在 iter/4 + 检查 iter/3 commits 仍可访问**

```bash
git branch --show-current
# 预期: iter/4
git log --oneline iter/3 -10 | grep -E "cc46db8|186d3ec|1f13458|b224a61|957570e"
# 预期: 5 个 commit 都显示
```

- [ ] **Step 2: 依次 cherry-pick 5 个 commits**

```bash
git cherry-pick cc46db8 186d3ec 1f13458 b224a61 957570e
```

如果某条出现冲突（最可能是 router/index.ts 跟 RichEditor 改动有干涉）：

```bash
# 看冲突文件
git status
# 手解冲突后
git add <conflict-file>
git cherry-pick --continue
```

- [ ] **Step 3: 验证 5 个 commit 都进了 iter/4**

```bash
git log --oneline -8 | head -8
# 应看到 5 个 fix commit + spec commit + iter/2 merge commit
```

- [ ] **Step 4: 编译验证**

```bash
cd backend && cargo check 2>&1 | tail -3
cd ../apps/admin && pnpm type-check 2>&1 | tail -3
```

预期: 后端 / 前端都 0 errors。

- [ ] **Step 5: 不单独 commit**（cherry-pick 本身就保留了原 5 个 commit）

---

## Phase B — 撤回 iter/1 后端

### Task 2: bootstrap P8（DROP 5 表 + DROP 列 + ADD review_status）

**Files:**
- Modify: `backend/src/bootstrap.rs`（在 `apply_migrations` 末尾追加 P8 块）

- [ ] **Step 1: 追加 P8 块**

打开 `backend/src/bootstrap.rs`，在已有所有 P0-P7（如果 P7 已经在 iter/3 上但 iter/3 没合 dev，那 dev 上只到 P6；iter/4 base from dev，所以 dev 上最大是 P6）的之后追加：

```rust
        // ============ P8 iter/4 撤回 iter/1 + 加 review_status ============
        // 注意 FK 顺序：先删子表（reviews/revisions/links），再删主表（requirements）
        "DROP TABLE IF EXISTS requirement_story_links",
        "DROP TABLE IF EXISTS requirement_reviews",
        "DROP TABLE IF EXISTS requirement_revisions",
        "DROP TABLE IF EXISTS requirements",
        "DROP TABLE IF EXISTS wiki_pages",

        // 删 projects.next_requirement_seq 列
        "ALTER TABLE projects DROP COLUMN IF EXISTS next_requirement_seq",

        // work_items 加 review_status（pending / approved，NULL=未提交评审）
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",
```

- [ ] **Step 2: cargo check（暂时还有大量 unused，因为 entity / handler 还没删，但语法 OK）**

```bash
cd backend && cargo check 2>&1 | tail -3
```

预期: 0 errors。可能有 warning 关于 `requirement` / `wiki_page` entity 还在但表已删（运行时才报错），但 cargo check 编译期看不到。

- [ ] **Step 3: 启动验证（如 docker 可用）**

```bash
docker compose up -d 2>/dev/null && sleep 2 || echo "docker 不可用，跳过 PG 验证"
pkill -f "worksy-backend" 2>/dev/null || true; sleep 1
(cd backend && cargo run > /tmp/worksy-bg.log 2>&1 &)
sleep 6
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\dt" 2>/dev/null | grep -E "requirement|wiki"
# 预期: 上面 grep 应该无输出（5 张表都删了）
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d projects" 2>/dev/null | grep next_requirement_seq
# 预期: 无输出
PGPASSWORD=worksy psql -h localhost -p 5434 -U worksy -d worksy -c "\d work_items" 2>/dev/null | grep review_status
# 预期: 显示 review_status | character varying(16) | | |
pkill -f "worksy-backend" 2>/dev/null || true
```

如果 docker 不可用，跳过 Step 3，仅依靠 cargo check 静态验证。

- [ ] **Step 4: Commit**

```bash
git add backend/src/bootstrap.rs
git commit -m "feat(backend): P8 撤回 iter/1 schema + 加 work_items.review_status"
```

注意: 此时 entity 和 handler 引用还在，如果启动 backend 会 panic（DB 里没有 requirements 表但 entity 还想 select）。**所以 backend 这时候是不能跑的**。这是中间态，下面 Task 3-5 把代码侧的引用全删了之后才能启动。

---

### Task 3: 删 5 个 entity 文件 + entity/mod.rs + entity/project.rs 字段

**Files:**
- Delete: `backend/src/entity/requirement.rs`
- Delete: `backend/src/entity/requirement_review.rs`
- Delete: `backend/src/entity/requirement_revision.rs`
- Delete: `backend/src/entity/requirement_story_link.rs`
- Delete: `backend/src/entity/wiki_page.rs`
- Modify: `backend/src/entity/mod.rs`（去掉 5 个 `pub mod`）
- Modify: `backend/src/entity/project.rs`（删除 `next_requirement_seq` 字段）

- [ ] **Step 1: 删 5 个文件**

```bash
rm backend/src/entity/requirement.rs
rm backend/src/entity/requirement_review.rs
rm backend/src/entity/requirement_revision.rs
rm backend/src/entity/requirement_story_link.rs
rm backend/src/entity/wiki_page.rs
```

- [ ] **Step 2: 改 entity/mod.rs**

```bash
grep -n "pub mod requirement\|pub mod wiki_page" backend/src/entity/mod.rs
```

应该有 5 行：
- `pub mod requirement;`
- `pub mod requirement_review;`
- `pub mod requirement_revision;`
- `pub mod requirement_story_link;`
- `pub mod wiki_page;`

用 Edit 工具删除这 5 行。

- [ ] **Step 3: 改 entity/project.rs**

```bash
grep -n "next_requirement_seq" backend/src/entity/project.rs
```

找到字段定义那行（应该是 `pub next_requirement_seq: i64,`），用 Edit 删掉。如果字段上面有注释也一并删（看上下文）。

- [ ] **Step 4: cargo check（此时还会有大量 errors，因为 handler 还引用了 entity）**

```bash
cd backend && cargo check 2>&1 | tail -20
```

预期: 报错说 `handlers::requirements` 等模块找不到 entity::requirement 之类。这是中间态，下一个 Task 删 handler 之后会消失。**不要在此 commit 之前等待 cargo check 全过。** 直接 commit 中间态。

- [ ] **Step 5: Commit**

```bash
git add backend/src/entity/
git commit -m "feat(backend): 删 iter/1 entity 5 件 + project 字段 + mod.rs 声明"
```

---

### Task 4: 删 handlers/requirements.rs + handlers/wiki.rs + main.rs 路由 + audit/notify 常量

**Files:**
- Delete: `backend/src/handlers/requirements.rs`
- Delete: `backend/src/handlers/wiki.rs`
- Modify: `backend/src/handlers/mod.rs`（去掉 `pub mod requirements;` + `pub mod wiki;`）
- Modify: `backend/src/main.rs`（去掉所有相关路由注册）
- Modify: `backend/src/services/audit.rs`（去掉 `ACTION_REQUIREMENT_*` / `TARGET_REQUIREMENT` / `ACTION_WIKI_*` / `TARGET_WIKI_PAGE` 常量）
- Modify: `backend/src/entity/notification.rs`（去掉 `KIND_REQUIREMENT_TRANSITION` 常量）

- [ ] **Step 1: 删 2 个 handler 文件**

```bash
rm backend/src/handlers/requirements.rs
rm backend/src/handlers/wiki.rs
```

- [ ] **Step 2: 改 handlers/mod.rs**

```bash
grep -n "pub mod requirements\|pub mod wiki" backend/src/handlers/mod.rs
```

用 Edit 删除 `pub mod requirements;` 和 `pub mod wiki;` 这两行。

- [ ] **Step 3: 改 main.rs 删路由注册**

```bash
grep -nE "requirements::|wiki::" backend/src/main.rs
```

应该有以下路由（按 iter/1 实施时落地的位置）：
- `/projects/:id/requirements`（list / create）
- `/requirements/:id`（get / patch / delete）
- `/requirements/:id/submit` / `/approve` / `/reject` / `/archive` / `/reopen`
- `/requirements/:id/reviews`
- `/requirements/:id/links` / `/requirements/:req_id/links/:wi_id`
- `/work-items/:id/requirements`
- `/projects/:id/wiki/pages`
- `/projects/:id/wiki/pages/:slug`

用 Edit 把这些 `.route(...)` 调用整体删除。注意保留前后的路由链调用。

- [ ] **Step 4: 改 services/audit.rs 删常量**

```bash
grep -nE "ACTION_REQUIREMENT_|TARGET_REQUIREMENT|ACTION_WIKI_|TARGET_WIKI_PAGE" backend/src/services/audit.rs
```

用 Edit 删除以下行：
- `pub const ACTION_REQUIREMENT_CREATE: &str = ...`
- `pub const ACTION_REQUIREMENT_UPDATE: ...`
- `pub const ACTION_REQUIREMENT_DELETE: ...`
- `pub const ACTION_REQUIREMENT_TRANSITION: ...`
- `pub const ACTION_REQUIREMENT_LINK: ...`
- `pub const ACTION_REQUIREMENT_UNLINK: ...`
- `pub const TARGET_REQUIREMENT: &str = "requirement";`
- `pub const ACTION_WIKI_UPDATE: ...`
- `pub const TARGET_WIKI_PAGE: ...`

（具体常量名以 iter/1 落地时为准；用 grep 找。）

- [ ] **Step 5: 改 entity/notification.rs 删常量**

```bash
grep -n "KIND_REQUIREMENT_" backend/src/entity/notification.rs
```

用 Edit 删 `pub const KIND_REQUIREMENT_TRANSITION: &str = ...;` 这行。

- [ ] **Step 6: cargo check（这时应该接近 0 errors，剩 attachments.rs 的 requirement / wiki_page 分支还引用 entity）**

```bash
cd backend && cargo check 2>&1 | tail -10
```

预期: 仅 `handlers/attachments.rs` 报错说 `use crate::entity::requirement` / `wiki_page` 找不到（Task 5 会修）。其它干净。

- [ ] **Step 7: Commit**

```bash
git add backend/src/handlers/ backend/src/main.rs backend/src/services/audit.rs backend/src/entity/notification.rs
git commit -m "feat(backend): 删 handlers/requirements + handlers/wiki + 路由 + audit/notify 常量"
```

---

### Task 5: attachments.rs 删 requirement / wiki_page 两条 target_type 分支

**Files:**
- Modify: `backend/src/handlers/attachments.rs`（删 2 处 import + 4 处 match arm/role 分支）

- [ ] **Step 1: 定位**

```bash
grep -nE "TARGET_REQUIREMENT|TARGET_WIKI_PAGE|requirement::|wiki_page::" backend/src/handlers/attachments.rs
```

应该看到：
- 顶部 `use crate::entity::{requirement, wiki_page}` 之类的 import
- `resolve_project_id()` 函数里 2 个 match arm（TARGET_REQUIREMENT / TARGET_WIKI_PAGE）
- 可能 `ensure_can_read()` 里也有 2 处
- `upload_attachment` 里 role gate 的 match arm 2 处

- [ ] **Step 2: 用 Edit 删除**

- 删 import `use crate::entity::{requirement, wiki_page}` 那一行（如果是合并 import，去掉这两项）
- 在 resolve_project_id 里删 `TARGET_REQUIREMENT => { ... }` 和 `TARGET_WIKI_PAGE => { ... }` 两个 arm
- 在 ensure_can_read（如果存在分支结构）同样删
- 在 upload role gate 里删

注意保留 work_item / document / test_case / test_run 4 个 arm。

- [ ] **Step 3: 同步删 entity/attachment.rs 里 TARGET_REQUIREMENT / TARGET_WIKI_PAGE 常量**

```bash
grep -n "TARGET_REQUIREMENT\|TARGET_WIKI_PAGE" backend/src/entity/attachment.rs
```

用 Edit 删常量定义 + 从 `is_valid_target_type` 的 ALL_TARGETS 列表里删除。

- [ ] **Step 4: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -5
```

预期: 0 errors。

- [ ] **Step 5: Commit**

```bash
git add backend/src/handlers/attachments.rs backend/src/entity/attachment.rs
git commit -m "feat(backend): attachments target_type 缩窄到 4 种(删 requirement/wiki_page)"
```

---

## Phase C — 撤回 iter/1 前端

### Task 6: 删前端 view + api + dialog + router + ProjectLayout Tab

**Files:**
- Delete: `apps/admin/src/views/project/ProjectRequirements.vue`
- Delete: `apps/admin/src/views/project/RequirementDetail.vue`
- Delete: `apps/admin/src/views/project/ProjectWiki.vue`
- Delete: `apps/admin/src/api/requirements.ts`
- Delete: `apps/admin/src/api/wiki.ts`
- Delete: `apps/admin/src/components/RequirementDialog.vue`
- Modify: `apps/admin/src/router/index.ts`（删 4 条路由 + 7 个 import 行）
- Modify: `apps/admin/src/views/project/ProjectLayout.vue`（删 2 个 Tab 项 + 2 个 TAB_ALIAS 项）

- [ ] **Step 1: 删文件**

```bash
rm apps/admin/src/views/project/ProjectRequirements.vue
rm apps/admin/src/views/project/RequirementDetail.vue
rm apps/admin/src/views/project/ProjectWiki.vue
rm apps/admin/src/api/requirements.ts
rm apps/admin/src/api/wiki.ts
rm apps/admin/src/components/RequirementDialog.vue
```

- [ ] **Step 2: 改 router/index.ts**

```bash
grep -nE "ProjectRequirements|RequirementDetail|ProjectWiki|project-requirements|project-wiki|project-requirement-detail|project-wiki-page" apps/admin/src/router/index.ts
```

应该看到（iter/3 已经把所有路由改成 sync import 模式）：
- 顶部 3 个 import（ProjectRequirements / RequirementDetail / ProjectWiki）
- 4 条路由定义（`project-requirements` / `project-requirement-detail` / `project-wiki` redirect / `project-wiki-page`）

用 Edit 删除这些。

- [ ] **Step 3: 改 ProjectLayout.vue**

```bash
grep -nE "project-requirements|project-wiki|产品需求|产品 Wiki" apps/admin/src/views/project/ProjectLayout.vue
```

找到 tabs 数组里：
- `{ value: 'project-requirements', label: '产品需求' }`
- `{ value: 'project-wiki', label: '产品 Wiki' }`（或 wiki-page）

用 Edit 删除。

TAB_ALIAS 里也有：
- `'project-requirement-detail': 'project-requirements'`
- `'project-wiki-page': 'project-wiki'`

用 Edit 删除。

- [ ] **Step 4: type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```

预期: 0 errors（除非 WorkItemDialog 仍 import requirements 模块 — Task 7 处理）。如果有报错说 `Cannot find module '@/api/requirements'`，那是 WorkItemDialog 还引用了，先记下来 Task 7 修。

- [ ] **Step 5: Commit**

```bash
git add -u apps/admin/src/views/project/ apps/admin/src/api/ apps/admin/src/components/ apps/admin/src/router/index.ts apps/admin/src/views/project/ProjectLayout.vue
git commit -m "feat(admin): 删 iter/1 前端(3 view + 2 api + 1 dialog + 路由 + Tab)"
```

---

### Task 7: WorkItemDialog 删 linkedRequirements 反向区段

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`

- [ ] **Step 1: 定位**

```bash
grep -nE "linkedRequirements|listWorkItemRequirements|REQUIREMENT_STATUS_META|LinkedRequirement" apps/admin/src/components/WorkItemDialog.vue
```

应该看到：
- 顶部 `import { listWorkItemRequirements, REQUIREMENT_STATUS_META, type LinkedRequirement } from '@/api/requirements'`
- `const linkedRequirements = ref<LinkedRequirement[]>([])`
- `async function loadLinkedRequirements() { ... }`
- 在 loadEdit / loadAll 函数里调用 `await loadLinkedRequirements()`
- 模板里有"被这些需求关联"section（找关键字"被这些需求"或"requirements" section）

- [ ] **Step 2: 用 Edit 逐处删除**

按 grep 命中的顺序删除：
1. 顶部 import 那一行
2. `const linkedRequirements = ref...` 那一行
3. 整个 `async function loadLinkedRequirements()` 函数
4. 主 load 流程里调用 `loadLinkedRequirements()` 那行
5. 模板里"被这些需求关联"section（整段 `<section v-if="form.type === 'story' && linkedRequirements.length"> ... </section>`）

- [ ] **Step 3: type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -5
```

预期: 0 errors。

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/components/WorkItemDialog.vue
git commit -m "feat(admin): WorkItemDialog 删 linkedRequirements 反向区段"
```

---

### Task 8: seed-demo.py 删 DEMO_REQUIREMENTS / DEMO_WIKI_VISION + 函数 + 调用

**Files:**
- Modify: `scripts/seed-demo.py`

- [ ] **Step 1: 定位**

```bash
grep -nE "DEMO_REQUIREMENTS|DEMO_WIKI|ensure_requirement|ensure_wiki" scripts/seed-demo.py
```

应该看到：
- `DEMO_REQUIREMENTS = { ... }` 常量定义
- `DEMO_WIKI_VISION = { ... }` 常量定义
- `def ensure_requirement(...)` 函数
- `def ensure_wiki_vision(...)` 函数
- 主循环里 `for tup in DEMO_REQUIREMENTS.get(...)` 和 `ensure_wiki_vision(...)` 调用

- [ ] **Step 2: 用 Edit 删除**

按命中位置删除：
1. `DEMO_REQUIREMENTS = {...}` 整块（可能跨几十行）
2. `DEMO_WIKI_VISION = {...}` 整块
3. `def ensure_requirement(...)` 整个函数
4. `def ensure_wiki_vision(...)` 整个函数
5. 主循环里调用这些函数的两段代码

- [ ] **Step 3: 语法验证**

```bash
python3 -m py_compile scripts/seed-demo.py && echo "syntax OK"
```

预期: syntax OK。

- [ ] **Step 4: Commit**

```bash
git add scripts/seed-demo.py
git commit -m "feat(seed): 删 iter/1 demo 需求 + Wiki 数据 + 相关函数"
```

---

## Phase D — 加 review_status

### Task 9: work_item entity 加 review_status 字段 + 常量 + 函数

**Files:**
- Modify: `backend/src/entity/work_item.rs`

- [ ] **Step 1: 加字段**

在 Model struct 里找到 `bug_status: Option<String>,` 这一行（iter/2 加的），在它之后插入：

```rust
    /// 评审状态（iter/4）。`pending` / `approved` / NULL=未提交。
    pub review_status: Option<String>,
```

- [ ] **Step 2: 加常量 + 函数**

在文件末尾（既有 Bug 状态机常量之后）追加：

```rust
// ============ 评审状态(iter/4) ============
pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_APPROVED: &str = "approved";
pub const ALL_REVIEW_STATUSES: &[&str] = &[REVIEW_PENDING, REVIEW_APPROVED];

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
        (None | Some(REVIEW_APPROVED), REVIEW_PENDING)  // submit / resubmit
            | (Some(REVIEW_PENDING), REVIEW_APPROVED)   // approve
    )
}
```

- [ ] **Step 3: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -3
```

预期: 0 errors。有 unused warning(常量和函数未用,Task 10 会用)。

- [ ] **Step 4: Commit**

```bash
git add backend/src/entity/work_item.rs
git commit -m "feat(backend): work_item 加 review_status 字段 + 2 态常量 + transition"
```

---

### Task 10: review_status endpoint + audit + WorkItemDialog UI

**Files:**
- Create: `backend/src/handlers/work_items_review.rs`（独立小文件避免污染 work_items.rs）
- Modify: `backend/src/handlers/mod.rs`（加 `pub mod work_items_review;`）
- Modify: `backend/src/main.rs`（注册 2 路由）
- Modify: `backend/src/services/audit.rs`（加 2 个 action 常量）
- Modify: `apps/admin/src/api/workItems.ts`（加 review_status 类型 + 2 个 API 函数）
- Modify: `apps/admin/src/components/WorkItemDialog.vue`（Story 类型加评审区段）

- [ ] **Step 1: 加 audit 常量**

打开 `backend/src/services/audit.rs`，在 ACTION_BUG_TRANSITION 附近追加：

```rust
pub const ACTION_WORKITEM_REVIEW_SUBMIT: &str = "work_item.review.submit";
pub const ACTION_WORKITEM_REVIEW_APPROVE: &str = "work_item.review.approve";
```

- [ ] **Step 2: 创建 handlers/work_items_review.rs**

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
        project_member::{ROLE_OWNER, ROLE_PM},
        work_item::{self, review_can_transition, REVIEW_APPROVED, REVIEW_PENDING, TYPE_STORY},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

pub async fn submit_review(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(wi_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("工作项"))?;
    if row.deleted_at.is_some() { return Err(ApiError::NotFound("工作项")); }
    if row.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("仅 Story 类型支持评审".into()));
    }
    ensure_member(&state.db, row.project_id, &user).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_PENDING) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_org = row.org_id;
    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: work_item::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_PENDING.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(&state.db, AuditEntry {
        org_id: row_org, actor_id: user.id,
        action: audit::ACTION_WORKITEM_REVIEW_SUBMIT,
        target_type: audit::TARGET_WORK_ITEM,
        target_id: wi_id,
        project_id: Some(row_pid),
        summary: format!("提交 Story {} 评审", row_key),
        before: Some(json!({"review_status": from_str})),
        after: Some(json!({"review_status": REVIEW_PENDING})),
    }).await;

    Ok(Json(json!({"review_status": REVIEW_PENDING})))
}

pub async fn approve_review(
    State(state): State<AppState>,
    Path(wi_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let row = work_item::Entity::find_by_id(wi_id).one(&state.db).await?
        .ok_or(ApiError::NotFound("工作项"))?;
    if row.deleted_at.is_some() { return Err(ApiError::NotFound("工作项")); }
    if row.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest("仅 Story 类型支持评审".into()));
    }
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let from = row.review_status.as_deref();
    if !review_can_transition(from, REVIEW_APPROVED) {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let row_org = row.org_id;
    let row_pid = row.project_id;
    let row_key = row.key.clone();
    let from_str = from.map(|s| s.to_string());

    let mut am: work_item::ActiveModel = row.into();
    am.review_status = Set(Some(REVIEW_APPROVED.into()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(&state.db, AuditEntry {
        org_id: row_org, actor_id: user.id,
        action: audit::ACTION_WORKITEM_REVIEW_APPROVE,
        target_type: audit::TARGET_WORK_ITEM,
        target_id: wi_id,
        project_id: Some(row_pid),
        summary: format!("批准 Story {} 评审", row_key),
        before: Some(json!({"review_status": from_str})),
        after: Some(json!({"review_status": REVIEW_APPROVED})),
    }).await;

    Ok(Json(json!({"review_status": REVIEW_APPROVED})))
}
```

**重要:** `work_item` entity 现在多了 `review_status` 字段,既有的 `WorkItemView` (在 `handlers/work_items.rs` 里) 也要相应加这个字段,否则 GET 接口返回里看不到。本步骤里顺手在 `work_items.rs` 的 `WorkItemView` struct 和 `From<work_item::Model>` impl 中加 `pub review_status: Option<String>` 字段及映射。

- [ ] **Step 3: 改 handlers/mod.rs**

```rust
pub mod work_items_review;
```

加在 `pub mod work_items;` 之后。

- [ ] **Step 4: 改 main.rs 注册路由**

在 work-items 既有路由块附近追加:

```rust
        .route("/work-items/:id/review/submit", post(handlers::work_items_review::submit_review))
        .route("/work-items/:id/review/approve", post(handlers::work_items_review::approve_review))
```

- [ ] **Step 5: cargo check**

```bash
cd backend && cargo check 2>&1 | tail -3
```

预期: 0 errors。

- [ ] **Step 6: 改前端 api/workItems.ts**

在文件头部追加类型:

```ts
export type ReviewStatus = 'pending' | 'approved'

export const REVIEW_STATUS_META: Record<ReviewStatus, { label: string; color: string }> = {
  pending:  { label: '待审核', color: 'bg-amber-200 text-amber-800' },
  approved: { label: '已审核', color: 'bg-emerald-200 text-emerald-800' },
}
```

并在 `WorkItem` interface 加字段（找到 `bug_status: BugStatus | null` 那行,旁边加）:

```ts
  review_status: ReviewStatus | null
```

在文件底部加两个 API 函数:

```ts
export async function submitReview(wiId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/work-items/${wiId}/review/submit`)
  return data
}

export async function approveReview(wiId: number): Promise<{ review_status: ReviewStatus }> {
  const { data } = await client.post<{ review_status: ReviewStatus }>(`/work-items/${wiId}/review/approve`)
  return data
}
```

- [ ] **Step 7: 改 WorkItemDialog.vue 加评审区段**

在 imports 加:

```ts
import {
  // ... 既有
  REVIEW_STATUS_META,
  submitReview,
  approveReview,
  type ReviewStatus,
} from '@/api/workItems'
```

在 setup 里(props/refs 那块附近)加:

```ts
const currentReviewStatus = computed<ReviewStatus | null>(
  () => (loadedWi.value?.review_status as ReviewStatus | null) ?? null
)

const canApprove = computed(() => {
  // 简化:看当前 user 在该 project 的 role 是否 owner / pm
  // 实际权限校验在后端,这里 UI 上凡是有按钮就允许点,后端会 403
  return true
})

async function onSubmitReview() {
  if (!props.editingId) return
  const r = await submitReview(props.editingId)
  toast.success('已提交审核')
  if (loadedWi.value) loadedWi.value.review_status = r.review_status
}

async function onApproveReview() {
  if (!props.editingId) return
  try {
    const r = await approveReview(props.editingId)
    toast.success('已审核通过')
    if (loadedWi.value) loadedWi.value.review_status = r.review_status
  } catch (e) {
    toast.error('审核失败(可能权限不足,仅 owner/pm 可批准)')
  }
}
```

(`loadedWi` 是 WorkItemDialog 已有的 ref,保存当前编辑的 work_item 数据)

在模板 type='story' 的某 section 之后加(参考 WorkItemDialog 已有的 section 结构):

```vue
<section
  v-if="props.editingId && form.type === 'story'"
  class="border-t border-[var(--color-border)] pt-4 mt-4"
>
  <div class="flex items-center gap-2">
    <h4 class="text-sm font-medium m-0">评审</h4>
    <span v-if="currentReviewStatus" class="px-2 py-0.5 rounded text-xs"
      :class="REVIEW_STATUS_META[currentReviewStatus].color">
      {{ REVIEW_STATUS_META[currentReviewStatus].label }}
    </span>
    <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>

    <div class="flex-1" />

    <UiButton
      v-if="currentReviewStatus !== 'pending'"
      size="sm" variant="primary"
      @click="onSubmitReview"
    >
      {{ currentReviewStatus === 'approved' ? '重新提交' : '提交审核' }}
    </UiButton>
    <UiButton
      v-if="currentReviewStatus === 'pending'"
      size="sm" variant="primary"
      @click="onApproveReview"
    >
      标为已审
    </UiButton>
  </div>
</section>
```

- [ ] **Step 8: type-check**

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -3
```

预期: 0 errors。

- [ ] **Step 9: Commit**

```bash
git add backend/src/handlers/ backend/src/main.rs backend/src/services/audit.rs apps/admin/src/api/workItems.ts apps/admin/src/components/WorkItemDialog.vue
git commit -m "feat: work_item 评审 endpoint + WorkItemView 暴露 review_status + Story 详情 UI"
```

---

## Phase E — 收尾

### Task 11: 完整验收(11 条手测路径)

**Files:** 无代码改动,纯验证。

- [ ] **Step 1: 启动完整栈**

```bash
./scripts/start-services.sh restart --no-db 2>&1 | tail -10
sleep 3
```

如果 docker daemon 不可用,只跑 cargo check + pnpm type-check + 静态读 git diff,跳过 DB 验证。

- [ ] **Step 2: 验收 11 条路径**

```bash
# 取 token + project id (如果 docker 可用)
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"account":"boss","password":"boss123"}' | jq -r .token)
PROJ_ID=$(curl -s http://localhost:18090/api/projects -H "authorization: Bearer $TOKEN" | jq -r '.[0].id')
```

逐项打勾:

- [ ] DB schema: `\dt` 看不到 `requirements / requirement_reviews / requirement_revisions / requirement_story_links / wiki_pages` 5 张表
- [ ] DB schema: `\d projects` 看不到 `next_requirement_seq` 列
- [ ] DB schema: `\d work_items` 看到 `review_status` 列(VARCHAR(16) 可空)
- [ ] 后端 cargo check 0 errors + 0 unused-warning(除非 sqlx-postgres 上游)
- [ ] 前端 pnpm type-check 0 errors
- [ ] 删除路由真的没了: `curl -s -o /dev/null -w "%{http_code}\n" http://localhost:18090/api/projects/$PROJ_ID/requirements -H "authorization: Bearer $TOKEN"` 应 404
- [ ] 新 endpoint 在: 创建一个 Story,然后 `curl -X POST .../work-items/$WI/review/submit` → 看到 `review_status: pending`
- [ ] approve 流转: `curl -X POST .../work-items/$WI/review/approve` → `review_status: approved`
- [ ] 非法迁移 409: 已 approved 的 Story 调 approve → 409
- [ ] 非 OWNER/PM 调 approve → 403(用 demo dev 账号试)
- [ ] seed-demo.py 跑通: `python3 scripts/seed-demo.py` 无报错,log 不出现 requirement / wiki 字眼
- [ ] iter/3 5 个 fix 生效: 浏览器开 admin 点工作项编辑(用 UiSelect 的地方比如 Bug 字段),无 SelectItem 报错;RichEditor 加载正常;路由切换无 cache 错

- [ ] **Step 3: 关停服务**

```bash
./scripts/start-services.sh stop 2>/dev/null || true
```

- [ ] **Step 4: 无 commit**(纯验证)

---

### Task 12: 合 dev 提议(用户决策点)

不自动合并。给出 ready report,等用户批准。

- [ ] **Step 1: 最终状态报告**

```bash
git log --oneline iter/4 ^dev | wc -l
git diff --stat dev..iter/4 | tail -1
```

报告给用户:
- N commits ahead of dev
- M files changed, +X / -Y
- 三件套(cargo check / 双 pnpm type-check)全绿(实际 iter/4 只动 admin 端,不动 excalidraw)
- 11 条验收路径全过

- [ ] **Step 2: 合并提议**

呈现 4 选项让用户选(沿用 finishing-a-development-branch skill 风格):

1. 合并回 `dev` 本地
2. 推送并创建 PR
3. 保持现状(用户手动处理)
4. 丢弃此工作

等用户答复。

- [ ] **Step 3: 如用户选 1 → 执行合并**

```bash
git checkout dev
git merge --no-ff iter/4 -m "merge: iter/4 完成 —— 撤回 iter/1 主体 + 加 review_status + 收编 iter/3 bug fix"
git branch -d iter/4
```

---

## Self-Review 结果

**1. Spec 覆盖检查**

| Spec 节 | 实现位置 |
|---|---|
| §0-§1 背景 + 决策 | 全 plan 实现 |
| §2.1 减法清单 | Task 3 (entity) + Task 4 (handler/audit) + Task 5 (attachments) + Task 6 (前端) + Task 7 (WorkItemDialog) + Task 8 (seed) |
| §2.2 加法 review_status | Task 2 (schema) + Task 9 (entity) + Task 10 (endpoint+UI) |
| §2.3 iter/3 5 个 fix 收编 | Task 1 |
| §3 DB 迁移 P8 | Task 2 |
| §4.1 删除 endpoint | Task 4(main.rs 删路由) |
| §4.2 新增 endpoint | Task 10 |
| §4.3 attachments 收窄 | Task 5 |
| §5 前端改动 | Task 6 + Task 7 + Task 10 |
| §6 权限 | Task 10 后端 ensure_role_in |
| §7 风险 | Task 2/3/4/7 step 注释处理 |
| §8 测试要点 | Task 11 |
| §9 工作流 | Phase 顺序 1→2→...→12 |
| §11 验收清单 | Task 11 |

**2. Placeholder 扫描**

- 无 TBD / TODO / "implement later" / "handle edge cases" 类描述
- 所有代码块均完整
- "如果 docker 不可用则跳过 DB 验证"是条件分支,不是 placeholder

**3. 类型一致性**

- `ReviewStatus` 前后端字符串一致(`'pending' | 'approved'`)
- `REVIEW_PENDING / REVIEW_APPROVED` Rust 常量 + 前端字面量类型同值
- audit `ACTION_WORKITEM_REVIEW_SUBMIT` / `ACTION_WORKITEM_REVIEW_APPROVE` 常量名前后一致
- endpoint 路径 `/work-items/:id/review/submit` / `/approve` 在 Task 10 main.rs 注册和前端 api 调用一致
- review_can_transition 3 条迁移与 spec §2.2 完全一致

无修正项。

---

**计划完成,12 个 Task / ~80 个 step,已保存到 `docs/superpowers/plans/2026-05-27-iter4-revert-iter1.md`。**

两种执行模式可选:

**1. Subagent-Driven(推荐)** — 我每个 Task 派 fresh subagent,Task 间走 spec compliance + code quality 双关 review,主上下文不被实现细节淹没
**2. Inline Execution** — 当前 session 内连续执行,按 checkpoint 暂停 review

iter/4 工作量比 iter/1+2+3 都小(12 task vs 16/21/15),但大部分是 destructive deletion,有微妙的"上下游引用要全清"风险 — Subagent-Driven 的 spec reviewer 兜底比较稳。

哪种?🤖 / 🖋️
