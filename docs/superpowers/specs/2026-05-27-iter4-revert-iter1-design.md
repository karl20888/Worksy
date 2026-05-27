# iter/4 设计稿 — 撤回 iter/1 主体 + 加 review_status + 收编 iter/3 bug fix

**版本**: v0.1 · **日期**: 2026-05-27 · **分支**: `iter/4`
**对应**: 用户在 review iter/1 实际产物后认为"产品形态与流程不符合预期"，要求做减法。

---

## 0. 背景与动机

iter/1（merge `99afb6c`，2026-05-26）落地了一整套"产品文档子系统"：独立 `requirements` 实体 + 5 态状态机评审流 + 5 页固定 Wiki 骨架 + 需求↔Story 多对多。

实际使用后用户反馈：
- 需求文档应该"体现在每个需求任务详情中"，**不需要**独立的「产品需求」Tab
- **不需要** 产品 Wiki —— 这种东西用现有的 `documents`（自由目录树 + Markdown + 版本快照）子系统就够
- 评审流过重，简化为 **2 态**（待审核 / 已审核）即可
- Story 现有的 RichEditor 描述区**已足够承载需求文档**

同时，iter/3（Excalidraw 画板集成）在分支上沉淀了 **5 个真 bug fix**（SelectItem 防御、Vite cache 头、RichEditor / router 同步 import、dead_code allow），跟 drawings 主线无关，是浏览器 / dev 环境层面的稳定性修复，应该**单独并入 dev**。

iter/4 一口气解决这两件事：
1. **减法**：撤回 iter/1 主体（保留通用 PreviewDialog）
2. **微加**：work_items 加 `review_status` 列（极简 2 态评审）
3. **收编**：cherry-pick iter/3 上的 5 个 bug fix commits

iter/3 的 drawings 实施暂搁，待 iter/1 调整稳定后再决定 rebase / 重做 / 丢弃。

## 1. 关键决策清单（brainstorming 收敛）

| # | 决策点 | 选择 |
|---|---|---|
| 1 | Story 详情页是否够用作需求载体 | **够用**（现有 RichEditor 描述区，不加模板、不扩大独占整页） |
| 2 | 评审字段实现方式 | **独立列 `work_items.review_status`**，枚举 `pending / approved`，NULL 表"未提交评审" |
| 3 | Wiki 模块去留 | **整删**，docs 子系统完全替代 |
| 4 | 实施工作流 | 切 `iter/4` → spec → plan → 执行 → 合 dev |
| 5 | DB 清理策略 | **bootstrap P8 启动时 DROP，一口气清干净**（不可逆，但 demo 数据本来就是 seed 出来的） |
| 6 | iter/3 5 个 bug fix | 顺路 cherry-pick 一并合入 dev |

## 2. 范围

### 2.1 减法（撤 iter/1 主体）

| 类别 | 具体内容 |
|---|---|
| 数据库 | DROP 5 张表（`requirement_story_links` / `requirement_reviews` / `requirement_revisions` / `requirements` / `wiki_pages`，注意 FK 顺序）+ DROP COLUMN `projects.next_requirement_seq` |
| 后端实体 | 删 5 个 entity 文件：`requirement.rs` / `requirement_review.rs` / `requirement_revision.rs` / `requirement_story_link.rs` / `wiki_page.rs`；改 `entity/mod.rs` 去掉对应 pub mod；改 `entity/project.rs` 去掉 `next_requirement_seq` 字段 |
| 后端 handler | 删 `handlers/requirements.rs` / `handlers/wiki.rs`；改 `handlers/mod.rs` 去掉对应 pub mod；改 `main.rs` 去掉所有相关路由注册 |
| 后端 services | 删 `services/audit.rs` 里 `ACTION_REQUIREMENT_*` / `TARGET_REQUIREMENT` / `ACTION_WIKI_UPDATE` / `TARGET_WIKI_PAGE` 等常量 |
| 后端 entity::notification | 删 `KIND_REQUIREMENT_TRANSITION` 常量 |
| 后端 attachments | 改 `handlers/attachments.rs` 去掉 `target_type='requirement'` 与 `target_type='wiki_page'` 两条分支（resolve_project_id + ensure_can_read + upload role gate） |
| 前端 api | 删 `apps/admin/src/api/requirements.ts` / `apps/admin/src/api/wiki.ts` |
| 前端 view | 删 `views/project/ProjectRequirements.vue` / `RequirementDetail.vue` / `ProjectWiki.vue` |
| 前端 component | 删 `components/RequirementDialog.vue` |
| 前端 router | 删 4 条路由：`project-requirements` / `project-requirement-detail` / `project-wiki` / `project-wiki-page` |
| 前端 ProjectLayout | 删 2 个 Tab（产品需求 / 产品 Wiki）+ TAB_ALIAS 中对应 alias 项 |
| 前端 WorkItemDialog | 删 `linkedRequirements` 反向区段 + 对应 import + onMounted hook |
| seed-demo.py | 删 `DEMO_REQUIREMENTS` / `DEMO_WIKI_VISION` 常量 + `ensure_requirement / ensure_wiki_vision` 函数 + 主循环里的调用 |
| ✅ 保留 | `PreviewDialog` 通用文件预览组件（图片/PDF/视频/音频/文本）—— 是基础能力，跟 iter/1 没有耦合 |

### 2.2 加法（review_status 极简评审）

数据模型：

```sql
-- bootstrap P8 块（与 2.1 DROP 同一块）
ALTER TABLE work_items ADD COLUMN IF NOT EXISTS review_status VARCHAR(16);
```

值集合：`'pending' | 'approved' | NULL`（NULL = 未提交评审）

状态流转图：
```
       提交审核              标为已审
NULL ────────────▶ pending ─────────▶ approved
                      ▲                  │
                      └── 重新提交 ──────┘
                       (approved → pending)
```

3 条合法迁移：
1. `NULL → pending`（submit）
2. `pending → approved`（approve）
3. `approved → pending`（resubmit，需求文档持续打磨）

非法迁移返回 409 `当前状态不允许此操作`。

后端 endpoint：
| Method | Path | 描述 | 权限 |
|---|---|---|---|
| POST | `/work-items/:id/review/submit` | NULL or approved → pending | 任何项目成员 |
| POST | `/work-items/:id/review/approve` | pending → approved | OWNER / PM |

Audit 常量：
```rust
pub const ACTION_WORKITEM_REVIEW_SUBMIT: &str = "work_item.review.submit";
pub const ACTION_WORKITEM_REVIEW_APPROVE: &str = "work_item.review.approve";
```

不引入 notification（用户没要求；如果后续要"评审通过通知报告者"再加）。

实体：
```rust
// entity/work_item.rs Model 加字段
pub review_status: Option<String>,

// 末尾加常量
pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_APPROVED: &str = "approved";
pub const ALL_REVIEW_STATUSES: &[&str] = &[REVIEW_PENDING, REVIEW_APPROVED];

pub fn is_valid_review_status(s: &str) -> bool {
    ALL_REVIEW_STATUSES.contains(&s)
}

pub fn review_can_transition(from: Option<&str>, to: &str) -> bool {
    matches!(
        (from, to),
        (None | Some(REVIEW_APPROVED), REVIEW_PENDING)  // submit / resubmit
      | (Some(REVIEW_PENDING), REVIEW_APPROVED)         // approve
    )
}
```

前端 UI：
- `WorkItemDialog.vue` 在 `form.type === 'story'` 时显示评审区段：
  - 当前 `review_status` pill（颜色：pending=琥珀，approved=绿，NULL=灰带"未提交"占位）
  - 动作按钮：
    - NULL → `[提交审核]`（→ pending）
    - pending → `[标为已审]`（仅 OWNER/PM 可见）
    - approved → `[重新提交]`（→ pending）
- 看板 / 列表上不强制显示 pill（YAGNI，要看时点详情）

### 2.3 收编（iter/3 5 个 bug fix）

按提交时间顺序 cherry-pick 到 iter/4：

| Commit | 主题 |
|---|---|
| `cc46db8` | chore(backend): 消除 ALL_BUG_STATUSES / is_valid_bug_status dead_code warning |
| `186d3ec` | fix(admin): UiSelect 兼容老代码的空值 placeholder option |
| `1f13458` | fix(admin): vite dev 加 Cache-Control: no-store 规避 WSL2 Chrome ERR_CACHE_READ_FAILURE |
| `b224a61` | fix(admin): RichEditor 改同步 import 规避 dynamic chunk + Chrome cache 雷区 |
| `957570e` | fix(admin): router 全部改同步 import 根治 dynamic chunk cache 问题 |

这 5 个修复在 iter/3 实施 drawings 时陆续产生，跟 drawings 主线无关，单独并入 dev 后用户重启 admin / 刷浏览器即可受益。

## 3. 数据迁移（bootstrap P8）

在 `backend/src/bootstrap.rs::apply_migrations` 末尾追加 P8 块。**注意 DROP 顺序**：先删带 FK 的子表，再删父表。

```rust
        // ============ P8 iter/4 撤回 iter/1 + 加 review_status ============
        // 删 requirement 4 件套（子表先删）
        "DROP TABLE IF EXISTS requirement_story_links",
        "DROP TABLE IF EXISTS requirement_reviews",
        "DROP TABLE IF EXISTS requirement_revisions",
        "DROP TABLE IF EXISTS requirements",

        // 删 wiki_pages
        "DROP TABLE IF EXISTS wiki_pages",

        // 删 projects.next_requirement_seq 列
        "ALTER TABLE projects DROP COLUMN IF EXISTS next_requirement_seq",

        // work_items 加 review_status
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",
```

idempotent：所有语句都用 `IF EXISTS` / `IF NOT EXISTS`，可重复 boot。

## 4. API 蓝图

### 4.1 删除的 endpoint

`/api/projects/:id/requirements`、`/api/requirements/:id`、`/api/requirements/:id/{submit,approve,reject,archive,reopen}`、`/api/requirements/:id/{links,reviews}`、`/api/requirements/:req_id/links/:wi_id`、`/api/work-items/:id/requirements`、`/api/projects/:id/wiki/pages`、`/api/projects/:id/wiki/pages/:slug` —— 全部从 main.rs 移除。

### 4.2 新增的 endpoint

```
POST /api/work-items/:id/review/submit      body: {}    NULL or approved → pending
POST /api/work-items/:id/review/approve     body: {}    pending → approved
```

### 4.3 attachments 路径不变，但内部分支减少

`POST /api/attachments?target_type=&target_id=&...` 当前 target_type 白名单 6 种（work_item / document / requirement / wiki_page / test_case / test_run），本期收回到 4 种（work_item / document / test_case / test_run）。已挂在 requirement / wiki_page 上的旧附件理论上没有（demo 跑过的话有，但目标表都 DROP 了，FK 没生效，残留附件可手动清理）。

## 5. 前端 UI

### 5.1 改动清单

- 删 3 个 view（ProjectRequirements / RequirementDetail / ProjectWiki）
- 删 1 个 component（RequirementDialog）
- 删 2 个 api（requirements.ts / wiki.ts）
- 改 `ProjectLayout.vue`：tabs 数组 -2 项，TAB_ALIAS -2 项
- 改 `router/index.ts`：-4 个路由
- 改 `WorkItemDialog.vue`：
  - 删 `linkedRequirements` ref + `loadLinkedRequirements` 函数 + 反向显示区段
  - 删 `import { listWorkItemRequirements, REQUIREMENT_STATUS_META, type LinkedRequirement } from '@/api/requirements'`
  - 加 review_status pill + 操作按钮（仅 `form.type === 'story'` 时显示）

### 5.2 WorkItemDialog Story 评审 UI 示意

```
┌── Story STR-12 详情抽屉 ─────────────────────────────┐
│  [WEB-12]  用户中心改版                              │
│  类型: Story  状态: backlog  优先级: p2              │
│  评审: ● 未提交  [提交审核] ← 仅当 review_status=NULL │
│                                                       │
│  描述（RichEditor）：                                  │
│  ## 用户故事                                          │
│  作为 ...                                             │
│  ...                                                  │
└───────────────────────────────────────────────────────┘
```

pending 状态展示：
```
评审: 🟡 待审核  [标为已审] (仅 OWNER/PM)
```
（不做"撤回"按钮 —— YAGNI；如果误提交了，作者可以直接改 Story 文档，OWNER/PM 仍然能看到最新版本来 approve 或继续讨论）

approved 状态展示：
```
评审: ✅ 已审核 (审核人 @xxx · 2026-05-27 14:23)  [重新提交]
```

审核人 / 时间从 audit_log 反查（YAGNI：可以 v2 加专属字段）。MVP 阶段 pill 只显示当前状态，不显示审核人 —— v2 再加。

## 6. 权限

| 动作 | 允许角色 |
|---|---|
| Story 评审 `submit`（NULL → pending） | 任何项目成员 |
| Story 评审 `approve`（pending → approved） | OWNER / PM |
| Story 评审 `resubmit`（approved → pending） | 任何项目成员 |

权限校验沿用 `auth::project_role::ensure_role_in(...)` 和 `ensure_member(...)`。

## 7. 风险与权衡

| 风险 | 处理 |
|---|---|
| DROP TABLE 不可逆，iter/1 时 seed 的 demo 数据丢失 | demo 数据 seed 可重建，不影响生产（生产从未跑过 iter/1） |
| iter/3 5 个 bug fix cherry-pick 顺序敏感（commit 间可能有 dependency） | 按时间顺序 cherry-pick，有冲突手动解；冲突大概率发生在 vite.config.ts / router/index.ts（两个 fix 同时改） |
| WorkItemDialog 已嵌入 `linkedRequirements` 反向区段，删除时小心保留 `linkedTestCases` 等其它反向 | 精确删除 import + 状态字段 + 区段，不动 iter/2 加的 Bug 区 |
| `review_status` 是 nullable 列，已有 work_items 行的列默认 NULL，符合"未提交"语义 | 无需数据迁移 |
| approved → pending 是否真的允许？ | 允许。需求文档常需迭代，重新提交评审是合理诉求；UI 上"重新提交"按钮显式 |
| attachments target_type 缩窄到 4 种，已有指向 'requirement' / 'wiki_page' 的附件记录是孤儿 | bootstrap 不主动清理，下次 seed-demo 跑时所有 attachments 重建即可 |

## 8. 测试要点（手测路径）

- 数据库：`\dt` 看不到 5 张已删表；`\d work_items` 看到 review_status 列
- 后端：`cargo check` 0 errors + 0 unused warnings；`cargo run` 启动日志显示 P8 statements applied
- 前端：`pnpm type-check` 0 errors
- 路由：浏览器手动访问 `/projects/:id/requirements` 应跳回 `/` 或显示 404（路由表里没了）
- 评审 UI：
  - 新建 Story → 详情看到"未提交"pill + [提交审核] 按钮 → 点击 → 看到 pending pill
  - 切到 owner 账号 → 看到 [标为已审] 按钮 → 点击 → 看到 approved pill
  - approved 状态 → [重新提交] → 回到 pending pill
  - 非 OWNER/PM 调 approve endpoint → 403
- bug fix 验证：
  - 点开任意工作项编辑（type=story）→ Drawing/SelectItem 报错消失（虽然 DrawingLinkPanel 已删，但 UiSelect 防御保留）
  - RichEditor 同步加载，无 dynamic chunk fetch
  - 路由切换无 ERR_CACHE_READ_FAILURE
- seed-demo：`python3 scripts/seed-demo.py` 跑通，不再有 requirement/wiki 残余 log

## 9. 实施工作流

1. **iter/4 cherry-pick iter/3 5 个 fix**（独立 5 个 commit 保留 SHA 历史）
2. **schema 收尾**：bootstrap P8 块（DROP + ALTER）
3. **后端 entity / handler / 路由 / audit / notify 大扫除**
4. **前端 view / api / 组件 / 路由 / Tab / WorkItemDialog 大扫除**
5. **加 review_status entity 字段 + endpoint + UI**
6. **seed-demo.py 清理**
7. **编译 + 手测 + 合 dev**

## 10. iter/N+1 接口预留（YAGNI 但留方便后续）

- review_status 当前仅 Story 用，未来若 Task / Bug 也要评审，字段已经在 work_items 上，直接 reuse
- 如果用户后悔要回退 iter/4 → iter/1 状态：`git revert <iter/4 merge>` 即可（前提是 iter/4 用 no-ff 单 merge commit 形态合 dev）
- 若需要"审核人 / 审核时间"显式字段，可加 `reviewed_by: Option<i64>` / `reviewed_at: Option<DateTime>` 列

## 11. 验收清单（M1 ready 标准）

- [ ] 16 表 → **11 表**（删 5 张 requirement/wiki 表）
- [ ] `work_items.review_status` 列存在，类型 `varchar(16)`，可空
- [ ] `projects` 表无 `next_requirement_seq` 列
- [ ] `cargo check` 0 errors + 0 unused warnings
- [ ] `pnpm type-check` 0 errors
- [ ] 路由 `/projects/:id/requirements*` 与 `/projects/:id/wiki*` 不可访问（404 或 redirect）
- [ ] WorkItemDialog Story 评审 4 步流转 OK（NULL → pending → approved → pending）
- [ ] `POST /work-items/:id/review/approve` 由 dev 角色调用 → 403
- [ ] 5 个 cherry-pick fix 生效（UiSelect / cache header / RichEditor 同步 / router 同步 / dead_code allow）
- [ ] seed-demo.py 跑通无报错，不再 seed requirement / wiki 数据

---

**审阅状态**：待用户验收 spec 文件后，进入 writing-plans 阶段拆步骤实施。
