# iter/5 设计稿 — 测试端做减法 + 测试用例引入评审

**版本**: v0.1 · **日期**: 2026-05-29 · **分支**: `iter/5`
**对应**: 用户在 iter/4 收尾后，复盘 iter/2 产物 review，认为"测试执行子系统过度设计 + 测试用例缺评审 + 用例与需求层级不直观"，要求做减法 + 收紧。

---

## 0. 背景与动机

iter/2（merge `bd8367b`，2026-05-26）落地了完整测试端：测试用例（三段式 / module / 多对多挂 Story）、测试执行（test_runs：4 态 result + 5 分钟编辑窗 + fail 一键创 Bug + 软挂 iteration）、Bug 5 态状态机。

实际复盘后用户反馈：

- **测试执行（test-runs）整个是过度设计** —— QA 在外部环境跑测试是日常操作，要求他每次都来 UI 上记录 run 是增加负担，没人会用，这个 Tab 形同摆设。
- **测试用例缺评审** —— 用例本身应该跟 Story 一样有评审工作流（审批 / 通过 / 未通过），让 PM/PO 确认用例覆盖到位才能进入执行。
- **用例 ↔ 需求关系不直观** —— 当前 N:N link 表，UI 上看不出"哪个需求下挂了什么用例"的层级，违反 QA 看用例时"先想到需求"的认知顺序。
- **Bug 应该直接挂用例上** —— 现在 Bug 经"run-fail → 创 Bug → bug_id 回写"绕一圈，简化为"用例上提 Bug"更符合直觉。

iter/5 一气呵成解决：

1. **减法**：删 test-runs 子系统（表 / handler / 路由 / UI / seed / attachments target_type / audit 常量）
2. **加法**：测试用例引入 `review_status` 评审字段（2 态，同 Story） + `story_id` 必填外键（用例归属 Story） + Bug 加 `origin_test_case_id` 反向关联
3. **UI 重塑**：测试用例列表改 Story 树形展开 + 用例子节点；详情页加评审区段 + 该用例发现的 Bug 列表 + "在此用例上提 Bug" 按钮

iter/5 延续 iter/4 的"做减法 + 形态对齐"哲学，预计净瘦身。

## 1. 关键决策清单（brainstorming 收敛）

| # | 决策点 | 选择 |
|---|---|---|
| 1 | test-runs 子系统去留 | **整删**：表 / entity / handler / 路由 / UI / api / seed / 相关 audit 常量 / attachments target_type='test_run' 全清 |
| 2 | 测试用例评审状态机 | **跟 Story 一致**：NULL → pending → approved 双向（resubmit），2 态 + NULL，不引入 rejected |
| 3 | 用例 ↔ Story 关系基数 | **1:N 必填**：test_cases 加 story_id 必填外键，删 test_case_story_links 中间表 |
| 4 | Bug ↔ 用例关联实现 | **Bug 加 origin_test_case_id 可空列**：work_items 加列，仅 type=bug 时使用，单一源用例 |
| 5 | 列表 UI 形态 | **Story 树形 + 用例子节点**：仿 DocsTreeNode 套路，Story 可折叠展开，用例扁平列在下面 |
| 6 | test_cases.status (active/archived) | **保留**：评审是评审，归档是生命周期，两层语义独立 |
| 7 | test_cases.module | **保留**：用例内部小分类，跟 Story 不重叠 |
| 8 | 用例评审 audit | **加 2 条 action 常量**：`test_case.review.submit` / `test_case.review.approve` |
| 9 | "提 Bug" 入口 | **用例详情页按钮**：点击打开 WorkItemDialog 预填 type=bug + origin_test_case_id |
| 10 | "在此用例上提 Bug" 技术实现 | **WorkItemDialog 加 `defaultOriginTestCaseId?: number \| null` props**，跟现有 defaultType / defaultIterationId 风格对齐 |
| 11 | 用例加 CommentSection | **不加**：评审走 audit_log 留痕，沟通走 Story 评论区或外部，维持轻量 |
| 12 | 用例改成 work_items.type='test_case' 重构 | **不做**：iter/2 已独立成表，本期不动根基 |
| 13 | 评审通过通知作者 | **不引入 notification**：跟 Story 评审一致，YAGNI，v2 再说 |
| 14 | 没挂 Story 的存量 test_cases | **bootstrap 自动 DELETE**：demo seed 可重建，生产无数据 |
| 15 | approve 权限角色 | **OWNER / PM / PO**：PO 更懂用例覆盖是否到位，比 Story approve（OWNER/PM）多放 PO |

## 2. 范围

### 2.1 减法（撤 iter/2 测试执行）

| 类别 | 具体内容 |
|---|---|
| 数据库 | DROP `test_runs` + DROP `test_case_story_links` |
| 后端 entity | 删 `test_run.rs` / `test_case_story_link.rs` 共 2 个文件；改 `entity/mod.rs` 去掉对应 pub mod |
| 后端 handler | 删 `handlers/test_runs.rs` 整文件；改 `handlers/mod.rs` 去掉 `pub mod test_runs;`；改 `main.rs` 去掉所有 test-runs 路由 + test_cases links/unlinks 路由 |
| 后端 services | 删 `services/audit.rs` 里 `ACTION_TEST_RUN_*` / `TARGET_TEST_RUN` / `ACTION_TEST_CASE_LINK` / `ACTION_TEST_CASE_UNLINK` 等常量 |
| 后端 entity::notification | 删 `KIND_TEST_RUN_FAIL`（如有） |
| 后端 attachments | 改 `handlers/attachments.rs` 去掉 `target_type='test_run'` 分支；改 `entity/attachment.rs` 删 `TARGET_TEST_RUN` 常量 + `is_valid_target_type` 收回到 3 种（work_item / document / test_case） |
| 后端 test_cases handler | 删 `link_to_story` / `unlink_from_story` / `list_work_item_test_cases` 反向查询（变成基于 story_id 单字段查询） |
| 前端 api | 删 `apps/admin/src/api/testRuns.ts` |
| 前端 view | 删 `views/project/ProjectTestRuns.vue` |
| 前端 component | 删 `components/test/TestRunDialog.vue` |
| 前端 router | 删 `project-test-runs` 路由 + `ProjectTestRuns` import |
| 前端 ProjectLayout | 删 `{ value: 'project-test-runs', label: '测试执行' }` TAB_ITEMS 项 + `e` 键 TAB_BINDINGS |
| 前端 WorkItemDialog | 删 Bug 区段中"关联 runs"反向 section；删 BugTransitionDialog 中 fixed→verified 引导生成 run 分支（5 态状态机本身保留） |
| 前端 attachments.ts | `AttachmentTarget` 联合类型删 `'test_run'` 字面量 |
| 前端 testCases.ts | 删 `LinkedStory` / `linkTestCaseToStory` / `unlinkTestCaseFromStory` 类型与函数 |
| seed-demo.py | 删 `ensure_test_runs_and_bug` 函数 + 主循环里调用 + `DEMO_TEST_RUNS`（如有）|

### 2.2 加法（用例引入评审 + 归属 Story + Bug 反向）

#### 数据模型变化

```sql
-- test_cases 增列
ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS review_status VARCHAR(16);
ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS story_id BIGINT;
-- backfill + 强约束（详见 §3）

-- work_items 增列
ALTER TABLE work_items ADD COLUMN IF NOT EXISTS origin_test_case_id BIGINT;
```

#### review_status 取值与流转

值集合：`'pending' | 'approved' | NULL`（NULL = 未提交评审）

3 条合法迁移：
1. `NULL → pending`（submit）
2. `pending → approved`（approve）
3. `approved → pending`（resubmit）

非法迁移返回 409。

#### Endpoint

| Method | Path | 描述 | 权限 |
|---|---|---|---|
| POST | `/test-cases/:id/review/submit` | NULL or approved → pending | 任何项目成员 |
| POST | `/test-cases/:id/review/approve` | pending → approved | OWNER / PM / PO |
| GET  | `/test-cases/:id/bugs` | 该用例发现的 Bug 列表 | 任何项目成员 |

#### Audit 常量

```rust
pub const ACTION_TEST_CASE_REVIEW_SUBMIT: &str = "test_case.review.submit";
pub const ACTION_TEST_CASE_REVIEW_APPROVE: &str = "test_case.review.approve";
```

#### entity 修改

`test_case.rs`：
```rust
// Model 加 2 字段
pub story_id: i64,                     // NOT NULL，FK work_items.id (type='story')
pub review_status: Option<String>,

// 末尾加常量+函数（同 work_item.rs 套路）
pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_APPROVED: &str = "approved";
pub const ALL_REVIEW_STATUSES: &[&str] = &[REVIEW_PENDING, REVIEW_APPROVED];

pub fn is_valid_review_status(s: &str) -> bool {
    ALL_REVIEW_STATUSES.contains(&s)
}

pub fn review_can_transition(from: Option<&str>, to: &str) -> bool {
    matches!(
        (from, to),
        (None | Some(REVIEW_APPROVED), REVIEW_PENDING)
            | (Some(REVIEW_PENDING), REVIEW_APPROVED)
    )
}
```

`work_item.rs`：
```rust
pub origin_test_case_id: Option<i64>,  // 仅 type='bug' 时有意义
```

#### 业务约束

- `POST /projects/:id/test-cases` 校验 `story_id`：
  - 存在 + 未软删 + 同项目 + `type='story'`
  - 任意一项不满足返回 400
- `POST/PATCH /work-items` 接受 `origin_test_case_id`（仅 type='bug' 时生效）：
  - 校验 test_case 存在 + 未软删 + 同项目
  - 任意一项不满足返回 400
- `GET /test-cases/:id/bugs` SQL：
  ```sql
  SELECT * FROM work_items
  WHERE origin_test_case_id = :id
    AND type = 'bug'
    AND deleted_at IS NULL
  ORDER BY created_at DESC
  ```

### 2.3 UI 重塑

#### 新组件 `components/test/TestCaseTreeNode.vue`

仿 `DocsTreeNode` 套路，Story 节点可折叠（`localStorage('worksy_tc_tree_collapsed')` 持久化），下面扁平列出用例子节点：

```
[▼] WEB-12 用户中心改版  · iteration: Sprint-12  · 3 用例  · 评审 🟡 1/已审 🟢 2
    └─ TC-8  登录入口冒烟          · p1 · 待审 🟡
    └─ TC-9  忘记密码主流程        · p2 · 已审 🟢
    └─ TC-10 多端 SSO 切换         · p2 · 未提交 ⚪
[▶] WEB-15 暗色主题切换  · 2 用例
[▶] WEB-16 (无 iteration) 拖拽排序  · 0 用例
```

#### `ProjectTestCases.vue` 重构

- 顶部工具栏保留 filter（q / module / review_status / 仅我的）+ [新建] [刷新]
- 主体改 `<TestCaseTreeNode v-for="(group) in storyGroups" />`，数据 `listTestCases(projectId)` 拉平 → 前端按 story_id groupBy

#### `TestCaseDetail.vue` 重构

布局：

```
┌── TC-8 登录入口冒烟 ─────────────────────────────┐
│  归属 Story：WEB-12 用户中心改版  (跳转 →)         │
│  优先级 p1  状态 active  评审 🟡 待审             │
│  [提交审核] / [标为已审] / [重新提交]              │
│                                                    │
│  ── 三段式 ──                                      │
│  前置：已注册账号 testuser                          │
│  步骤：                                            │
│    1) 访问 /login        预期：看到登录表单         │
│    2) 输入正确账号密码    预期：进入工作台         │
│  后置：退出登录                                    │
│                                                    │
│  ── 该用例发现的 Bug ──   [+ 在此用例上提 Bug]   │
│  WEB-22 登录后白屏          🔴 open    by Bob 1 天前
│  WEB-31 多端 SSO 闪退       🟢 closed  by Charlie 3 天前
└────────────────────────────────────────────────────┘
```

**删除**：
- "Run 历史" section
- "Bug verify 回跳" 按钮（属于 run-based 工作流，废弃）
- "关联 Story" 多对多 UI（改成单一 story_id 顶部显示）

#### `TestCaseDialog.vue` 改造

- 新建模式：`<UiSelect>` 必填选 Story（拉项目所有 type='story' work_items）
- 编辑模式：`story_id` 默认只读 + [改归属] 按钮解锁后可改
- 删 LinkedStory 相关交互

#### `WorkItemDialog.vue` Bug 区段

```diff
- 关联 runs section（删）
+ 源自测试用例 section（仅 type='bug' 且 origin_test_case_id 非空）：
+   显示 TC key + title，点击跳用例详情
- BugTransitionDialog: 删 fixed→verified "引导生成验证 run" 分支
+ 加 defaultOriginTestCaseId props（创建时预填）
```

#### `api/testCases.ts` 改造

```ts
// TestCase interface
+ story_id: number
+ review_status: ReviewStatus | null  // 复用 iter/4 加的 ReviewStatus 类型

// 删
- LinkedStory / linkTestCaseToStory / unlinkTestCaseFromStory
- module 单字段查询函数（保留筛选，删除挂载用）

// 加
+ submitReview(tcId): Promise<{ review_status: ReviewStatus }>
+ approveReview(tcId): Promise<{ review_status: ReviewStatus }>
+ listTestCaseBugs(tcId): Promise<WorkItem[]>
```

`api/workItems.ts`：
```ts
// WorkItem interface
+ origin_test_case_id: number | null

// createWorkItem / updateWorkItem 支持该字段
```

`api/attachments.ts`：
```ts
- AttachmentTarget 'test_run'（删字面量）
```

`api/testRuns.ts`：整删

## 3. 数据迁移（bootstrap P9）

在 `backend/src/bootstrap.rs::apply_migrations` 末尾追加 P9 块。**顺序敏感**：

```rust
        // ============ P9 iter/5 测试端做减法 + 用例评审 ============
        // 1) test_cases 加 review_status + story_id（先可空）
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS story_id BIGINT",

        // 2) backfill story_id：取 link 表第一条
        r#"UPDATE test_cases tc SET story_id = (
              SELECT work_item_id FROM test_case_story_links
              WHERE test_case_id = tc.id LIMIT 1
           ) WHERE tc.story_id IS NULL"#,

        // 3) 没挂 Story 的孤儿用例清除（demo seed 可重建）
        "DELETE FROM test_cases WHERE story_id IS NULL",

        // 4) story_id NOT NULL + 索引
        "ALTER TABLE test_cases ALTER COLUMN story_id SET NOT NULL",
        "CREATE INDEX IF NOT EXISTS test_cases_story_id_idx ON test_cases(story_id)",

        // 5) work_items 加 origin_test_case_id + 部分索引
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS origin_test_case_id BIGINT",
        "CREATE INDEX IF NOT EXISTS work_items_origin_tc_idx ON work_items(origin_test_case_id) WHERE origin_test_case_id IS NOT NULL",

        // 6) 删 link 表 + test_runs
        "DROP TABLE IF EXISTS test_case_story_links",
        "DROP TABLE IF EXISTS test_runs",
```

`ALTER COLUMN ... SET NOT NULL` 非 idempotent（重复跑不报错，但语义无变化）。其余皆 idempotent。

## 4. API 蓝图

### 4.1 删除的 endpoint

```
GET    /api/projects/:id/test-runs
POST   /api/projects/:id/test-runs
GET    /api/test-runs/:id
PATCH  /api/test-runs/:id
POST   /api/test-runs/:id/create-bug
GET    /api/projects/:id/test-cases/:tcId/stories
POST   /api/test-cases/:tcId/links
DELETE /api/test-cases/:tcId/links/:wiId
GET    /api/work-items/:id/test-cases
```

### 4.2 新增的 endpoint

```
POST /api/test-cases/:id/review/submit       body: {}    NULL or approved → pending
POST /api/test-cases/:id/review/approve      body: {}    pending → approved
GET  /api/test-cases/:id/bugs                            该用例发现的 Bug 列表
```

### 4.3 attachments 路径不变，target_type 缩窄

`POST /api/attachments?target_type=&target_id=&...` 白名单从 4 种（iter/4 后）缩到 **3 种**：`work_item` / `document` / `test_case`。已挂在 test_run 上的旧附件成孤儿（bootstrap 不主动清，下次 seed-demo 重建）。

### 4.4 test_cases CRUD 增强

- `POST /projects/:id/test-cases`：body 必须含 `story_id`，校验该 work_item 类型为 story、同项目、未软删
- `PATCH /test-cases/:id`：允许改 story_id（"改归属"功能），同样校验
- `GET /projects/:id/test-cases`：返回项目所有用例（含 story_id），前端按 story_id 分组渲染

### 4.5 work_items CRUD 接受 origin_test_case_id

- `POST /projects/:id/work-items` 与 `PATCH /work-items/:id`：接受可选 `origin_test_case_id`，仅 `type='bug'` 时校验存在 + 同项目；其他 type 忽略

## 5. 前端 UI（已在 §2.3 详述）

补充几个一致性细节：

- 评审 pill 颜色复用 `REVIEW_STATUS_META`（iter/4 在 `workItems.ts` 加的，testCases.ts 引用即可），保持 admin 端统一
- TestCaseTreeNode 折叠态用 `localStorage('worksy_tc_tree_collapsed')` 存 Set\<storyId\>，刷新保持
- TestCaseDetail 顶部「归属：WEB-12 ...」点击走 `router.push({ name: 'work-item-page', params: { id: storyId } })`，复用现成路由
- 「在此用例上提 Bug」按钮逻辑：
  - 用户点击 → 设置 `workItemDialogProps = { defaultType: 'bug', defaultOriginTestCaseId: tcId, modelValue: true }`
  - 保存成功 emit `'saved'` → 触发 `listTestCaseBugs(tcId)` 刷新该 section

## 6. 权限

| 动作 | 允许角色 |
|---|---|
| 用例创建 / 编辑 / 归档 | 任何项目成员（保留 iter/2 原权限）|
| 用例评审 submit (NULL/approved → pending) | 任何项目成员 |
| 用例评审 approve (pending → approved) | OWNER / PM / **PO** |
| 用例评审 resubmit (approved → pending) | 任何项目成员 |
| 创建 Bug 带 origin_test_case_id | 任何项目成员（同创建 Bug 既有权限）|
| 改用例归属 (story_id) | 任何项目成员（与编辑同权限）|

权限检查沿用 `auth::project_role::ensure_role_in(...)` / `ensure_member(...)`。

## 7. 风险与权衡

| 风险 | 处理 |
|---|---|
| 没挂 Story 的存量 test_cases 被 DELETE | demo seed 可重建，生产无数据，对齐 iter/4 同款风格 |
| iter/2 的 "test_run.fail 一键创 Bug" 流程废弃 | Bug 必须人工创（QA 外部测，发现问题来 UI 上点 "在此用例上提 Bug"），换 UI 极简 |
| iter/2 BugTransitionDialog 中 fixed→verified 引导分支删除 | 5 态状态机本身保留，"verify" 按钮变成纯状态切换无后续 run 联动 |
| attachments target_type 缩窄到 3 种 | 已挂 test_run 的附件成孤儿；bootstrap 不主动清，重 seed 即可重建 |
| dashboard/bug-trend | iter/2 已改成读 bug_status 5 态，不依赖 test_runs，不需要改 |
| `e` 键 TAB_BINDINGS 释放后是否复用 | **不复用**：保持空，避免肌肉记忆冲突 |
| backfill story_id 时取 "第一条 link" 是否合理 | 取 `LIMIT 1`（PostgreSQL 无序，但 link 表数据少且 demo 可重建，可接受）|
| 用例改归属（story_id）会让原 Story 下统计变化 | UI 上 dialog 加确认提示 "改归属会让原 Story 下少一条用例"，避免误操作 |
| Bug `origin_test_case_id` 与现有 work_item_links 表关系 | 互不冲突；`work_item_links` 仍管 work_item 之间的链接，`origin_test_case_id` 是 Bug → test_case 单向源指针 |
| 测试用例评审通过后被改了步骤怎么办 | 不阻塞编辑；review_status 不自动回退；如确需重审，作者主动 resubmit |

## 8. 测试要点（手测路径）

- 数据库：`\dt` 无 `test_runs` / `test_case_story_links`；`\d test_cases` 含 `story_id NOT NULL` + `review_status varchar(16)`；`\d work_items` 含 `origin_test_case_id bigint`
- 后端 `cargo check` 0 errors / 0 worksy-backend warnings
- 前端 `pnpm type-check` 0 errors
- 路由：浏览器访问 `/projects/:id/test-runs` → 跳回 `/` 或 404
- 用例创建：
  - 缺 story_id → 400
  - story_id 指向 Task → 400
  - story_id 指向 Story → 200 OK
- 评审流转：
  - 新建用例 → 详情看到"未提交" + [提交审核]
  - 提交 → pending
  - OWNER/PM/PO 看到 [标为已审] → approved
  - approved → [重新提交] → pending
  - 非 OWNER/PM/PO 调 approve → 403
  - 已 approved 再 approve → 409
- Bug 创建带 origin_test_case_id：
  - 用例详情页 [+ 在此用例上提 Bug] → WorkItemDialog 弹出，type=bug 预填
  - 保存 → 用例详情页 Bug 列表刷新出现新条
  - GET `/test-cases/:id/bugs` 返回该列表（按 created_at desc）
- 列表 UI：
  - 测试用例 Tab 显示 Story 树形 + 用例子节点
  - 节点折叠状态刷新保持
  - 各级 review_status pill 显示正确
- 删除测试执行 Tab 后：
  - 测试用例 Tab 还在
  - 测试执行 Tab 看不见，`e` 键无反应（不再跳转）
- seed-demo：跑通 `python3 scripts/seed-demo.py --api ...`，log 不出现 "test_run" / "test_runs" 字眼，新 demo 用例都挂 story_id

## 9. 实施工作流

预计 **10–12 个 Task，分 5 个 Phase**（参考 iter/4 节奏）：

| Phase | Task 数 | 内容 |
|---|---|---|
| A schema | 1 | bootstrap P9 块（DROP + ALTER + backfill + DELETE + NOT NULL + INDEX） |
| B 后端撤 | 3 | 删 test_run / test_case_story_link 实体 + handler/test_runs.rs + main.rs 路由 + audit 常量 + attachments target_type 收窄 + entity::notification 清理 |
| C 后端加 | 2 | test_case entity 加 story_id + review_status + 常量 + transition；新建 handlers/test_cases_review.rs + 注册路由 + audit 常量；TestCaseView 暴露新字段；create_test_case 校验 story_id；WorkItemView 暴露 origin_test_case_id；create_work_item 校验 origin_test_case_id；GET /test-cases/:id/bugs 实现 |
| D 前端撤 | 3 | 删 ProjectTestRuns + TestRunDialog + api/testRuns + ProjectLayout Tab/binding + router/index 路由 + WorkItemDialog 关联 runs section + BugTransitionDialog 引导生成 run 分支 + api/attachments 收窄 + api/testCases 删 link 相关 |
| D 前端加 | 2 | 新建 TestCaseTreeNode + 改 ProjectTestCases 为树形 + 改 TestCaseDetail（归属/评审/Bug 反向） + 改 TestCaseDialog（story_id 必填）+ 改 WorkItemDialog 加 defaultOriginTestCaseId props |
| E 收尾 | 2 | seed-demo.py 改造 + 11 条手测路径验收 |

合并工作流：1 → 12 顺序跑（Task 间走 spec compliance + code quality 双关 review），最后用 `superpowers:finishing-a-development-branch` 提议合 dev。

## 10. iter/N+1 接口预留（YAGNI 但留方便后续）

- `review_status` 当前 Story 和 test_case 都用；未来若 task / bug / document 也要评审，字段已在各表，可直接 reuse 或抽公共表
- 若需要"评审人 / 评审时间"显式字段，可加 `reviewed_by: Option<i64>` / `reviewed_at: Option<DateTime>` 列（当前从 audit_log 反查即可）
- 若需要批量评审 / 评审通过通知，可在 review handler 加批处理 endpoint + NotifyDispatcher 推送
- 若需要 test_case 复用到多个 Story（少数边缘场景），可加 `test_case_extra_stories` 表（轻量 link）但不影响 story_id 主归属

## 11. 验收清单（M1 ready 标准）

- [ ] DB schema：`\dt` 无 `test_runs` / `test_case_story_links` 两张表
- [ ] `\d test_cases` 显示 `story_id NOT NULL` + `review_status varchar(16)`
- [ ] `\d work_items` 显示 `origin_test_case_id bigint`
- [ ] `cargo check` 0 errors / 0 worksy-backend warnings
- [ ] `pnpm type-check` 0 errors
- [ ] 删除路由 `/projects/:id/test-runs*` / `/test-runs/*` / `/test-cases/:id/links*` 不可访问（404 或 redirect）
- [ ] `POST /projects/:id/test-cases` 不带 story_id → 400
- [ ] `POST /projects/:id/test-cases` story_id 指向非 Story（如 Task） → 400
- [ ] 用例评审 4 步流转 OK：NULL → pending → approved → pending（resubmit）
- [ ] `POST /test-cases/:id/review/approve` 由 dev 角色调用 → 403
- [ ] 已 approved 再调用 approve → 409
- [ ] 创建 Bug 带 `origin_test_case_id` → work_items 行写入正确
- [ ] `GET /test-cases/:id/bugs` 返回该用例触发的所有 Bug（type=bug、未软删、按时间倒序）
- [ ] 前端测试用例列表树形渲染（Story 节点可折叠 / 用例子节点显示）
- [ ] 测试用例详情页：归属 Story 链 + 评审区段 + 该用例发现的 Bug 列表
- [ ] WorkItemDialog 加 `defaultOriginTestCaseId` props 生效（创建预填）
- [ ] 删除测试执行 Tab 后 UI 不可见，`e` 键无反应
- [ ] seed-demo.py 跑通，无 `test_run` 字眼，新 demo 用例都挂 story_id
- [ ] BugTransitionDialog 5 态状态机仍能转（删的只是 verify-run 引导，不是状态机本身）

---

**审阅状态**：待用户验收 spec 文件后，进入 writing-plans 阶段拆步骤实施。
