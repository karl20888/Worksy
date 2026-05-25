# Worksy 敏捷工作流改造设计稿（M6 + M7）

> 把"工作项的玩具流水线"升级成"真实敏捷团队的协作工具链"。
>
> 范围：任务流程内核改造 + 测试/运维产出物落地 + 文档与工作项强绑定 + 用户主要职能。
>
> 里程碑：M6 流程内核（2026-05 末完成），M7 产出物补全（2026-06 完成）。

---

## 1. 背景与目标

### 1.1 现状评估

Worksy 当前是一个"工作项三件套（需求/任务/Bug）+ 4 状态机统一拖看板"的简化模型，对真实敏捷团队的工作流而言存在 4 个核心缺口：

| 缺口 | 现状 | 真实需求 |
|---|---|---|
| **任务职能不分** | 所有 task 平铺，没有研发/测试/运维区分 | 同一需求下要分别建研发任务、测试任务、运维任务，各自有不同产出物与状态 |
| **状态机一刀切** | `backlog/doing/reviewing/done` 4 状态，需求、任务、Bug 共用 | Bug 有独立工作流（确认→修复→复测→通过/打回），需求有独立工作流（草稿→就绪→实施→验收），任务有独立工作流（待办→进行→评审→完成） |
| **测试与运维产出物缺失** | 没有测试用例（test case）、没有部署记录（deployment） | 测试同学产出测试用例并按迭代执行；运维同学产出部署记录并按环境追踪 |
| **文档悬空** | documents 表与 work_items 完全平行，需求文档与需求工作项无任何强绑定 | 一条需求应当能挂一份或多份需求文档（PRD/评审纪要），点开需求直接看到 |

### 1.2 目标

让"产品建需求→开发/测试/运维分别建任务→测试产用例→开发收 Bug→测试复测"这套真实链路在 Worksy 里能完整跑通，所有人对自己手头的事一目了然，老板在驾驶舱能看到分职能的进度切片。

### 1.3 非目标（YAGNI）

- 不做工作流可配置（状态机硬编码在代码里，不引入 workflow 表）
- 不做自定义字段（仅在 work_items.extras JSONB 内承载类型特定字段）
- 不做多租户 UI（org_id 仍只用 1 条种子记录）
- 不做实时协作编辑（文档仍是单人保存覆盖）
- 不做钉钉/飞书/SSO 集成
- 不做测试用例的数据库版本树（沿用 update 直接覆盖，重要变更靠 audit_log）

---

## 2. 决策摘要（已与用户确认）

1. **改造范围**：全量铺开（M6+M7 两个里程碑）
2. **状态机分化**：按工作项类型完全独立
3. **测试用例形态**：独立表 `test_cases` + `test_case_executions`

---

## 3. 数据模型变更

### 3.1 现有表的字段增量

#### 3.1.1 `work_items` 加 `discipline`

```sql
ALTER TABLE work_items ADD COLUMN IF NOT EXISTS discipline TEXT;
```

- 仅 `type='task'` 时有意义；其他类型保留 NULL
- 取值：`dev | qa | ops | design | other`
- 后端校验：创建 task 时若 payload 未传 discipline，按 reporter 的 `primary_discipline` 自动填；仍为空时落 `other`

#### 3.1.2 `users` 加 `primary_discipline`

```sql
ALTER TABLE users ADD COLUMN IF NOT EXISTS primary_discipline TEXT;
```

- 取值：`dev | qa | ops | design | po | pm`（注意比 task.discipline 多了 po/pm，因为用户层覆盖产品/项目经理）
- 可空，老用户保持 NULL，UI 用默认头像角标兜底
- 注册流程加一个非必填的下拉；个人资料页能改

#### 3.1.3 `documents` 加 `work_item_id`

```sql
ALTER TABLE documents ADD COLUMN IF NOT EXISTS work_item_id BIGINT;
CREATE INDEX IF NOT EXISTS idx_documents_work_item_id ON documents(work_item_id) WHERE work_item_id IS NOT NULL;
```

- 可空：兼容老的"项目知识库"类文档
- 当文档绑定到 work_item 时，文档详情/列表展示一个跳转回工作项的胶囊
- 仅 `requirement` 类型的工作项允许被绑定（在 handler 里校验）

#### 3.1.4 `work_items` 加 Bug 工作流必填字段标记

不新增列，但在 Bug `confirmed` 起的状态强制要求：
- `estimate_hours IS NOT NULL`
- `start_date IS NOT NULL`
- `due_date IS NOT NULL`

约束在 handler 里实现，schema 不动。

### 3.2 新增表

#### 3.2.1 `test_cases`

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | 主键 |
| org_id | BIGINT NOT NULL | 多租户预留，默认 1 |
| project_id | BIGINT NOT NULL | 项目反范式 |
| requirement_id | BIGINT NULL | 关联的需求工作项（type=requirement） |
| iteration_id | BIGINT NULL | 关联的迭代（用例可挂迭代，也可独立维护用例库） |
| title | VARCHAR(200) NOT NULL | 用例标题 |
| preconditions | TEXT NULL | 前置条件（Markdown） |
| steps | TEXT NOT NULL | 测试步骤（Markdown，编号或自由文本） |
| expected | TEXT NOT NULL | 期望结果 |
| priority | TEXT NOT NULL DEFAULT 'p2' | p0/p1/p2/p3 |
| status | TEXT NOT NULL DEFAULT 'draft' | `draft | active | deprecated` |
| tags | JSONB NULL | 标签数组（["登录","回归"] 类） |
| author_id | BIGINT NOT NULL | 作者 |
| created_at / updated_at / deleted_at | timestamptz | 标准三件套 |

索引：`(project_id, status)`、`(requirement_id)`、`(iteration_id)`。

#### 3.2.2 `test_case_executions`

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| test_case_id | BIGINT NOT NULL | 用例 |
| iteration_id | BIGINT NOT NULL | 每次执行必须落在一个迭代里 |
| executor_id | BIGINT NOT NULL | 执行人 |
| result | TEXT NOT NULL | `passed | failed | blocked | skipped` |
| actual_result | TEXT NULL | 实际结果（Markdown） |
| linked_bug_id | BIGINT NULL | 一键转 Bug 时回填 |
| executed_at | timestamptz NOT NULL | |
| notes | TEXT NULL | 备注 |
| created_at | timestamptz NOT NULL | 等价 executed_at，保留以便未来扩展 |

索引：`(test_case_id)`、`(iteration_id, result)`。

> **简化决策**：执行记录只增不改，不做软删；纠错让用户重新执行。

#### 3.2.3 `deployments`

| 字段 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL | |
| project_id | BIGINT NOT NULL | |
| iteration_id | BIGINT NULL | 可选关联迭代 |
| env | TEXT NOT NULL | `dev | staging | prod` |
| version | VARCHAR(100) NOT NULL | 版本号（自由文本：v1.2.3 / 提交 SHA / 日期戳都允许） |
| status | TEXT NOT NULL | `planned | running | succeeded | failed | rolled_back` |
| started_at | timestamptz NULL | running 时回填 |
| finished_at | timestamptz NULL | succeeded/failed/rolled_back 时回填 |
| operator_id | BIGINT NOT NULL | 主责运维 |
| changelog | TEXT NULL | 变更日志（Markdown） |
| notes | TEXT NULL | 备注 |
| created_at / updated_at / deleted_at | timestamptz | 软删 |

索引：`(project_id, env, status)`、`(iteration_id)`。

### 3.3 删除的表 / 字段

无删除。所有变更走 ADD COLUMN IF NOT EXISTS + CREATE TABLE IF NOT EXISTS，老库幂等。

---

## 4. 类型化状态机

### 4.1 Requirement 状态机

```
drafting ──→ ready ──→ in_progress ──→ verifying ──→ accepted
   │           │            │              │
   └───────────┴────────────┴──────────────┴────→ cancelled
```

| 状态 | 含义 | 进入条件 |
|---|---|---|
| `drafting` | 草稿，PRD 还在写 | 默认初始状态 |
| `ready` | DoR 已满足，可以拆任务进迭代 | 强制要求至少 1 篇关联 `documents` 文档；前端在转状态时校验 |
| `in_progress` | 至少有一个子任务进入 in_progress | 由子任务状态变更触发自动推（也支持手动推） |
| `verifying` | 所有子任务 done，PO 待验收 | 由"所有子任务完成"自动推（也支持手动推） |
| `accepted` | PO 已验收，DoD 已满足 | 强制 DoD checklist 全勾（沿用现有逻辑） |
| `cancelled` | 取消 | 任意状态可取消 |

**自动推进规则**：

- 子任务首次进入 `in_progress` 时，若父需求处于 `ready`，自动推到 `in_progress`
- 所有子任务都进入 `done`/`cancelled` 时，若父需求处于 `in_progress`，自动推到 `verifying`
- 这些推进通过 `services/workflow.rs` 新建的 `requirement_auto_advance` 函数实现，事务内执行，失败不阻塞主流程（写 audit_log 记一笔异常）

### 4.2 Task 状态机

```
todo ──→ in_progress ──→ review ──→ done
  │          │             │
  └──────────┴─────────────┴────→ cancelled
```

| 状态 | 含义 | 关键约束 |
|---|---|---|
| `todo` | 待办，已分配（或未分配） | 默认 |
| `in_progress` | 做中 | discipline=qa 的任务进入时要求至少有 1 条关联 test_case（软提示，不阻塞） |
| `review` | 等待评审/合并/转测 | dev 任务：等代码评审；qa 任务：等测试报告复核 |
| `done` | 完成 | DoD checklist 必须全勾（沿用） |
| `cancelled` | 取消 | |

### 4.3 Bug 状态机（核心改造）

```
new ──→ confirmed ──→ fixing ──→ resolved ──→ verifying ──→ closed
        ↑   ↓          ↓           ↑            │
        │   │          │           │            ↓
        └── │ ─────────┘           └────── reopened (回到 confirmed)
            │
            ↓
        rejected (终态)
```

| 状态 | 含义 | 进入约束 |
|---|---|---|
| `new` | 测试/任意人刚提的 Bug | 默认 |
| `confirmed` | 开发已认领并评估 | **强制 `estimate_hours + start_date + due_date` 全部非空** |
| `fixing` | 开发修复中 | |
| `resolved` | 开发已修复，待测试复测 | **强制 `assignee_id` 仍是修复人**，自动通知 reporter |
| `verifying` | 测试复测中 | 自动指派 assignee=reporter（默认提 Bug 的人就是要复测的人）|
| `closed` | 复测通过，关闭 | |
| `reopened` | 复测未通过，打回 | 回到 `confirmed`；记录 reopen 次数到 extras.reopen_count |
| `rejected` | 开发拒绝（误报/无法复现） | 任意状态可推，需要 reason 填到 extras.rejected_reason |

### 4.4 状态机校验代码组织

- `entity/work_item.rs` 重构状态常量为按类型分组：

```rust
pub mod status_requirement {
    pub const DRAFTING: &str = "drafting";
    pub const READY: &str = "ready";
    pub const IN_PROGRESS: &str = "in_progress";
    pub const VERIFYING: &str = "verifying";
    pub const ACCEPTED: &str = "accepted";
    pub const CANCELLED: &str = "cancelled";
    pub const ALL: &[&str] = &[DRAFTING, READY, IN_PROGRESS, VERIFYING, ACCEPTED, CANCELLED];
    pub fn transitions(from: &str) -> &'static [&'static str] { ... }
}
// 同理 status_task / status_bug
```

- 新增 `services/workflow.rs`：

```rust
pub fn allowed_next(wi_type: &str, from: &str) -> &'static [&'static str];
pub fn validate_transition(wi_type: &str, from: &str, to: &str) -> Result<(), ApiError>;
pub fn validate_status_constraints(
    wi_type: &str,
    new_status: &str,
    model: &work_item::Model,
    patch: &UpdateWorkItemPayload,
) -> Result<(), ApiError>;
```

- `handlers/work_items.rs` 的 `update_work_item` 在 status 变化时统一调用 `workflow::validate_transition` + `validate_status_constraints`
- 老 4 状态机（backlog/doing/reviewing/done）从代码里移除，但**数据迁移**会把历史值统一映射到新状态机（见 §6 数据迁移）

---

## 5. 后端 API 变更

### 5.1 现有 API 行为调整

| 路径 | 行为变化 |
|---|---|
| `POST /api/projects/:id/work-items` | 创建 task 时接收新 `discipline` 字段；type=task 时若 discipline 缺失按 reporter.primary_discipline 兜底 |
| `PATCH /api/work-items/:id` | status 变更走 workflow validate；Bug 转 confirmed 时校验 estimate/start/due 必填；Bug 转 resolved 时校验 assignee 仍是修复人 |
| `GET /api/projects/:id/work-items` | 新增 `discipline=` query 参数支持过滤 |
| `POST /api/projects/:id/work-items` | type=requirement + `with_doc=true` 时同步建一篇空白 documents 记录并自动绑定 |
| 所有工作项创建/更新通知 | Bug 状态变更通知改造（见 §7） |

### 5.2 新增 API

#### 5.2.1 测试用例

```
GET    /api/projects/:id/test-cases?requirement_id=&iteration_id=&status=&q=
POST   /api/projects/:id/test-cases
GET    /api/test-cases/:id
PATCH  /api/test-cases/:id
DELETE /api/test-cases/:id
POST   /api/test-cases/:id/executions          # 提交一次执行
GET    /api/test-cases/:id/executions          # 执行历史
GET    /api/iterations/:id/test-runs           # 迭代下所有用例执行聚合（通过率统计）
POST   /api/test-case-executions/:id/raise-bug # 一键提 Bug：返回新建的 work_item
```

**raise-bug 行为**：

- 仅 `result=failed` 的 execution 可以提
- 自动构造 Bug 工作项：
  - `type='bug'`, `status='new'`, `reporter_id=executor_id`
  - title = `[用例#{case.id}] {case.title}`
  - description（Markdown）= 自动拼接 用例标题 / 步骤 / 期望 / 实际
  - extras.linked_test_case_id = test_case.id
  - 自动加 `work_item_links` 关联到 `requirement_id`（如果用例挂了需求）：kind='relates_to'
- 回填 `test_case_executions.linked_bug_id`

#### 5.2.2 部署记录

```
GET    /api/projects/:id/deployments?env=&status=&iteration_id=
POST   /api/projects/:id/deployments
GET    /api/deployments/:id
PATCH  /api/deployments/:id
DELETE /api/deployments/:id
```

- 创建权限：项目角色 `owner / pm / ops`（新增 ops 角色检查通过 project_member.role='ops' 来识别——见 §5.3）
- 状态推进无强约束（运维同学按实际情况推 planned/running/succeeded/failed/rolled_back）

#### 5.2.3 用户主要职能

```
PATCH /api/auth/me                  # 个人资料更新，body 含 primary_discipline + display_name
GET   /api/users?discipline=dev     # 现有 /api/users 支持职能过滤
```

### 5.3 权限调整

#### 5.3.1 项目角色扩展

`project_member.role` 增加 `ops` 角色：

```
owner | pm | dev | qa | po | ops | guest
```

- 老数据兼容：现有项目成员保持原角色不动
- bootstrap 迁移：无（新角色仅在新建/编辑成员时使用）

#### 5.3.2 权限矩阵

| 操作 | 允许角色 |
|---|---|
| 创建/编辑/转状态 requirement | owner / pm / po |
| 创建/编辑/转状态 task | owner / pm / dev / qa / ops（按 discipline 自动判定主责） |
| 创建 Bug | owner / pm / dev / qa（任何项目成员都能提 Bug，guest 除外） |
| 转 Bug `new → confirmed/rejected` | owner / pm / dev（默认是 assignee；assignee 为空时项目内 dev 都可拾取） |
| 转 Bug `verifying → closed/reopened` | owner / pm / qa（默认是 reporter） |
| 创建/编辑 test_case | owner / pm / qa |
| 提交 test_case_execution | owner / pm / qa |
| 创建/编辑 deployment | owner / pm / ops |

实现：`auth/project_role.rs` 增加 `ROLE_OPS` 常量，handler 内 `ensure_role_in` 调用列表加上对应组合。

---

## 6. 数据迁移策略

### 6.1 状态值迁移

历史 work_items 的 4 个状态值映射到新状态机：

| 旧 status | type=requirement | type=task | type=bug |
|---|---|---|---|
| `backlog` | `drafting` | `todo` | `new` |
| `doing` | `in_progress` | `in_progress` | `fixing` |
| `reviewing` | `verifying` | `review` | `verifying` |
| `done` | `accepted` | `done` | `closed` |

实现：在 `bootstrap::apply_migrations` 内追加 3 条 UPDATE SQL，使用 `WHERE status IN (...)` 兜底，幂等执行（再次启动时不会反复改）。

### 6.2 字段兜底

- `users.primary_discipline`：NULL 不动
- `work_items.discipline`：所有历史 task 一律填 NULL（前端展示"未分类"）
- `documents.work_item_id`：NULL 不动
- `project_member.role='ops'`：无历史数据迁移，需要手动调整成员角色

### 6.3 老 4 状态机的 API 兼容

**不做向后兼容**：

- 老 API 返回的 status 字符串直接是新值
- 前端必须随后端一起升级
- 文档（CLAUDE.md / README.md）随发布一并更新

---

## 7. 通知规则

### 7.1 现有规则保留

- `work_item.assigned` — 被指派
- `work_item.status_changed` — 状态变更（通知 assignee）
- 文档评论 / @mention（沿用）

### 7.2 新增规则

| 事件 | 触发 | 接收人 | kind |
|---|---|---|---|
| Bug 提报 | type=bug 创建 + status=new | 项目内所有 dev 角色 + assignee（如果指定） | `bug.created` |
| Bug 确认 | bug `new → confirmed` | reporter | `bug.confirmed` |
| Bug 修复完成 | bug `fixing → resolved` | reporter（自动转为待复测人） | `bug.resolved` |
| Bug 打回 | bug `verifying → reopened` | assignee（修复人） | `bug.reopened` |
| Bug 拒绝 | bug `→ rejected` | reporter | `bug.rejected` |
| 需求验收 | requirement `verifying → accepted` | 所有关联子任务的 assignee | `requirement.accepted` |
| 测试用例失败转 Bug | raise-bug 成功 | 关联需求的 PO（如有） + Bug 的 assignee | `bug.from_test_case` |
| 部署完成 | deployment `running → succeeded/failed` | 当前迭代下所有 owner/pm | `deployment.finished` |

`entity/notification.rs` 内的 `KIND_*` 常量集合扩充。

### 7.3 "自己操作不通知自己"规则继续保留。

---

## 8. 前端 UI 变更

### 8.1 工作项弹窗（WorkItemDialog.vue）

- **类型切换驱动表单**：
  - requirement：显示"关联文档"区段（多选/新建），显示"子任务"面板
  - task：显示 discipline 下拉
  - bug：显示原有 severity/复现步骤，新增 reopen_count 只读展示，状态切到 confirmed 时弹窗校验"工时/计划开始/计划结束"必填
- **状态下拉按 type 动态渲染**：通过 `STATUS_META_BY_TYPE[type]` 查表
- **DoD 检查清单**继续沿用

### 8.2 看板（ProjectBoard.vue）

- 顶部 toolbar 增加：
  - **类型过滤**：全部/需求/任务/Bug（默认"全部"，每种 type 看到自己的列）
  - **职能过滤**（仅 task 类型时有效）：全部/dev/qa/ops/design
- 列定义按当前类型过滤切换：
  - 选了需求 → 6 列 drafting/ready/in_progress/verifying/accepted/cancelled
  - 选了任务 → 5 列 todo/in_progress/review/done/cancelled
  - 选了 Bug → 8 列（new/confirmed/fixing/resolved/verifying/closed/reopened/rejected），UI 上 reopened/rejected 折叠到右侧
  - 全部 → 维持简化的 5 列融合视图（按映射规则归并）

### 8.3 项目子路由扩展

```
/projects/:id/test-cases          新增
/projects/:id/deployments         新增
```

- ProjectLayout.vue 顶栏 Tab 加这两项
- ProjectIterations 详情下增加"测试运行"小卡片：通过率 / 失败数 / 阻塞数

### 8.4 需求详情扩展

WorkItemDialog 在 type=requirement 时增加 3 个 collapsible 区段：
- **关联文档**（多篇）：列表 + "建一篇新 PRD"按钮（一键调 POST /documents 并自动 work_item_id 绑定）
- **子任务**（来自 work_item_links.parent_of）：列表 + "在此需求下建任务"按钮
- **测试用例**（来自 test_cases.requirement_id）：通过率统计 + 跳测试用例 Tab

### 8.5 老板驾驶舱补强

- **职能切片**：overview 卡片增加"按职能负载"——每种 discipline 的进行中任务数 + 故事点
- **Bug 趋势**：bug 趋势图按状态而非简单的 created/closed 区分（堆叠柱状：new/confirmed/fixing/resolved/verifying/closed）
- **部署速度**：项目下展示最近 30 天部署成功率、回滚率

---

## 9. 关键文件改动清单

### 9.1 后端新增

- `entity/test_case.rs`
- `entity/test_case_execution.rs`
- `entity/deployment.rs`
- `handlers/test_cases.rs`
- `handlers/test_case_executions.rs`
- `handlers/deployments.rs`
- `services/workflow.rs`（状态机校验中心化）

### 9.2 后端改动

- `entity/work_item.rs`（状态常量按类型分组、加 discipline）
- `entity/user.rs`（加 primary_discipline）
- `entity/document.rs`（加 work_item_id）
- `entity/project_member.rs`（加 ROLE_OPS）
- `handlers/work_items.rs`（接 workflow + discipline + Bug 工作流约束 + 自动推进）
- `handlers/auth.rs`（PATCH /me 支持改 primary_discipline）
- `handlers/documents.rs`（创建时支持 work_item_id 参数 + 与 requirement 工作项的绑定校验）
- `bootstrap.rs`（注册新表 + 迁移 SQL）
- `handlers/mod.rs` + `main.rs`（挂新路由）
- `services/notify.rs`（新 kind 常量）

### 9.3 前端新增

- `apps/admin/src/api/testCases.ts`
- `apps/admin/src/api/testCaseExecutions.ts`
- `apps/admin/src/api/deployments.ts`
- `apps/admin/src/views/project/ProjectTestCases.vue`
- `apps/admin/src/views/project/ProjectDeployments.vue`
- `apps/admin/src/components/TestCaseDialog.vue`
- `apps/admin/src/components/TestCaseExecuteDialog.vue`
- `apps/admin/src/components/DeploymentDialog.vue`
- `apps/admin/src/components/RequirementDocsSection.vue`
- `apps/admin/src/components/RequirementSubTasksSection.vue`
- `apps/admin/src/components/DisciplineSelect.vue`

### 9.4 前端改动

- `WorkItemDialog.vue`（type 驱动表单、状态机切换、discipline、子任务/文档面板）
- `ProjectBoard.vue`（type/discipline 过滤、按类型动态列）
- `ProjectLayout.vue`（Tab 加测试用例 + 部署）
- `stores/project.ts`（缓存 test_cases / deployments）
- `api/workItems.ts`（type-aware status 元数据 STATUS_META_BY_TYPE）
- `api/users.ts`（PATCH /me 接口 + discipline 字段）

---

## 10. 里程碑切分

### 10.1 M6：流程内核（先做）

**目标**：3 种工作项的真实状态机能跑通，需求与文档绑上，用户能改主要职能。

包含：
- 状态机重构（§4）
- discipline 字段（§3.1.1）
- primary_discipline 字段（§3.1.2）
- documents.work_item_id（§3.1.3）+ 需求详情文档面板（§8.4 第 1 项）
- Bug 工作流强约束（§4.3）
- workflow service + handler 改造
- 通知规则 1-6 条：Bug 五件套（created/confirmed/resolved/reopened/rejected）+ requirement.accepted
- 数据迁移（§6）
- 前端 WorkItemDialog / ProjectBoard / 驾驶舱基础改造

**完成标志**：CLAUDE.md 列出的 M5 11 条必测路径全过 + 新增 6 条 Bug 工作流路径。

### 10.2 M7：产出物补全

**目标**：测试用例 + 部署记录两套产出物 + 一键转 Bug 跑通。

包含：
- test_cases / test_case_executions 表 + API + UI（§3.2.1/§3.2.2/§5.2.1/§8.3）
- deployments 表 + API + UI（§3.2.3/§5.2.2/§8.3）
- 一键转 Bug（§5.2.1 raise-bug）
- ROLE_OPS 角色（§5.3）
- 驾驶舱补强（§8.5 完整）
- 通知补齐（§7.2 第 7-8 条：bug.from_test_case + deployment.finished）

**完成标志**：从"产品建需求 → 开发建任务 → 测试建测试用例并执行失败 → 一键转 Bug → 开发确认并修复 → 测试复测通过 → 运维部署"完整链路一次性跑通，每步都有审计/通知/状态留痕。

---

## 11. 风险与权衡

| 风险 | 影响 | 缓解 |
|---|---|---|
| 状态机数据迁移把老数据搞乱 | 中 | 迁移 SQL 用 WHERE 精准匹配；上线前在本地复制一份生产数据干跑一遍 |
| 看板按类型分列让"全部"视图体验下降 | 中 | "全部"视图保留旧 5 列融合（todo/in_progress/review/done/cancelled），靠映射归并 |
| Bug 工作流强约束让老 Bug 卡住 | 低 | 历史 Bug 状态映射到 fixing/closed/verifying 时不强制回填工时（仅新转 confirmed 时强校验） |
| documents.work_item_id 跟现有"文档目录树"概念冲突 | 中 | 绑定到工作项的文档仍可在目录树里看到（parent_id 自由），work_item_id 只是额外的关联维度 |
| 用户主要职能未填导致推荐失效 | 低 | 推荐失败时回落到全员排序，不阻塞 |
| 一键转 Bug 自动创建工作项产生权限漏洞 | 中 | raise-bug handler 内显式 `ensure_role_in` 校验 reporter 在项目内且至少是 dev/qa |

---

## 12. 测试与验收路径（M6 + M7 共 17 条）

### M6 必测

1. 创建 requirement（drafting）→ 关联一篇 PRD → 推 ready 成功
2. 不关联文档直接推 drafting → ready 被拦截
3. requirement.ready 状态下建一个 dev task（自动 parent_of）
4. dev task 进入 in_progress → 父需求自动推 in_progress
5. 所有子任务 done → 父需求自动推 verifying
6. requirement.verifying → accepted 时 DoD 未勾选被拦截
7. dev 提 Bug（new）→ 自动通知 assignee
8. Bug `new → confirmed` 时未填工时被拦截
9. Bug `fixing → resolved` 自动通知 reporter
10. reporter 推 verifying → reopened，回到 confirmed 且 reopen_count + 1
11. 个人资料修改 primary_discipline，下次建任务时 assignee 推荐排序生效

### M7 必测

12. 创建测试用例（draft）→ 改 active 状态成功
13. 执行用例 → result=failed → 一键转 Bug 成功，新 Bug 关联到测试用例 + 需求
14. 迭代下测试运行视图通过率 = passed / (passed+failed+blocked) 计算正确
15. 创建 deployment（planned）→ 推 running → 推 succeeded 完整流程
16. ops 角色被赋予后能创建 deployment，dev 角色尝试创建被 403
17. 部署完成通知到当前迭代的 owner/pm

---

## 13. 附：CLAUDE.md 需同步更新的段落

- **已实现实体**：从 11 张表更新到 14 张表（+ test_cases / test_case_executions / deployments）
- **主要接口**：补 4 个新模块路径
- **里程碑状态**：补 M6 / M7
- **设计约定**：状态机不再"硬编码字符串通用"，改为"按工作项类型分组的硬编码常量"
- **项目角色**：从 6 种改为 7 种（加 ops）

---

> 这份设计稿覆盖了"任务流程、文档、用户"三大补足方向。下一步：用户审完之后，立即进入 writing-plans 把这份设计稿拆成可独立执行的实施计划（M6 一份，M7 一份）。
