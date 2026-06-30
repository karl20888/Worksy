# iter/20：驾驶舱权限 + Tab 排序 + 自定义角色 + SaaS 多租户 实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 四个独立子系统：驾驶舱非超管隐藏敏感Tab → 项目Tab拖拽排序+后端持久化 → 自定义RBAC角色权限引擎 → SaaS多租户组织注册/切换

**Architecture:** 按 #1(纯前端) → #2(轻量全栈) → #3(重全栈·核心) → #4(重全栈·依赖#3) 串行推进。每段独立验收、独立提交。

**Tech Stack:** Rust + Axum + SeaORM + PostgreSQL (backend) / Vue 3 + Vite + reka-ui + Tailwind v4 (frontend)

## 全局约束

- 分支：从 `dev` 拉 `iter/20`，每段独立 commit，最终 ff 回 dev
- 后端测试绿：每个 Task 结束后 `cargo test` 全绿
- 不破坏兼容：role 旧列保留、ensure_role_in 保留、org_id 列保留
- 时间字段统一 `utils::time::now()` (+08:00)
- 前端类型检查：每个 Task 结束后 `pnpm type-check` 通过
- 前端 ESLint：`pnpm lint` 通过

---

# 第一段：驾驶舱权限 Tab 隐藏（#1）

**纯前端，2 文件，约 15 分钟。**

### Task 1.1: DashboardLayout 加 superAdminOnly 过滤

**Files:**
- Modify: `apps/admin/src/views/dashboard/DashboardLayout.vue`

**Interfaces:**
- Consumes: `authStore.isSuperAdmin` (已存在)
- Produces: `TAB_ITEMS` 数组项新增可选 `superAdminOnly?: boolean` 字段

- [ ] **Step 1: 给 TAB_ITEMS 加 superAdminOnly 标记**

在 `<script setup>` 中，找到 `TAB_ITEMS` 数组（约 line 11-18），给 `dashboard-audit` 和 `dashboard-mail` 各加 `superAdminOnly: true`：

```typescript
const TAB_ITEMS = [
  { value: 'dashboard-overview', label: '概览' },
  { value: 'dashboard-gantt',    label: '甘特图' },
  { value: 'dashboard-burndown', label: '燃尽与趋势' },
  { value: 'dashboard-velocity', label: '速度趋势' },
  { value: 'dashboard-audit',    label: '操作日志', superAdminOnly: true },
  { value: 'dashboard-mail',     label: '邮件队列', superAdminOnly: true },
]
```

- [ ] **Step 2: Tab 渲染处加 v-if 过滤**

找到模板中渲染 Tab 的循环（`v-for="tab in TAB_ITEMS"`），加 `v-if`：

```html
<button
  v-for="tab in TAB_ITEMS"
  v-if="!tab.superAdminOnly || auth.isSuperAdmin"
  :key="tab.value"
  ...
>
```

- [ ] **Step 3: 保护默认激活 Tab**

在 `activeTab` computed（约 line 25-35）中，如果当前激活的 Tab 被隐藏，fallback 到 overview——但因为 `superAdminOnly` 的 Tab 本来就不会被非超管点击到，真正的风险是**直接 URL 访问**（见 Task 1.2 的导航守卫）。这里只需在 `onMounted` 或 watch 中加保护：

```typescript
// 在 <script setup> 中，紧接 activeTab computed 之后
import { watch } from 'vue'

watch(activeTab, (tab) => {
  const item = TAB_ITEMS.find(t => t.value === tab)
  if (item?.superAdminOnly && !auth.isSuperAdmin) {
    router.replace({ name: 'dashboard-overview' })
  }
}, { immediate: true })
```

- [ ] **Step 4: 验证**

启动 admin dev server，用非超管账号（如 `bob` / `bobpwd`）登录：
1. 进入驾驶舱 → 只看到概览/甘特图/燃尽与趋势/速度趋势 4 个 Tab
2. 用超管 `boss` / `boss123` 登录 → 看到全部 6 个 Tab
3. 非超管直接访问 `/dashboard/audit` → 自动跳转 overview

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/views/dashboard/DashboardLayout.vue
git commit -m "feat(iter/20): 驾驶舱操作日志/邮件队列 Tab 仅超管可见"
```

### Task 1.2: 路由守卫保护直接 URL 访问（可选加固）

**Files:**
- Modify: `apps/admin/src/router/index.ts`

- [ ] **Step 1: 给 dashboard-audit 和 dashboard-mail 路由加 meta**

在路由定义的 dashboard children（约 line 78-89）中：

```typescript
{ path: 'audit', name: 'dashboard-audit', component: AuditOverview, meta: { requiresSuperAdmin: true } },
{ path: 'mail', name: 'dashboard-mail', component: MailQueue, meta: { requiresSuperAdmin: true } },
```

- [ ] **Step 2: 验证导航守卫已处理**

现有 `router.beforeEach`（约 line 146-170）已经处理了 `requiresSuperAdmin` meta——无需额外代码。确认逻辑：非超管访问 `/dashboard/audit` 会触发 `auth.fetchMe()`（如果 user 为 null），然后检查 `system_role !== 'super_admin'` → 重定向到 workspace。

- [ ] **Step 3: Commit**

```bash
git add apps/admin/src/router/index.ts
git commit -m "feat(iter/20): 驾驶舱敏感路由加 requiresSuperAdmin meta"
```

---

# 第二段：项目 Tab 拖拽排序（#2）

**轻量全栈：后端加 JSONB preferences + 前端拖拽。约 1-2 小时。**

### Task 2.1: 后端 — users 表加 preferences 列 + 迁移

**Files:**
- Modify: `backend/src/entity/user.rs`
- Modify: `backend/src/bootstrap.rs`

**Interfaces:**
- Produces: `Model.preferences: Json` (SeaORM)

- [ ] **Step 1: DDL 迁移**

在 `bootstrap.rs` 的 `PR_MIGRATIONS` 数组**末尾**追加（遵循项目约定——ALTER 放 PR_MIGRATIONS 末尾）：

```rust
(
    "iter/20_users_preferences",
    "ALTER TABLE users ADD COLUMN IF NOT EXISTS preferences JSONB NOT NULL DEFAULT '{}'",
),
```

- [ ] **Step 2: entity/user.rs 加字段**

在 `Column` enum 中加：
```rust
Preferences,
```

在 `impl ColumnTrait for Column` 的 `def()` 方法中加：
```rust
Self::Preferences => sea_orm::entity::prelude::ColumnType::Json
    .def(),
```

在 `Model` struct 中加：
```rust
pub preferences: serde_json::Value,
```

- [ ] **Step 3: 后端自验**

```bash
cd backend && cargo check
```

预期：编译通过。

- [ ] **Step 4: Commit**

```bash
git add backend/src/entity/user.rs backend/src/bootstrap.rs
git commit -m "feat(iter/20): users 表加 preferences JSONB 列"
```

### Task 2.2: 后端 — /auth/me 返回 preferences + PATCH /auth/me/preferences

**Files:**
- Modify: `backend/src/auth/middleware.rs`
- Modify: `backend/src/entity/user.rs`
- Modify: `backend/src/handlers/auth.rs`
- Modify: `backend/src/lib.rs`

**Interfaces:**
- Consumes: `Model.preferences: Json` (from Task 2.1)
- Produces: `PublicUser { preferences: serde_json::Value }`, `PATCH /api/auth/me/preferences`

- [ ] **Step 1: PublicUser 加 preferences**

在 `backend/src/entity/user.rs` 的 `PublicUser` struct 中加：
```rust
pub preferences: serde_json::Value,
```

在 `From<Model> for PublicUser` 实现中加：
```rust
preferences: model.preferences,
```

在 `backend/src/auth/middleware.rs` 中更新任何构造 `PublicUser` 的地方（如有）。

- [ ] **Step 2: handlers/auth.rs 新增 PATCH /auth/me/preferences**

在 `handlers/auth.rs` 中新增 handler：

```rust
#[derive(Deserialize)]
pub struct UpdatePreferencesInput {
    pub key: String,
    pub value: serde_json::Value,
}

pub async fn update_preferences(
    state: State<AppState>,
    user: CurrentUser,
    Json(input): Json<UpdatePreferencesInput>,
) -> ApiResult<impl IntoResponse> {
    use entity::user::Entity as UserEntity;
    use entity::user::Column;

    let user_model = UserEntity::find_by_id(user.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("用户不存在".into()))?;

    let mut prefs = user_model.preferences.clone();
    let mut map = prefs.as_object()
        .cloned()
        .unwrap_or_default();
    map.insert(input.key, input.value);
    let new_prefs = serde_json::Value::Object(map);

    let mut active: entity::user::ActiveModel = user_model.into();
    active.preferences = Set(new_prefs);
    active.update(&state.db).await?;

    Ok(StatusCode::OK)
}
```

- [ ] **Step 3: 注册路由**

在 `lib.rs` 中，`/auth/me` 相关路由附近添加：
```rust
.route("/auth/me/preferences", patch(handlers::auth::update_preferences))
```

- [ ] **Step 4: 后端自验**

```bash
cd backend && cargo check
```

- [ ] **Step 5: Commit**

```bash
git add backend/src/auth/middleware.rs backend/src/entity/user.rs backend/src/handlers/auth.rs backend/src/lib.rs
git commit -m "feat(iter/20): /auth/me 返回 preferences + PATCH /auth/me/preferences"
```

### Task 2.3: 前端 — auth store + API 适配

**Files:**
- Modify: `apps/admin/src/api/auth.ts`
- Modify: `apps/admin/src/stores/auth.ts`

**Interfaces:**
- Consumes: `PATCH /api/auth/me/preferences` (from Task 2.2)
- Produces: `authStore.updatePreference(key, value)`, `authStore.user.preferences`

- [ ] **Step 1: api/auth.ts 加类型和函数**

在 `PublicUser` 接口中加：
```typescript
export interface PublicUser {
  // ... existing
  preferences: Record<string, any>   // NEW
}
```

新增 API 函数（参考同文件中 `fetchMe` 的 axios 调用模式）：
```typescript
export async function updatePreference(key: string, value: any): Promise<void> {
  await client.patch('/auth/me/preferences', { key, value })
}
```

- [ ] **Step 2: stores/auth.ts 加方法**

```typescript
// 在 auth store 的 return 中加
async function updatePreference(key: string, value: any) {
  await updatePreference(key, value)
  if (user.value) {
    user.value.preferences ??= {}
    user.value.preferences[key] = value
  }
}
```

- [ ] **Step 3: 自验**

```bash
cd apps/admin && pnpm type-check
```

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/api/auth.ts apps/admin/src/stores/auth.ts
git commit -m "feat(iter/20): 前端 auth store 支持 preferences 读写"
```

### Task 2.4: 前端 — ProjectLayout Tab 拖拽排序

**Files:**
- Modify: `apps/admin/src/views/project/ProjectLayout.vue`

**Interfaces:**
- Consumes: `authStore.updatePreference(key, value)` (from Task 2.3)
- Produces: 可拖拽排序的 Tab 栏 + 持久化偏好

- [ ] **Step 1: TAB_ITEMS computed 支持自定义排序**

将 `TAB_ITEMS` 从静态数组改为 computed，从 preferences 读取排序：

```typescript
const DEFAULT_TAB_ORDER = [
  'project-overview',
  'project-board',
  'project-list',
  'project-test-cases',
  'project-gantt',
  'project-docs',
  'project-drawings',
  'project-designs',
  'project-code',
  'project-members',
  'project-activity',
]

const TAB_MAP: Record<string, { value: string; label: string }> = {
  'project-overview':  { value: 'project-overview',  label: '概览' },
  'project-board':     { value: 'project-board',     label: '看板' },
  'project-list':      { value: 'project-list',      label: '列表' },
  'project-test-cases':{ value: 'project-test-cases',label: '测试用例' },
  'project-gantt':     { value: 'project-gantt',     label: '甘特' },
  'project-docs':      { value: 'project-docs',      label: '文档' },
  'project-drawings':  { value: 'project-drawings',  label: '画板' },
  'project-designs':   { value: 'project-designs',   label: '设计' },
  'project-code':      { value: 'project-code',      label: '代码' },
  'project-members':   { value: 'project-members',   label: '成员' },
  'project-activity':  { value: 'project-activity',  label: '动态' },
}

const TAB_ITEMS = computed(() => {
  const prefs = auth.user?.preferences?.project_tab_order as string[] | undefined
  const order = (prefs && prefs.length > 0) ? prefs : DEFAULT_TAB_ORDER

  const items = order
    .map(key => TAB_MAP[key])
    .filter(Boolean)

  // 追加"设置"（如果 canManage）
  if (store.canManage) {
    items.push({ value: 'project-settings', label: '设置' })
  }

  return items
})
```

- [ ] **Step 2: 拖拽交互（HTML5 Drag & Drop）**

在模板中给每个 Tab 按钮加 `draggable="true"` 和拖拽事件：

```html
<button
  v-for="(tab, index) in TAB_ITEMS"
  :key="tab.value"
  :class="{ active: activeTab === tab.value }"
  :draggable="tab.value !== 'project-settings'"
  @dragstart="onDragStart($event, index)"
  @dragover.prevent="onDragOver($event, index)"
  @dragleave="onDragLeave($event, index)"
  @drop="onDrop($event, index)"
  @click="router.push({ name: tab.value, params: { id: projectId } })"
>
  {{ tab.label }}
</button>
```

拖拽逻辑在 `<script setup>` 中：

```typescript
const dragIndex = ref<number | null>(null)
const dragOverIndex = ref<number | null>(null)

function onDragStart(e: DragEvent, index: number) {
  dragIndex.value = index
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
  }
}

function onDragOver(_e: DragEvent, index: number) {
  dragOverIndex.value = index
}

function onDragLeave(_e: DragEvent, _index: number) {
  dragOverIndex.value = null
}

async function onDrop(_e: DragEvent, targetIndex: number) {
  if (dragIndex.value === null || dragIndex.value === targetIndex) {
    dragIndex.value = null
    dragOverIndex.value = null
    return
  }

  const currentOrder = TAB_ITEMS.value.map(t => t.value)
  const moved = currentOrder.splice(dragIndex.value, 1)[0]
  currentOrder.splice(targetIndex, 0, moved)

  // 去掉"设置"再存（它不在用户排序范围内）
  const newOrder = currentOrder.filter(k => k !== 'project-settings')

  await auth.updatePreference('project_tab_order', newOrder)

  dragIndex.value = null
  dragOverIndex.value = null
}
```

- [ ] **Step 3: 键盘快捷键 g 模式跟随新顺序**

现有快捷键逻辑（约 line 61-97）中的 `SHORTCUT_MAP` 不需要改——它是按 Tab value 映射的，不依赖顺序。但需要更新 `router.push({ name: ... })` 已经在 Step 2 的模板中用 `@click` 处理了，所以快捷键逻辑基本不动。

- [ ] **Step 4: 验证**

启动全栈（`./scripts/start-services.sh`），用任意账号登录：
1. 进入项目 → 拖拽 Tab（如把"画板"拖到最前面）
2. 刷新页面 → 顺序保持
3. 换个项目 → 顺序一致
4. 按 `g` 键 → 快捷键映射正常工作

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/views/project/ProjectLayout.vue
git commit -m "feat(iter/20): 项目 Tab 拖拽排序 + 用户偏好持久化"
```

---

# 第三段：自定义角色权限（#3）

**重全栈，约 3-5 小时。本段不拆太碎——按模块粒度分 Task。**

### Task 3.1: 后端 — 数据模型（entity + 迁移）

**Files:**
- Create: `backend/src/entity/role_definition.rs`
- Create: `backend/src/entity/project_role_override.rs`
- Modify: `backend/src/entity/project_member.rs`
- Modify: `backend/src/entity/mod.rs`
- Modify: `backend/src/bootstrap.rs`

**Interfaces:**
- Produces: `role_definitions` 表 + `project_role_overrides` 表 + `project_members.role_definition_id` 列 + 6 默认角色种子

- [ ] **Step 1: 创建 role_definition 实体**

新建 `backend/src/entity/role_definition.rs`，参考 `entity/project_member.rs` 的模式：

```rust
use sea_orm::entity::prelude::*;
use chrono::FixedOffset;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "role_definitions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub permissions: serde_json::Value,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

// 角色名称常量（对应 is_default=true 的 6 个内置角色）
pub const ROLE_OWNER: &str = "owner";
pub const ROLE_PM: &str = "pm";
pub const ROLE_DEV: &str = "dev";
pub const ROLE_QA: &str = "qa";
pub const ROLE_PO: &str = "po";
pub const ROLE_GUEST: &str = "guest";

pub const DEFAULT_ROLES: &[(&str, &str)] = &[
    (ROLE_OWNER, "拥有者"),
    (ROLE_PM, "项目经理"),
    (ROLE_DEV, "开发"),
    (ROLE_QA, "测试"),
    (ROLE_PO, "产品"),
    (ROLE_GUEST, "访客"),
];
```

> 注意：常量仍然保留在 `project_member.rs` 中以保持向后兼容；本文件是新的"权威定义"。

- [ ] **Step 2: 创建 project_role_override 实体**

新建 `backend/src/entity/project_role_override.rs`：

```rust
use sea_orm::entity::prelude::*;
use chrono::FixedOffset;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "project_role_overrides")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub project_id: i64,
    pub role_definition_id: i64,
    pub permissions: serde_json::Value,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
```

- [ ] **Step 3: 修改 project_member 实体加 role_definition_id**

在 `backend/src/entity/project_member.rs` 的 `Model` struct 中加：
```rust
pub role_definition_id: Option<i64>,
```

在 `Column` enum 中加：
```rust
RoleDefinitionId,
```

- [ ] **Step 4: 注册实体到 mod.rs**

在 `backend/src/entity/mod.rs` 中加：
```rust
pub mod role_definition;
pub mod project_role_override;
```

- [ ] **Step 5: 迁移脚本**

在 `bootstrap.rs` 的 `PR_MIGRATIONS` 数组**末尾**追加（顺序执行）：

```rust
// 建表
(
    "iter/20_role_definitions",
    "CREATE TABLE IF NOT EXISTS role_definitions (
        id BIGSERIAL PRIMARY KEY,
        org_id BIGINT NOT NULL,
        name VARCHAR NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        is_default BOOLEAN NOT NULL DEFAULT false,
        permissions JSONB NOT NULL DEFAULT '[]',
        created_at TIMESTAMPTZ NOT NULL,
        updated_at TIMESTAMPTZ NOT NULL,
        deleted_at TIMESTAMPTZ
    )",
),
(
    "iter/20_project_role_overrides",
    "CREATE TABLE IF NOT EXISTS project_role_overrides (
        id BIGSERIAL PRIMARY KEY,
        project_id BIGINT NOT NULL,
        role_definition_id BIGINT NOT NULL,
        permissions JSONB NOT NULL DEFAULT '[]',
        created_at TIMESTAMPTZ NOT NULL,
        updated_at TIMESTAMPTZ NOT NULL
    )",
),
(
    "iter/20_project_members_role_def_id",
    "ALTER TABLE project_members ADD COLUMN IF NOT EXISTS role_definition_id BIGINT",
),
```

然后需要 seed 6 个默认角色。在 `seed_initial` 函数中（或独立的 seed 函数），在组织创建后插入：

```rust
// 种子默认角色模板（仅当 role_definitions 为空时才插）
let count = entity::role_definition::Entity::find()
    .filter(entity::role_definition::Column::OrgId.eq(org_id))
    .count(db)
    .await?;
if count == 0 {
    use entity::role_definition::{DEFAULT_ROLES, DEFAULT_PERMISSIONS};
    for (name, _display) in DEFAULT_ROLES {
        let perms = DEFAULT_PERMISSIONS.get(name).copied().unwrap_or(&[]);
        model.insert(
            entity::role_definition::ActiveModel {
                org_id: Set(org_id),
                name: Set(name.to_string()),
                description: Set(String::new()),
                is_default: Set(true),
                permissions: Set(serde_json::json!(perms)),
                created_at: Set(now()),
                updated_at: Set(now()),
                ..Default::default()
            }
        ).await?;
    }
}
```

- [ ] **Step 6: 权限点常量和默认权限映射**

在 `role_definition.rs` 中追加：

```rust
// 所有权限点 key
pub mod perms {
    // 项目管理
    pub const PROJECT_EDIT: &str = "project.edit";
    pub const PROJECT_ARCHIVE: &str = "project.archive";
    pub const PROJECT_MANAGE_MEMBERS: &str = "project.manage_members";
    pub const PROJECT_MANAGE_ROLES: &str = "project.manage_roles";

    // 工作项
    pub const WORK_ITEM_CREATE_STORY: &str = "work_item.create_story";
    pub const WORK_ITEM_CREATE_TASK: &str = "work_item.create_task";
    pub const WORK_ITEM_CREATE_BUG: &str = "work_item.create_bug";
    pub const WORK_ITEM_EDIT: &str = "work_item.edit";
    pub const WORK_ITEM_DELETE: &str = "work_item.delete";
    pub const WORK_ITEM_TRANSITION: &str = "work_item.transition";
    pub const WORK_ITEM_REVIEW: &str = "work_item.review";

    // 迭代
    pub const ITERATION_CREATE: &str = "iteration.create";
    pub const ITERATION_EDIT: &str = "iteration.edit";
    pub const ITERATION_DELETE: &str = "iteration.delete";

    // 文档
    pub const DOCUMENT_CREATE: &str = "document.create";
    pub const DOCUMENT_EDIT: &str = "document.edit";
    pub const DOCUMENT_DELETE: &str = "document.delete";
    pub const DOCUMENT_MANAGE: &str = "document.manage";

    // 测试用例
    pub const TEST_CASE_CREATE: &str = "test_case.create";
    pub const TEST_CASE_EDIT: &str = "test_case.edit";
    pub const TEST_CASE_DELETE: &str = "test_case.delete";
    pub const TEST_CASE_REVIEW: &str = "test_case.review";

    // 画板
    pub const DRAWING_CREATE: &str = "drawing.create";
    pub const DRAWING_EDIT: &str = "drawing.edit";
    pub const DRAWING_DELETE: &str = "drawing.delete";

    // 设计
    pub const DESIGN_CREATE: &str = "design.create";
    pub const DESIGN_EDIT: &str = "design.edit";
    pub const DESIGN_DELETE: &str = "design.delete";
    pub const DESIGN_AI_ACCESS: &str = "design.ai_access";

    // 代码
    pub const REPO_CREATE: &str = "repo.create";
    pub const REPO_MANAGE: &str = "repo.manage";
    pub const REPO_PUSH: &str = "repo.push";
    pub const REPO_CREATE_PR: &str = "repo.create_pr";
    pub const REPO_REVIEW_PR: &str = "repo.review_pr";
    pub const REPO_MERGE_PR: &str = "repo.merge_pr";
    pub const REPO_MANAGE_BRANCHES: &str = "repo.manage_branches";
    pub const REPO_CREATE_RELEASE: &str = "repo.create_release";

    // 评论
    pub const COMMENT_CREATE: &str = "comment.create";
    pub const COMMENT_MANAGE: &str = "comment.manage";

    // 附件
    pub const ATTACHMENT_UPLOAD: &str = "attachment.upload";
    pub const ATTACHMENT_DELETE: &str = "attachment.delete";

    pub fn all() -> Vec<(&'static str, &'static str)> { ... } // key → 中文说明
    pub fn default_for(role: &str) -> &'static [&'static str] { ... }
}

// 默认角色权限映射
pub fn default_permissions(role: &str) -> &'static [&'static str] {
    use perms::*;
    match role {
        ROLE_OWNER => &[PROJECT_EDIT, PROJECT_ARCHIVE, PROJECT_MANAGE_MEMBERS, PROJECT_MANAGE_ROLES,
            WORK_ITEM_CREATE_STORY, WORK_ITEM_CREATE_TASK, WORK_ITEM_CREATE_BUG, WORK_ITEM_EDIT, WORK_ITEM_DELETE, WORK_ITEM_TRANSITION, WORK_ITEM_REVIEW,
            ITERATION_CREATE, ITERATION_EDIT, ITERATION_DELETE,
            DOCUMENT_CREATE, DOCUMENT_EDIT, DOCUMENT_DELETE, DOCUMENT_MANAGE,
            TEST_CASE_CREATE, TEST_CASE_EDIT, TEST_CASE_DELETE, TEST_CASE_REVIEW,
            DRAWING_CREATE, DRAWING_EDIT, DRAWING_DELETE,
            DESIGN_CREATE, DESIGN_EDIT, DESIGN_DELETE, DESIGN_AI_ACCESS,
            REPO_CREATE, REPO_MANAGE, REPO_PUSH, REPO_CREATE_PR, REPO_REVIEW_PR, REPO_MERGE_PR, REPO_MANAGE_BRANCHES, REPO_CREATE_RELEASE,
            COMMENT_CREATE, COMMENT_MANAGE,
            ATTACHMENT_UPLOAD, ATTACHMENT_DELETE],
        ROLE_PM => &[PROJECT_EDIT, PROJECT_MANAGE_MEMBERS, PROJECT_MANAGE_ROLES,
            WORK_ITEM_CREATE_STORY, WORK_ITEM_CREATE_TASK, WORK_ITEM_CREATE_BUG, WORK_ITEM_EDIT, WORK_ITEM_DELETE, WORK_ITEM_TRANSITION, WORK_ITEM_REVIEW,
            ITERATION_CREATE, ITERATION_EDIT, ITERATION_DELETE,
            DOCUMENT_CREATE, DOCUMENT_EDIT, DOCUMENT_DELETE, DOCUMENT_MANAGE,
            TEST_CASE_CREATE, TEST_CASE_EDIT, TEST_CASE_DELETE, TEST_CASE_REVIEW,
            DRAWING_CREATE, DRAWING_EDIT, DRAWING_DELETE,
            DESIGN_CREATE, DESIGN_EDIT, DESIGN_DELETE, DESIGN_AI_ACCESS,
            REPO_CREATE, REPO_MANAGE, REPO_CREATE_PR, REPO_REVIEW_PR, REPO_MERGE_PR, REPO_MANAGE_BRANCHES, REPO_CREATE_RELEASE,
            COMMENT_CREATE, COMMENT_MANAGE,
            ATTACHMENT_UPLOAD, ATTACHMENT_DELETE],
        ROLE_DEV => &[WORK_ITEM_CREATE_TASK, WORK_ITEM_CREATE_BUG, WORK_ITEM_EDIT, WORK_ITEM_TRANSITION,
            DOCUMENT_CREATE, DOCUMENT_EDIT,
            REPO_CREATE, REPO_PUSH, REPO_CREATE_PR,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD],
        ROLE_QA => &[WORK_ITEM_CREATE_BUG, WORK_ITEM_EDIT, WORK_ITEM_TRANSITION,
            TEST_CASE_CREATE, TEST_CASE_EDIT, TEST_CASE_DELETE, TEST_CASE_REVIEW,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD],
        ROLE_PO => &[WORK_ITEM_CREATE_STORY, WORK_ITEM_EDIT,
            DOCUMENT_CREATE, DOCUMENT_EDIT,
            REPO_REVIEW_PR,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD],
        ROLE_GUEST => &[COMMENT_CREATE],
        _ => &[],
    }
}
```

- [ ] **Step 7: 后端自验**

```bash
cd backend && cargo check
```

- [ ] **Step 8: Commit**

```bash
git add backend/src/entity/ backend/src/bootstrap.rs
git commit -m "feat(iter/20): 角色权限数据模型——role_definitions + project_role_overrides + 迁移"
```

### Task 3.2: 后端 — 权限引擎 ensure_perm

**Files:**
- Modify: `backend/src/auth/project_role.rs`

**Interfaces:**
- Produces: `ensure_perm(db, project_id, user, permission) -> ApiResult<()>`

- [ ] **Step 1: 实现 ensure_perm**

在 `backend/src/auth/project_role.rs` 中新增：

```rust
use entity::role_definition;
use entity::project_role_override;
use entity::project_member;

/// 检查当前用户是否拥有指定权限点。
/// super_admin 直接放行。否则查 project_members → role_definition_id →
/// 合并 project_role_overrides（覆盖优先）→ 检查 permission 是否在最终集合中。
pub async fn ensure_perm(
    db: &DatabaseConnection,
    project_id: i64,
    user: &CurrentUser,
    permission: &str,
) -> ApiResult<()> {
    // super_admin 穿透
    if user.is_super_admin() {
        return Ok(());
    }

    // 查成员记录
    let member = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(user.id))
        .one(db)
        .await?;

    let member = match member {
        Some(m) if m.deleted_at.is_none() => m,
        _ => return Err(ApiError::Forbidden("你不是项目成员".into())),
    };

    // 从 role_definition_id 获取模板权限；兼容旧 role 字符串
    let role_def_id = match member.role_definition_id {
        Some(id) => id,
        None => {
            // 兼容旧数据：从 role 字符串推断默认角色
            let role_name = member.role.clone().unwrap_or_default();
            let rd = role_definition::Entity::find()
                .filter(role_definition::Column::OrgId.eq(user.org_id))
                .filter(role_definition::Column::Name.eq(&role_name))
                .filter(role_definition::Column::IsDefault.eq(true))
                .one(db)
                .await?;
            match rd {
                Some(r) => r.id,
                None => return Err(ApiError::Forbidden("角色定义不存在".into())),
            }
        }
    };

    // 查模板权限
    let template = role_definition::Entity::find_by_id(role_def_id)
        .one(db)
        .await?
        .ok_or(ApiError::Forbidden("角色定义不存在".into()))?;

    // 查项目级覆盖
    let override_row = project_role_override::Entity::find()
        .filter(project_role_override::Column::ProjectId.eq(project_id))
        .filter(project_role_override::Column::RoleDefinitionId.eq(role_def_id))
        .one(db)
        .await?;

    // 合并权限集
    let perms: Vec<String> = if let Some(ov) = override_row {
        serde_json::from_value(ov.permissions).unwrap_or_default()
    } else {
        serde_json::from_value(template.permissions).unwrap_or_default()
    };

    if perms.iter().any(|p| p == permission) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(format!("缺少权限: {}", permission)))
    }
}
```

- [ ] **Step 2: 后端自验**

```bash
cd backend && cargo check
```

- [ ] **Step 3: Commit**

```bash
git add backend/src/auth/project_role.rs
git commit -m "feat(iter/20): 权限引擎 ensure_perm——基于角色定义+项目覆盖的细粒度权限检查"
```

### Task 3.3: 后端 — 角色定义 CRUD 接口

**Files:**
- Create: `backend/src/handlers/role_definitions.rs`
- Modify: `backend/src/lib.rs`

**Interfaces:**
- Consumes: `ensure_perm` (Task 3.2), `CurrentUser` (middleware)
- Produces: `GET/POST /api/admin/role-definitions`, `PATCH/DELETE /api/admin/role-definitions/:id`

- [ ] **Step 1: 创建 handlers/role_definitions.rs**

```rust
use axum::{extract::{Path, State}, Json, response::IntoResponse};
use sea_orm::{EntityTrait, QueryFilter, ColumnTrait, Set, ActiveModelTrait};
use serde::{Deserialize, Serialize};
use crate::{AppState, auth::CurrentUser, ApiError, ApiResult};
use entity::role_definition::{self, Entity as RdEntity};

#[derive(Serialize)]
pub struct RoleDefinitionOut {
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub permissions: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<role_definition::Model> for RoleDefinitionOut {
    fn from(m: role_definition::Model) -> Self {
        Self {
            id: m.id,
            org_id: m.org_id,
            name: m.name,
            description: m.description,
            is_default: m.is_default,
            permissions: serde_json::from_value(m.permissions).unwrap_or_default(),
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

/// GET /api/admin/role-definitions?project_id=  (可选 project_id 查询参数加载覆盖)
pub async fn list_role_definitions(
    state: State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    // 需要 super_admin
    if !user.is_super_admin() {
        return Err(ApiError::Forbidden("仅系统管理员可访问".into()));
    }

    let rows = RdEntity::find()
        .filter(role_definition::Column::OrgId.eq(user.org_id))
        .filter(role_definition::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;

    let out: Vec<RoleDefinitionOut> = rows.into_iter().map(|r| r.into()).collect();
    Ok(Json(out))
}

#[derive(Deserialize)]
pub struct CreateRoleDefinitionInput {
    pub name: String,
    pub description: Option<String>,
    pub permissions: Vec<String>,
}

/// POST /api/admin/role-definitions
pub async fn create_role_definition(
    state: State<AppState>,
    user: CurrentUser,
    Json(input): Json<CreateRoleDefinitionInput>,
) -> ApiResult<impl IntoResponse> { ... }

#[derive(Deserialize)]
pub struct UpdateRoleDefinitionInput {
    pub name: Option<String>,
    pub description: Option<String>,
    pub permissions: Option<Vec<String>>,
}

/// PATCH /api/admin/role-definitions/:id  (is_default=true 的仅允许改权限，不允许改名称/删除)
pub async fn update_role_definition(...) -> ApiResult<impl IntoResponse> { ... }

/// DELETE /api/admin/role-definitions/:id  (is_default=true 的禁止删除)
pub async fn delete_role_definition(...) -> ApiResult<impl IntoResponse> { ... }
```

> 完整实现参考 `handlers/llm_admin.rs` 的 CRUD 模式（find_by_id + ActiveModel + 错误处理）。

- [ ] **Step 2: 注册路由**

在 `lib.rs` 中：
```rust
.route("/admin/role-definitions", get(handlers::role_definitions::list_role_definitions).post(handlers::role_definitions::create_role_definition))
.route("/admin/role-definitions/:id", patch(handlers::role_definitions::update_role_definition).delete(handlers::role_definitions::delete_role_definition))
```

在 `handlers/mod.rs` 中加：
```rust
pub mod role_definitions;
```

- [ ] **Step 3: 后端自验**

```bash
cd backend && cargo check
```

- [ ] **Step 4: Commit**

```bash
git add backend/src/handlers/role_definitions.rs backend/src/lib.rs backend/src/handlers/mod.rs
git commit -m "feat(iter/20): 角色定义 CRUD 接口——列表/创建/编辑/删除"
```

### Task 3.4: 后端 — 项目角色覆盖接口 + 成员接口适配

**Files:**
- Create: `backend/src/handlers/project_roles.rs`
- Modify: `backend/src/handlers/members.rs`
- Modify: `backend/src/handlers/projects.rs`
- Modify: `backend/src/lib.rs`

**Interfaces:**
- Consumes: `ensure_perm` (Task 3.2)
- Produces: `GET/PUT /api/projects/:id/role-overrides`, 成员角色字段从 string → role_definition_id

- [ ] **Step 1: handlers/project_roles.rs**

```rust
/// GET /api/projects/:id/role-overrides — 列出项目所有角色覆盖
/// PUT /api/projects/:id/role-overrides/:role_def_id — 设置/更新覆盖
/// DELETE /api/projects/:id/role-overrides/:role_def_id — 重置为模板
```

实现模式同 Task 3.3，权限检查用 `ensure_perm(db, project_id, &user, "project.manage_roles")`。

- [ ] **Step 2: 适配 members.rs**

在 `add_member` handler 中，入参从 `role: String` 改为 `role_definition_id: i64`；`update_member` 同理。

`list_members` 响应中新增 `role_definition_id` 字段，同时保留 `role` 字段向后兼容。

- [ ] **Step 3: 适配 projects.rs**

`ProjectSettings` 相关的 handler 加项目信息编辑（名称/描述）支持，用 `ensure_perm(..., "project.edit")`。

- [ ] **Step 4: 注册路由**

```rust
.route("/projects/:id/role-overrides", get(handlers::project_roles::list_overrides))
.route("/projects/:id/role-overrides/:role_def_id", put(handlers::project_roles::upsert_override).delete(handlers::project_roles::delete_override))
```

- [ ] **Step 5: 后端自验**

```bash
cd backend && cargo check && cargo test
```

- [ ] **Step 6: Commit**

```bash
git add backend/src/handlers/ backend/src/lib.rs
git commit -m "feat(iter/20): 项目角色覆盖接口 + 成员角色适配 role_definition_id"
```

### Task 3.5: 后端 — handler 批量迁移 ensure_role_in → ensure_perm

**Files:**
- Modify: `backend/src/handlers/work_items.rs`
- Modify: `backend/src/handlers/iterations.rs`
- Modify: `backend/src/handlers/documents.rs`
- Modify: `backend/src/handlers/test_cases.rs`
- Modify: `backend/src/handlers/drawings.rs`
- Modify: `backend/src/handlers/designs.rs`
- Modify: `backend/src/handlers/comments.rs`
- Modify: `backend/src/handlers/attachments.rs`
- Modify: `backend/src/handlers/repos.rs`
- Modify: `backend/src/handlers/pulls.rs`
- Modify: `backend/src/handlers/releases.rs`
- Modify: `backend/src/handlers/branch_protection.rs`
- Modify: `backend/src/handlers/work_items_review.rs`
- Modify: `backend/src/handlers/test_cases_review.rs`

**Interfaces:**
- Consumes: `ensure_perm` (Task 3.2), `perms::*` (Task 3.1)

- [ ] **Step 1~14: 逐个 handler 替换**

对每个 handler，将原有的 `ensure_role_in(&db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ...])` 替换为语义化权限点。

示例（`handlers/work_items.rs` 创建 Story）：
```rust
// 旧：
ensure_role_in(&db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_PO]).await?;
// 新：
ensure_perm(&db, project_id, &user, perms::WORK_ITEM_CREATE_STORY).await?;
```

示例（`handlers/documents.rs` 创建文档）：
```rust
// 旧：
ensure_role_in(&db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA, ROLE_PO]).await?;
// 新：
ensure_perm(&db, project_id, &user, perms::DOCUMENT_CREATE).await?;
```

> **注意：** `ensure_perm` 内部会处理 super_admin 穿透，所以不需要保留 `if user.is_super_admin()` 的显式检查。原有 handler 中如果有显式的 super_admin 检查，保留也可，但不再必须。

- [ ] **Step 15: 后端自验**

```bash
cd backend && cargo check && cargo test
```

- [ ] **Step 16: Commit**

```bash
git add backend/src/handlers/
git commit -m "feat(iter/20): handler 权限检查迁移到 ensure_perm 语义化权限点"
```

### Task 3.6: 前端 — 组织角色模板管理页

**Files:**
- Create: `apps/admin/src/views/admin/RoleManagement.vue`
- Create: `apps/admin/src/api/roles.ts`
- Modify: `apps/admin/src/router/index.ts`

- [ ] **Step 1: api/roles.ts**

```typescript
import client from './client'

export interface RoleDefinition {
  id: number
  org_id: number
  name: string
  description: string
  is_default: boolean
  permissions: string[]
  created_at: string
  updated_at: string
}

export async function listRoleDefinitions(): Promise<RoleDefinition[]> {
  const { data } = await client.get('/admin/role-definitions')
  return data
}

export async function createRoleDefinition(input: {
  name: string; description?: string; permissions: string[]
}): Promise<RoleDefinition> {
  const { data } = await client.post('/admin/role-definitions', input)
  return data
}

export async function updateRoleDefinition(id: number, input: {
  name?: string; description?: string; permissions?: string[]
}): Promise<RoleDefinition> {
  const { data } = await client.patch(`/admin/role-definitions/${id}`, input)
  return data
}

export async function deleteRoleDefinition(id: number): Promise<void> {
  await client.delete(`/admin/role-definitions/${id}`)
}

// 权限点分组（用于 UI 渲染）
export const PERMISSION_GROUPS = [
  { key: 'project', label: '项目管理', perms: ['project.edit', 'project.archive', 'project.manage_members', 'project.manage_roles'] },
  { key: 'work_item', label: '工作项', perms: ['work_item.create_story', 'work_item.create_task', 'work_item.create_bug', 'work_item.edit', 'work_item.delete', 'work_item.transition', 'work_item.review'] },
  { key: 'iteration', label: '迭代', perms: ['iteration.create', 'iteration.edit', 'iteration.delete'] },
  { key: 'document', label: '文档', perms: ['document.create', 'document.edit', 'document.delete', 'document.manage'] },
  { key: 'test_case', label: '测试用例', perms: ['test_case.create', 'test_case.edit', 'test_case.delete', 'test_case.review'] },
  { key: 'drawing', label: '画板', perms: ['drawing.create', 'drawing.edit', 'drawing.delete'] },
  { key: 'design', label: '设计', perms: ['design.create', 'design.edit', 'design.delete', 'design.ai_access'] },
  { key: 'repo', label: '代码仓库', perms: ['repo.create', 'repo.manage', 'repo.push', 'repo.create_pr', 'repo.review_pr', 'repo.merge_pr', 'repo.manage_branches', 'repo.create_release'] },
  { key: 'comment', label: '评论', perms: ['comment.create', 'comment.manage'] },
  { key: 'attachment', label: '附件', perms: ['attachment.upload', 'attachment.delete'] },
]

export const PERMISSION_LABELS: Record<string, string> = {
  'project.edit': '编辑项目信息',
  'project.archive': '归档/删除项目',
  'project.manage_members': '管理成员',
  'project.manage_roles': '配置角色权限',
  // ... 其余权限点中文标签
}
```

- [ ] **Step 2: RoleManagement.vue**

参考 `UserManagement.vue` 的布局模式：
- 卡片列表展示角色（默认角色有 🔒 图标）
- 点击角色 → 右侧展开权限编辑面板（分组折叠 + checkbox）
- "新建角色"按钮 → Dialog
- 保存时调 `updateRoleDefinition`

> 具体模板代码量较大，参考项目现有的 reka-ui 组件库（@/ui）风格。

- [ ] **Step 3: 注册路由**

```typescript
// router/index.ts
{ path: 'settings/roles', name: 'settings-roles', component: () => import('@/views/admin/RoleManagement.vue'), meta: { requiresSuperAdmin: true } }
```

- [ ] **Step 4: 侧栏菜单加入口**

在 `DefaultLayout.vue` 的 `NAV_ITEMS` 中，系统配置子菜单加：
```typescript
{ path: '/settings/roles', label: '角色权限', icon: Shield }
```

- [ ] **Step 5: 自验**

```bash
cd apps/admin && pnpm type-check && pnpm lint
```

- [ ] **Step 6: Commit**

```bash
git add apps/admin/src/api/roles.ts apps/admin/src/views/admin/RoleManagement.vue apps/admin/src/router/index.ts apps/admin/src/layouts/DefaultLayout.vue
git commit -m "feat(iter/20): 组织角色模板管理页——新建/编辑/删除角色+权限矩阵勾选"
```

### Task 3.7: 前端 — 项目设置页改造 + 成员管理适配

**Files:**
- Modify: `apps/admin/src/views/project/ProjectSettings.vue`
- Modify: `apps/admin/src/views/project/ProjectMembers.vue`
- Create/Modify: `apps/admin/src/api/projects.ts` (加 settings 相关 API)

- [ ] **Step 1: ProjectSettings 三段式改造**

将现有 WIP/DoD 两个字段扩展为：
1. 基本信息区（名称/描述/Key，可编辑）
2. 角色权限区（项目角色列表 + 覆盖面板 + 重置按钮）
3. 危险操作区（归档/删除，仅 owner）

参考项目已有的 `@/ui` 组件（Card/Section/Button/Dialog）。

- [ ] **Step 2: ProjectMembers 角色下拉动态化**

将 `ROLE_LABELS` 从静态映射改为调 `listRoleDefinitions` 动态加载。
角色 `Select` 组件的 `options` 改为 computed。

覆盖过的角色旁边加橙色小圆点标记。

- [ ] **Step 3: 自验**

```bash
cd apps/admin && pnpm type-check && pnpm lint
```

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/views/project/ProjectSettings.vue apps/admin/src/views/project/ProjectMembers.vue apps/admin/src/api/projects.ts
git commit -m "feat(iter/20): 项目设置三段式改造 + 成员角色下拉动态加载"
```

---

# 第四段：SaaS 多租户（#4）

**重全栈，约 4-6 小时。依赖 #3 的角色体系（新建组织时自动创建默认角色）。**

### Task 4.1: 后端 — organizations 表扩展 + organization_members / invites 实体

**Files:**
- Modify: `backend/src/entity/organization.rs`
- Create: `backend/src/entity/organization_member.rs`
- Create: `backend/src/entity/organization_invite.rs`
- Modify: `backend/src/entity/mod.rs`
- Modify: `backend/src/bootstrap.rs`

- [ ] **Step 1: organization 实体加 slug + join_policy**

在 `Model` 中加：
```rust
pub slug: String,
pub join_policy: String,  // "open" | "invite"
```

- [ ] **Step 2: 创建 organization_member 实体**

```rust
// entity/organization_member.rs
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "organization_members")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub org_role: String,  // "org_admin" | "member"
    pub joined_at: DateTime<FixedOffset>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

pub const ORG_ROLE_ADMIN: &str = "org_admin";
pub const ORG_ROLE_MEMBER: &str = "member";
```

- [ ] **Step 3: 创建 organization_invite 实体**

```rust
#[sea_orm(table_name = "organization_invites")]
pub struct Model {
    pub id: i64,
    pub org_id: i64,
    pub code: String,
    pub created_by: i64,
    pub expires_at: Option<DateTime<FixedOffset>>,
    pub max_uses: Option<i32>,
    pub use_count: i32,
    pub created_at: DateTime<FixedOffset>,
}
```

- [ ] **Step 4: 迁移 + 种子**

PR_MIGRATIONS 追加：
```rust
("iter/20_org_slug", "ALTER TABLE organizations ADD COLUMN IF NOT EXISTS slug VARCHAR"),
("iter/20_org_join_policy", "ALTER TABLE organizations ADD COLUMN IF NOT EXISTS join_policy VARCHAR NOT NULL DEFAULT 'invite'"),
("iter/20_org_members", "CREATE TABLE IF NOT EXISTS organization_members (...)"),
("iter/20_org_invites", "CREATE TABLE IF NOT EXISTS organization_invites (...)"),
```

种子：更新默认组织 name/slug，为现有用户创建 organization_members 记录。

- [ ] **Step 5: 后端自验**

```bash
cd backend && cargo check
```

- [ ] **Step 6: Commit**

```bash
git add backend/src/entity/ backend/src/bootstrap.rs
git commit -m "feat(iter/20): 组织扩展 slug/join_policy + organization_members/invites 实体+迁移"
```

### Task 4.2: 后端 — JWT + CurrentUser 改造 + 注册/切换接口

**Files:**
- Modify: `backend/src/auth/jwt.rs`
- Modify: `backend/src/auth/middleware.rs`
- Modify: `backend/src/handlers/auth.rs`
- Create: `backend/src/handlers/organizations.rs`
- Modify: `backend/src/lib.rs`

- [ ] **Step 1: JWT Claims 加 org_id**

```rust
// jwt.rs
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub org_id: i64,  // NEW
    pub exp: i64,
    pub iat: i64,
}

pub fn issue(user_id: i64, username: &str, org_id: i64, secret: &str, expiry_hours: i64) -> anyhow::Result<String> {
    // ... 编码时加入 org_id
}
```

- [ ] **Step 2: CurrentUser 从 JWT 读 org_id**

```rust
// middleware.rs — CurrentUser 构造
let claims: Claims = jwt::verify_token(token, &config.jwt_secret)?;
let user = /* 查 DB */;
Ok(CurrentUser {
    id: user.id,
    username: user.username,
    system_role: user.system_role,
    org_id: claims.org_id,  // 从 JWT 直接取，不再查 DB
})
```

- [ ] **Step 3: 注册改造**

入参加 `org_mode: "create" | "join"`，按模式分流：
- `create` → 建 org → 建 user → `organization_members(org_admin)` → seed 6 默认角色 → 签发含 org_id 的 JWT
- `join` + `invite_code` → 验证邀请码 → 建 user（org 从邀请码推断）→ `organization_members(member)` → 签发 JWT

- [ ] **Step 4: POST /auth/switch-org**

```rust
// handlers/auth.rs
pub async fn switch_org(
    state: State<AppState>,
    user: CurrentUser,
    Json(input): Json<SwitchOrgInput>,
) -> ApiResult<impl IntoResponse> {
    // 验证用户属于该组织
    let _membership = OrganizationMemberEntity::find()
        .filter(column!(OrgId).eq(input.org_id))
        .filter(column!(UserId).eq(user.id))
        .one(&state.db).await?
        .ok_or(ApiError::Forbidden("不属于该组织".into()))?;

    let new_token = jwt::issue(user.id, &user.username, input.org_id, &state.config.jwt_secret, 72)?;
    Ok(Json(json!({ "token": new_token, "org_id": input.org_id })))
}
```

- [ ] **Step 5: handlers/organizations.rs**

实现 CRUD：
- `GET /organizations` → 用户的组织列表
- `POST /organizations` → 创建组织（用户自动成 org_admin）
- `PATCH /organizations/:id` → 更新设置（org_admin）
- `GET /organizations/:id/members` → 成员列表（org_admin）
- `DELETE /organizations/:id/members/:user_id` → 移除（org_admin）
- `POST /organizations/:id/invites` → 生成邀请码
- `GET /organizations/:id/invites` → 列出
- `DELETE /organizations/:id/invites/:invite_id` → 吊销
- `POST /organizations/join` → 凭邀请码加入

- [ ] **Step 6: 清理硬编码 org_id=1**

- `handlers/auth.rs` register: `org_id: Set(1)` → 移除（注册时动态）
- `handlers/auth.rs` `registration_enabled`: 改为接受 org_id 参数或从上下文取
- `handlers/bugs.rs`: `org_id: 1` → `user.org_id`
- 测试 seed 函数：参数注入

- [ ] **Step 7: 后端自验**

```bash
cd backend && cargo check && cargo test
```

- [ ] **Step 8: Commit**

```bash
git add backend/src/
git commit -m "feat(iter/20): JWT 含 org_id + 注册/切换组织 + 组织 CRUD + 清理硬编码"
```

### Task 4.3: 前端 — auth store 组织切换 + 注册页改造

**Files:**
- Modify: `apps/admin/src/stores/auth.ts`
- Create: `apps/admin/src/api/organizations.ts`
- Modify: `apps/admin/src/views/auth/Register.vue`

- [ ] **Step 1: api/organizations.ts**

```typescript
import client from './client'

export interface Organization {
  id: number; name: string; slug: string; join_policy: 'open' | 'invite'
  org_role: 'org_admin' | 'member'
}

export async function listOrganizations(): Promise<Organization[]> {
  const { data } = await client.get('/organizations')
  return data
}

export async function createOrganization(input: { name: string; slug: string }): Promise<Organization> {
  const { data } = await client.post('/organizations', input)
  return data
}

export async function switchOrganization(orgId: number): Promise<{ token: string; org_id: number }> {
  const { data } = await client.post('/auth/switch-org', { org_id: orgId })
  return data
}
// ... invites / join / members / update
```

- [ ] **Step 2: auth store 加组织状态**

```typescript
// stores/auth.ts 新增
const organizations = ref<Organization[]>([])
const currentOrgId = ref<number | null>(null)
const currentOrg = computed(() => organizations.value.find(o => o.id === currentOrgId.value) ?? null)

async function fetchOrganizations() {
  organizations.value = await listOrganizations()
  // 推断当前 org（从 token 或首次加载）
  if (!currentOrgId.value && organizations.value.length > 0) {
    currentOrgId.value = organizations.value[0].id
  }
}

async function switchOrg(orgId: number) {
  const result = await switchOrganization(orgId)
  localStorage.setItem(TOKEN_KEY, result.token)
  // 重新加载用户信息 + 刷新应用状态
  await fetchMe()
  currentOrgId.value = result.org_id
  // 刷新项目列表等
}
```

- [ ] **Step 3: Register.vue 改造**

添加步骤选择：
- 第一屏：两个大卡片 "创建新团队" / "加入已有团队"
- "创建新团队" → 现有表单 + 组织名称输入
- "加入已有团队" → 现有表单 + 邀请码输入

- [ ] **Step 4: 自验**

```bash
cd apps/admin && pnpm type-check && pnpm lint
```

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/stores/auth.ts apps/admin/src/api/organizations.ts apps/admin/src/views/auth/Register.vue
git commit -m "feat(iter/20): auth store 组织切换 + 注册页团队创建/加入模式"
```

### Task 4.4: 前端 — 顶栏组织切换器 + 组织管理页

**Files:**
- Modify: `apps/admin/src/layouts/DefaultLayout.vue`
- Create: `apps/admin/src/views/admin/OrganizationSettings.vue`
- Modify: `apps/admin/src/router/index.ts`

- [ ] **Step 1: 顶栏组织切换器**

在 `DefaultLayout.vue` 的顶栏，用户名左侧加：
```html
<div class="org-switcher">
  <button @click="orgMenuOpen = !orgMenuOpen">
    <Building2 :size="16" />
    <span>{{ currentOrg?.name ?? '选择组织' }}</span>
    <ChevronDown :size="14" />
  </button>
  <div v-if="orgMenuOpen" class="org-dropdown">
    <div v-for="org in auth.organizations" :key="org.id"
         :class="{ active: org.id === auth.currentOrgId }"
         @click="auth.switchOrg(org.id); orgMenuOpen = false">
      {{ org.name }}
      <Check v-if="org.id === auth.currentOrgId" :size="14" />
    </div>
    <hr />
    <button @click="router.push('/settings/organization?action=create')">
      + 创建新组织
    </button>
  </div>
</div>
```

- [ ] **Step 2: OrganizationSettings.vue**

组织管理页（`/settings/organization`），org_admin 可见：
- 基本信息编辑
- 加入策略切换（开放/邀请）
- 邀请码管理（列表/生成/吊销/复制）
- 成员列表（移除成员）

- [ ] **Step 3: 注册路由**

```typescript
{ path: 'settings/organization', name: 'settings-organization', component: () => import('@/views/admin/OrganizationSettings.vue') }
```

- [ ] **Step 4: 自验**

```bash
cd apps/admin && pnpm type-check && pnpm lint
```

- [ ] **Step 5: Commit**

```bash
git add apps/admin/src/layouts/DefaultLayout.vue apps/admin/src/views/admin/OrganizationSettings.vue apps/admin/src/router/index.ts
git commit -m "feat(iter/20): 顶栏组织切换器 + 组织管理页（邀请码/成员/设置）"
```

---

## 验证总清单

- [ ] `cargo check` — 后端编译通过
- [ ] `cargo test` — 后端所有测试绿
- [ ] `pnpm type-check` — 前端类型检查通过
- [ ] `pnpm lint` — 前端 ESLint 通过
- [ ] 浏览器验收 #1~#4 全部验收清单项
