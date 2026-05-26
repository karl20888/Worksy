# iter/2 设计稿 — 测试端能力增强

**版本**: v0.1 · **日期**: 2026-05-26 · **分支**: `iter/2`
**对应**: v0.1.0 → 路线图 #2,iter/1(产品文档)已合并到 dev

---

## 0. 背景

iter/1 (merge commit `99afb6c`) 已合 dev,产品文档子系统(需求 + 评审流 + Wiki + 通用文件预览)落地完成。iter/2 聚焦后路线图 **#2 测试端**,围绕三件套:

- 测试用例(test_cases) — 标准三段式
- 测试执行(test_runs) — 完整执行记录,可查全史
- Bug 改造 — 专属状态机 + 结构化字段 + 与用例闭环

iter/1 brainstorming 时已为 #2 选定大方向(三段式 / 执行记录 / Bug 4 件套);iter/2 brainstorming 进一步定下 6 个关键细节(§1)。

## 1. 关键决策清单(brainstorming 收敛)

| # | 决策点 | 选择 |
|---|---|---|
| 1 | Bug 数据模型架构 | **折中**:work_items 加 `bug_status` 列 + `extras` JSONB 装字段 |
| 2 | 用例 ↔ Story 关系 | **多对多软耦合**(复用 iter/1 link 表模式) |
| 3 | test_run 分组 | **软挂 iteration**(`test_runs.iteration_id` nullable) |
| 4 | fixed → verified 闭环 | **推荐但不强制**:UI 引导生成验证 run,允许手动 verify |
| 5 | 步骤 ↔ 预期结构 | **逐行配对 JSONB**:`[{action, expected}, ...]` |
| 6 | 老 Bug 迁移策略 | **bootstrap 内置自动映射**(idempotent) |

## 2. 范围

iter/2 一气呵成,以下四件套全做完一次合 dev:

| # | 模块 | 一句话 |
|---|---|---|
| 2.1 | 测试用例实体 | 独立表 + 三段式(前置 + steps[{action, expected}] + 后置) + module 字符串轻分类 |
| 2.2 | 用例 ↔ Story 多对多 | `test_case_story_links` 复合主键,仅允许 work_item.type='story' |
| 2.3 | 测试执行(test_runs) | 单条 run 实体,result 四态(pass/fail/blocked/skip),软挂 iteration |
| 2.4 | Bug 改造 | `work_items.bug_status` 5 态状态机 + extras 结构化字段 + run 失败创 Bug 联动 + fixed→verified UI 引导闭环 |

**不在本期**:测试计划/测试集层级(test_plans)、自动化测试集成、Office 转换、Bug 自动指派规则、移动端专属 UI。

## 3. 数据模型

### 3.1 新建表

#### `test_cases` — 测试用例

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| project_id | BIGINT NOT NULL | FK projects |
| key | VARCHAR(64) UNIQUE NOT NULL | `<PROJ_KEY>-TC-N`,事务 +1 自 `projects.next_test_case_seq` |
| title | VARCHAR(255) NOT NULL | |
| priority | VARCHAR(8) NOT NULL DEFAULT 'p2' | 复用 ALL_PRIORITIES(p0..p3) |
| module | VARCHAR(64) | 轻分类字符串(可空),例如 "登录" / "API" / "结算" |
| preconditions | TEXT | 前置条件 |
| steps | JSONB NOT NULL DEFAULT '[]'::jsonb | 数组,每项 `{action: String, expected: String}` |
| postconditions | TEXT | 后置/清理 |
| status | VARCHAR(16) NOT NULL DEFAULT 'active' | `active \| archived` |
| author_id | BIGINT NOT NULL | FK users |
| created_at / updated_at / deleted_at | TIMESTAMPTZ | 标准三件套 |

索引:`(project_id, status, deleted_at)`、`(project_id, module)`、`key` unique。

`projects` 表加 `next_test_case_seq BIGINT NOT NULL DEFAULT 1`(对齐 next_work_item_seq / next_requirement_seq 模式)。

#### `test_case_story_links` — 用例 ↔ Story 多对多

| 列 | 类型 | 说明 |
|---|---|---|
| test_case_id | BIGINT NOT NULL | FK test_cases |
| work_item_id | BIGINT NOT NULL | FK work_items,**仅允许 type='story'** |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| linked_by | BIGINT NOT NULL | |
| created_at | TIMESTAMPTZ NOT NULL | |

复合主键 `(test_case_id, work_item_id)`。索引 `(work_item_id)` 便于反向查询。
插入时后端校验 work_items.type='story',否则 400。

#### `test_runs` — 测试执行记录

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| project_id | BIGINT NOT NULL | FK projects(冗余,加速跨项目查询) |
| test_case_id | BIGINT NOT NULL | FK test_cases |
| iteration_id | BIGINT | FK iterations(**nullable** — 软挂迭代,ad-hoc/探索性测试可不挂) |
| result | VARCHAR(16) NOT NULL | `pass \| fail \| blocked \| skip` |
| runner_id | BIGINT NOT NULL | FK users |
| executed_at | TIMESTAMPTZ NOT NULL | 默认 `time::now()` |
| duration_ms | INTEGER | 可空,执行时长 |
| note | TEXT | |
| bug_id | BIGINT | **失败时关联创出的 Bug**(FK work_items 的 type='bug') |
| created_at | TIMESTAMPTZ NOT NULL | |

索引:`(test_case_id, executed_at DESC)`、`(iteration_id) WHERE iteration_id IS NOT NULL`、`(project_id, result)`、`(runner_id)`、`(bug_id) WHERE bug_id IS NOT NULL`。

### 3.2 扩展现有表

#### `work_items` 增列

```sql
ALTER TABLE work_items ADD COLUMN IF NOT EXISTS bug_status VARCHAR(32);
CREATE INDEX IF NOT EXISTS work_items_bug_status_idx ON work_items(bug_status) WHERE bug_status IS NOT NULL;
```

#### `attachments` target_type 扩

新增允许取值:`test_case`、`test_run`。

### 3.3 自动迁移(bootstrap P6)

```sql
-- P6 兜底:把老 type='bug' 的工作项 status 映射到 bug_status
UPDATE work_items SET bug_status =
  CASE status
    WHEN 'backlog'   THEN 'open'
    WHEN 'doing'     THEN 'in_progress'
    WHEN 'reviewing' THEN 'fixed'
    WHEN 'done'      THEN 'closed'
    ELSE 'open'
  END
WHERE type = 'bug' AND bug_status IS NULL;
```

idempotent;之后再启动不会重复执行(`bug_status IS NULL` 保护)。

## 4. Bug 专属状态机

5 个状态:`open / in_progress / fixed / verified / closed`,合法迁移:

```
              ┌──────── reopen ────────┐
              │                        │
              ▼                        │
        ┌─────────┐ assign  ┌──────────────┐ fix  ┌─────────┐
        │  open   │────────▶│ in_progress  │─────▶│  fixed  │
        └─────────┘         └──────────────┘      └─────────┘
              ▲                                        │
              │                                     verify
              │                                        ▼
              │                                  ┌──────────┐
              │           close                  │ verified │
              └───────────────────────┬──────────│          │
                                      │          └──────────┘
                                      ▼               │
                                ┌──────────┐          │
                                │  closed  │◀─────────┘
                                └──────────┘
                                      │
                                      └── reopen ───▶ open
```

合法迁移(7 条):
- `open → in_progress` (assign)
- `in_progress → fixed` (fix)
- `fixed → verified` (verify)
- `verified → closed` (close)
- `closed → open` (reopen)
- `verified → open` (reopen,极少)
- `fixed → open` (reopen,例如复测失败)

非法迁移返回 409 `{"code":"CONFLICT","message":"资源冲突: 当前状态不允许此操作"}`。

`work_items::bug_can_transition(from, to)` 函数作为权威。

### 4.1 fixed → verified 闭环(推荐但不强制)

后端不强制要求 pass run;前端 UI 引导:
- fixed 状态下点"验证"按钮 → 弹出确认 dialog
- 若 Bug 有关联用例 → dialog 列出关联用例 → 选一条 → 跳转到用例执行页 → 跑出 pass run 后回跳并自动推进 verified
- 若 Bug 无关联用例 → dialog 上有"直接验证(无用例覆盖)"按钮 + 备注框 → 提交后直接推进

后端 `bug.verify` endpoint 接收可选 `test_run_id`,若提供则在 audit payload 中带上;不强制。

## 5. Bug 结构化字段(work_items.extras JSONB)

```json
{
  "environment": "prod" | "staging" | "dev",
  "affected_version": "1.2.3",
  "fixed_version": "1.2.4",
  "reproduction_rate": "always" | "often" | "sometimes" | "rare",
  "device": "iPhone 15",
  "os": "iOS 17.0",
  "browser": "Safari 17",
  "severity": "critical" | "major" | "minor" | "trivial"
}
```

`severity` 之前已在 extras 用过,继续保留。其它字段为本期新增,**全部 optional**;前端通过专属表单区段写入。

后端不做字段强校验(JSONB 即可),前端 dialog 提供枚举下拉与文本输入。

可选优化:对 `environment`、`reproduction_rate` 加表达式索引(GIN 不太必要,本期 work_items 数据量级)。

## 6. 用例步骤数据形态(steps JSONB)

```json
{
  "preconditions": "用户已登录,网络稳定",
  "steps": [
    { "action": "打开登录页",         "expected": "看到 logo 与表单" },
    { "action": "输入 3 次错误密码", "expected": "提示「剩余 N 次尝试」" },
    { "action": "第 5 次错误密码",   "expected": "账号锁定 15 分钟" }
  ],
  "postconditions": "30 分钟后自动解锁或调 /auth/unlock"
}
```

`preconditions` 和 `postconditions` 是独立的 `Option<String>` 列;`steps` 是独立的 JSONB 列(数组)。UI 上 N 行(action, expected)左右两列对齐显示,支持增删行 + 拖拽排序。

## 7. 权限

延续既有 `auth::project_role::ensure_role_in(...)`。super_admin 自动放行。

| 动作 | 允许角色 |
|---|---|
| 创建/编辑/归档/重启用例 | `owner` / `pm` / `qa`(QA 负责设计用例) |
| 删除用例(软删) | `owner` / `pm` |
| 创建/解除用例 ↔ Story 关联 | `owner` / `pm` / `qa` |
| 创建 test_run | `owner` / `pm` / `qa` / `dev`(开发自测也允许) |
| 改 test_run(5 分钟编辑窗) | run 本人或 `owner` / `pm` |
| 一键创 Bug(from test_run) | run 创建者或 `owner` / `pm` / `qa` |
| Bug 状态迁移:`assign` / `fix` | `owner` / `pm` / `dev` |
| Bug 状态迁移:`verify` / `close` | `owner` / `pm` / `qa`(测试方做验证) |
| Bug `reopen` | `owner` / `pm` / `qa` / 报告者 |
| 读 | 所有项目成员 |

## 8. API 蓝图

前缀统一 `/api`。错误格式沿用既有 `ApiError`。

```
# 用例 CRUD
POST   /projects/:id/test-cases                       创建(默认 status=active)
GET    /projects/:id/test-cases?q=&status=&priority=&module=&page=
GET    /test-cases/:id                                 详情(含 links 列表 + 最近 5 条 run + attachments)
PATCH  /test-cases/:id                                 改字段(title/priority/module/preconditions/steps/postconditions)
DELETE /test-cases/:id                                 软删

POST   /test-cases/:id/archive                         active → archived
POST   /test-cases/:id/reactivate                      archived → active

# 用例 ↔ Story 关联
GET    /test-cases/:id/links
POST   /test-cases/:id/links                           body: { work_item_id }, work_item.type='story'
DELETE /test-cases/:tc_id/links/:wi_id
GET    /work-items/:id/test-cases                      反向:Story 被哪些用例覆盖

# 测试 run
POST   /test-cases/:id/runs                            body: { result, note?, iteration_id?, duration_ms? }
GET    /test-cases/:id/runs                            该用例 run 历史(DESC by executed_at)
GET    /projects/:id/test-runs?iteration_id=&result=&runner=&since=&until=
PATCH  /test-runs/:id                                  改 result/note(5 分钟编辑窗,过期 409)
POST   /test-runs/:id/create-bug                       run.result='fail' 时,一键创建并自动 link
                                                       body: { title?, severity?, environment?, ... }
                                                       返回: { bug_id, run_updated_with_bug_id }

# Bug(走 work_items)
POST   /work-items/:id/bug/transition                  body: { action, reason?, test_run_id? }
                                                       action ∈ {assign, fix, verify, close, reopen}
                                                       test_run_id 仅 verify 接受,可空
GET    /work-items/:id/bug-extras                      Bug 详情视图(含 extras 完整 + 关联 test_runs 列表 + 反向 Story)
                                                       这是 work_items GET 之外的补充端点,只返 bug 相关聚合
```

## 9. 前端蓝图

### 9.1 新路由

```
/projects/:id/test-cases                  (新 Tab) 用例列表
/projects/:id/test-cases/:tcId            (新 子路由) 用例详情
/projects/:id/test-runs                   (新 Tab) 项目级 run 总览(按 iteration 过滤)
```

### 9.2 新页面

- **ProjectTestCases.vue** — 列表(筛选:状态/优先级/模块/关键字/关联 Story 数),"新建用例"按钮
- **TestCaseDetail.vue** — 三段式展示(preconditions / steps 配对 / postconditions) + 关联 Story 区段 + Run 历史时间线("跑一次"按钮调起 TestRunDialog) + 附件
- **ProjectTestRuns.vue** — run 总览,按 iteration 分组卡片,按 result 上色,统计 pass/fail/blocked/skip 占比

### 9.3 新组件

- **TestCaseDialog.vue** — 创建/编辑用例(三段式表单)
- **StepEditor.vue** — 步骤 ↔ 预期对子组件(可增删行 + 拖拽排序,使用现有 SortableJS / 原生 HTML drag API)
- **TestRunDialog.vue** — 跑 run 表单(result 选择 + duration + note + 截图附件)
- **BugTransitionDialog.vue** — Bug 状态机迁移弹窗(动态按钮 + reason 输入)

### 9.4 WorkItemDialog 增强(type='bug' 时)

- **Bug 状态机操作区**:根据 `bug_status` 智能渲染按钮 (open→Assign / in_progress→Fix / fixed→Verify+Reopen / verified→Close+Reopen / closed→Reopen)
- **Bug 结构化字段表单**:environment / affected_version / fixed_version / reproduction_rate / device / os / browser / severity 7 个字段,折叠区段
- **被这些用例覆盖**只读区段(类似 iter/1 的反向需求关联)
- **关联 test_runs**只读列表(显示用 run 失败创出本 Bug 的来源 + 复测进展)

### 9.5 fixed → verified 闭环 UI 详细

```
Bug 详情 (status=fixed) → 点"验证" 按钮
       │
       ├── 有关联用例 → BugTransitionDialog (verify 模式)
       │     ├── 列出关联用例(checkbox 选 1)
       │     ├── [跳到执行] 按钮 → 跳 TestCaseDetail → TestRunDialog 自动开
       │     │     └── run.result='pass' 提交后:
       │     │           - 写 test_run.result='pass'
       │     │           - 自动 POST /work-items/:id/bug/transition action=verify, test_run_id=<id>
       │     │           - 弹 toast "已验证"
       │     └── [手动验证(跳过用例)] 按钮 + 备注 → 直接 verify
       │
       └── 无关联用例 → BugTransitionDialog (verify 模式)
             └── 仅 [验证] 按钮 + 备注 → 直接 verify
```

### 9.6 驾驶舱/项目内 Bug 趋势页适配

`/api/dashboard/bug-trend` 后端读取 `bug_status` 而非 `status` 字段。前端组件根据 bug_status 重新分桶。

## 10. 通知

新增事件类型(复用 NotifyDispatcher.emit fire-and-forget):

| 事件 | 触发 | 接收人 |
|---|---|---|
| `test_run.failed` | POST /test-cases/:id/runs result=fail | 用例作者 + 关联 Story 的 assignee 们 |
| `bug.assigned` | POST /work-items/:id/bug/transition action=assign | 新 assignee(若变化) |
| `bug.fixed` | action=fix | 报告者 + 该 Bug 来源 test_runs 的对应用例作者们(去重;复测提示) |
| `bug.verified` | action=verify | 报告者 |
| `bug.closed` | action=close | 报告者 |

"自己改自己不通知" 规则维持。

## 11. Audit 日志

`services/audit.rs` 新增常量:

```rust
pub const ACTION_TEST_CASE_CREATE: &str = "test_case.create";
pub const ACTION_TEST_CASE_UPDATE: &str = "test_case.update";
pub const ACTION_TEST_CASE_DELETE: &str = "test_case.delete";
pub const ACTION_TEST_CASE_ARCHIVE: &str = "test_case.archive";
pub const ACTION_TEST_CASE_REACTIVATE: &str = "test_case.reactivate";
pub const ACTION_TEST_CASE_LINK: &str = "test_case.link";
pub const ACTION_TEST_CASE_UNLINK: &str = "test_case.unlink";
pub const ACTION_TEST_RUN_CREATE: &str = "test_run.create";
pub const ACTION_TEST_RUN_UPDATE: &str = "test_run.update";
pub const ACTION_BUG_TRANSITION: &str = "bug.transition";

pub const TARGET_TEST_CASE: &str = "test_case";
pub const TARGET_TEST_RUN: &str = "test_run";
```

Bug 迁移走 `ACTION_BUG_TRANSITION`,target_type=`work_item`(因为本质上还是 work_item),具体 action(assign/fix/verify/close/reopen)放 audit payload 里。

## 12. 测试要点

- **状态机迁移**:每个 transition 正/反路径(非法迁移 409)
- **多对多关联**:Story 软删时反向查询应过滤死链;非 story 类型挂载 400
- **bug_status 自动迁移**:bootstrap 启动后 `type='bug' AND bug_status IS NULL` 应为 0 行(全部映射完毕)
- **test_run 编辑窗**:>5 分钟的 PATCH 返回 409
- **run 失败一键创 Bug**:自动 link + bug_id 回写 test_run + audit + 通知 4 件事全部触发
- **fixed → verified 闭环**:有/无用例两条路径都走通
- **权限**:dev 调 `bug/transition action=verify` 应 403;qa 调 `action=fix` 应 403
- **删除级联(软删)**:test_case 软删 → links/runs 仍可查询但 UI 过滤;runs.bug_id 指向的 work_item 软删 → bug_id 仍保留(历史)

## 13. iter/3+ 接口预留

| 未来需要 | 本期保留 |
|---|---|
| 测试计划/批次 (test_plans) | test_runs 现已有 iteration_id 软挂,加 plan_id 是新增字段不破坏 |
| 自动化测试集成 | test_runs.duration_ms 已有,加 source='manual\|auto' 一列扩 |
| 用例版本快照 | test_case_revisions 表(仿 requirement_revisions)预留位 |
| Bug 自动指派规则 | rules 走独立配置表,不影响 bug_status 现有模型 |

## 14. 风险与权衡

| 风险 | 处理 |
|---|---|
| Bug 状态机改造影响面大(看板/列表/驾驶舱/Bug 趋势) | 渲染层加 type 分流:type='bug' 取 bug_status,否则原 status;dashboard/bug-trend 后端统一改读 bug_status |
| 老 bug 迁移漏 | bootstrap idempotent + `bug_status IS NULL` guard,加 ELSE 'open' 兜底 |
| extras JSONB 字段查询 | 优先级:本期不建索引,如果项目内 Bug 超过千条再加表达式索引 |
| run 失败创 Bug 字段联动失败导致 run 留 bug_id=null | 后端事务包裹:bug 创建失败则 run 保持原样(无 bug_id),前端提示重试 |
| iteration 软删时 test_runs.iteration_id | DB 不做 ON DELETE,前端查询时 join 过滤;iteration 真删极少发生 |
| TestRunDialog 截图大小 | 复用 iter/1 attachments 通道 + 50MB 上限 |
| fixed→verified 闭环跨页跳转复杂 | 用前端路由 query 参数携带 `?return_bug=<id>` 上下文,run 提交后路由回跳 + 自动调 transition |

## 15. 验收清单(M1 ready 标准)

- [ ] 16 张表 → **19 张表**(+test_cases / test_case_story_links / test_runs);bug_status 列存在
- [ ] bootstrap 启动后,老 Bug `bug_status IS NULL AND type='bug'` 行数 = 0
- [ ] Bug 5 态状态机,7 条合法 transition 全过;非法 transition 409
- [ ] run 失败一键创 Bug + 自动 link + audit + 通知 4 件套全触发
- [ ] fixed→verified 闭环:有用例 / 无用例两条路径手测通过
- [ ] 3 个新前端 Tab(test-cases / test-cases/:id / test-runs)路由通,占位/真实组件都渲染
- [ ] WorkItemDialog 在 type='bug' 时显示 Bug 区(状态机 + 结构化字段 + 反向用例 + 关联 runs)
- [ ] `cargo check` + `pnpm type-check` 全绿
- [ ] seed-demo.py 加 demo test_cases + 1-2 个 demo bug 走完整状态机
- [ ] 11 条验收路径手测(对齐 iter/1 §11 风格)

---

**审阅状态**:待用户验收 spec 文件后,进入 writing-plans 阶段拆步骤实施。
