# iter/3 画板移植到 dev 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 iter/3 的 Excalidraw 画板（0.18+缩略图修复+卡片美化）干净移植到主线，砍掉 requirement/wiki 依赖，只支持 work_item 关联。

**Architecture:** 在 `iter/6`（已从 dev 切）上，用 `git checkout iter/3 -- <文件>` 整批取画板文件，再砍 requirement/wiki 依赖（保留 drawing_link 多态、仅放行 work_item）+ 在 dev 基线接线集成。后端→excalidraw→前端→整体验证，分阶段每步可验证。

**Tech Stack:** Rust/Axum/SeaORM（后端）+ Vue3/Vite（admin）+ React19/Vite/Excalidraw 0.18（excalidraw 子项目）。

**分支：** `iter/6`（已切）。验证用 dev 主库（无需临时库）。

**设计依据：** [docs/superpowers/specs/2026-06-02-drawings-migrate-to-dev-design.md](../specs/2026-06-02-drawings-migrate-to-dev-design.md)

---

## 前置说明（执行前必读）

- **参照源**：iter/3 已有完整画板接线。任何"接线"步骤先看 iter/3 对应文件：`git show iter/3:<path>`，把 drawings 相关段落搬到 dev 基线、**去掉 requirement/wiki 部分**。
- **取文件**：`git checkout iter/3 -- <path>` 直接把 iter/3 版文件覆盖到工作区（这些文件 dev 没有，等于新增）。
- 每个任务结束 commit，message 前缀 `feat(iter/6:drawings)`。
- 验证服务：PG(5434, dev 主库 worksy)、backend(18090)、admin(5273)、excalidraw dev(5274)。

---

## File Structure（改动地图）

| 文件 | 操作 | 任务 |
|---|---|---|
| `backend/src/entity/drawing.rs`、`drawing_link.rs`、`drawing_revision.rs` | 取 iter/3 + 改 drawing_link 去常量 | T1,T2 |
| `backend/src/entity/mod.rs` | 注册 3 entity | T1 |
| `backend/src/entity/project.rs` | 加 `next_drawing_seq` | T3 |
| `backend/src/handlers/drawings.rs` | 取 iter/3 + 砍 req/wiki 分支与反向查询 | T1,T2 |
| `backend/src/handlers/mod.rs` | 注册 drawings | T1 |
| `backend/src/main.rs` | 加 drawings 路由（不含 req/wiki 反向） | T3 |
| `backend/src/bootstrap.rs` | 末尾加 drawings 3 表 + next_drawing_seq；缩略图目录 | T3 |
| `apps/excalidraw/**` | 整取 iter/3（0.18 子项目） | T5 |
| `apps/admin/src/api/drawings.ts` | 取 iter/3 + DrawingTargetType 去 req/wiki | T6 |
| `apps/admin/src/components/drawing/**` | 取 iter/3 + DrawingLinkPanel 去 req/wiki UI | T6 |
| `apps/admin/src/views/project/DrawingDetail.vue`、`ProjectDrawings.vue` | 取 iter/3 | T6 |
| `apps/admin/src/router/index.ts` | 加画板路由 | T7 |
| `apps/admin/src/views/project/ProjectLayout.vue` | 加画板 Tab | T7 |
| `apps/admin/src/components/WorkItemDialog.vue` | 嵌 DrawingLinkPanel | T7 |
| `apps/admin/vite.config.ts` | 加 `/excalidraw` proxy | T7 |
| `scripts/build-prod.sh` | 加 excalidraw 构建 | T8 |

---

## Task 1：后端取画板文件 + entity/handler 注册

**Files:** entity/drawing{,_link,_revision}.rs、handlers/drawings.rs、entity/mod.rs、handlers/mod.rs

- [ ] **Step 1：取后端画板文件**
```bash
cd /home/karl/Working/creation/working
git checkout iter/3 -- backend/src/entity/drawing.rs backend/src/entity/drawing_link.rs backend/src/entity/drawing_revision.rs backend/src/handlers/drawings.rs
```

- [ ] **Step 2：entity/mod.rs 注册**

看 `git show iter/3:backend/src/entity/mod.rs | grep drawing`，把 `pub mod drawing;` `pub mod drawing_link;` `pub mod drawing_revision;` 三行加到 dev 的 `backend/src/entity/mod.rs`（按字母序插入，与现有 `pub mod document;` 等并列）。

- [ ] **Step 3：handlers/mod.rs 注册**

把 `pub mod drawings;` 加到 dev 的 `backend/src/handlers/mod.rs`（与现有 handler 并列）。

- [ ] **Step 4：暂不 commit，先到 T2 去依赖后再 cargo check**

> 此刻 cargo check 会因 drawings.rs 引用 requirement/wiki + main 未接线而报错，预期，T2/T3 修。

---

## Task 2：后端去依赖（砍 requirement/wiki）

**Files:** handlers/drawings.rs、entity/drawing_link.rs

- [ ] **Step 1：drawing_link.rs 删 req/wiki 常量**

打开 `backend/src/entity/drawing_link.rs`，找到 `TARGET_REQUIREMENT`、`TARGET_WIKI_PAGE` 常量定义并删除（保留 `TARGET_WORK_ITEM`）。把 `is_valid_target_type` 改为只放行 work_item：
```rust
pub fn is_valid_target_type(t: &str) -> bool {
    t == TARGET_WORK_ITEM
}
```
（`target_type`/`target_id` 多态字段保留不动。）

- [ ] **Step 2：drawings.rs 删 req/wiki import 与分支**

`backend/src/handlers/drawings.rs`：
- 删 import 里的 `requirement`、`wiki_page`（原 L21）和 `TARGET_REQUIREMENT, TARGET_WIKI_PAGE`（原 L32），只留 `work_item` / `TARGET_WORK_ITEM`
- 删 `list_drawings_for_target`（或 link 校验处）里的 `TARGET_REQUIREMENT =>` 和 `TARGET_WIKI_PAGE =>` 分支（原 L543-569），只留 work_item 分支
- 删 `list_requirement_drawings`、`list_wiki_page_drawings` 两个 pub 函数（原 L780-806）

- [ ] **Step 3：cargo check**

Run: `cd backend && cargo check 2>&1 | tail -20`
Expected: 仅剩"main 未接线/unused"类错误或全过；**不应再有 requirement/wiki 相关错误**。若有残留 req/wiki 引用，按报错删净。

- [ ] **Step 4：commit**
```bash
git add backend/src/entity/drawing.rs backend/src/entity/drawing_link.rs backend/src/entity/drawing_revision.rs backend/src/handlers/drawings.rs backend/src/entity/mod.rs backend/src/handlers/mod.rs
git commit -m "feat(iter/6:drawings): 取后端画板文件 + 砍 requirement/wiki 依赖(保留多态仅 work_item)"
```

---

## Task 3：后端集成（路由 + 建表 + 字段）

**Files:** main.rs、bootstrap.rs、entity/project.rs

- [ ] **Step 1：entity/project.rs 加字段**

参照 `git show iter/3:backend/src/entity/project.rs | grep next_drawing_seq`，在 dev 的 `backend/src/entity/project.rs` Model 加 `pub next_drawing_seq: i64,`（与 `next_work_item_seq` 等并列）。

- [ ] **Step 2：main.rs 加 drawings 路由（不含 req/wiki 反向）**

参照 `git show iter/3:backend/src/main.rs`（drawings 段，原 L248-294），把 drawings 路由搬到 dev 的 main.rs（项目级/资源级路由处）：list/create、get/patch/delete、snapshot、revisions、`drawing-revisions/:id`、links（get/post/delete）、`/work-items/:id/drawings`、thumbnail（post/get）。**不要**搬 `/requirements/:id/drawings`、`/wiki-pages/:id/drawings`。

- [ ] **Step 3：bootstrap.rs 末尾加 drawings 迁移**

参照 `git show iter/3:backend/src/bootstrap.rs`（iter/3 Excalidraw 段：`next_drawing_seq` + drawings/drawing_revisions/drawing_links 三表 + 索引），把这段追加到 dev 的 `apply_migrations` 的 `migrations` 数组**末尾**。同时 `ensure_upload_dir` 已建 `drawing-thumbnails`（dev 版若无则补：`std::fs::create_dir_all(Path::new(upload_dir).join("drawing-thumbnails"))`）。

- [ ] **Step 4：cargo check 绿**

Run: `cd backend && cargo check 2>&1 | tail -10`
Expected: PASS（无报错）。

- [ ] **Step 5：commit**
```bash
git add backend/src/main.rs backend/src/bootstrap.rs backend/src/entity/project.rs
git commit -m "feat(iter/6:drawings): 后端集成 — drawings 路由 + bootstrap 建 3 表 + next_drawing_seq"
```

---

## Task 4：后端运行验证（dev 主库）

- [ ] **Step 1：起 backend（连 dev 主库 worksy）**
```bash
cd backend && cargo build 2>&1 | tail -3
pkill -x worksy-backend 2>/dev/null; sleep 1
nohup env --chdir="$PWD" ./target/debug/worksy-backend > /tmp/worksy-logs/backend.log 2>&1 & disown
for i in $(seq 1 20); do curl -s --max-time 2 http://localhost:18090/api/health 2>/dev/null | grep -q '"ok"' && break; sleep 2; done
tail -6 /tmp/worksy-logs/backend.log
```
Expected: `schema migrations applied`（含 drawings 表）+ listening + health ok。

- [ ] **Step 2：drawings CRUD + work_item link 冒烟**
```bash
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"username":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
# 取一个项目 id
PID=$(curl -s http://localhost:18090/api/projects -H "Authorization: Bearer $TOKEN" | grep -oE '"id":[0-9]+' | head -1 | cut -d: -f2)
# 建画板
curl -s -X POST http://localhost:18090/api/projects/$PID/drawings -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"title":"移植冒烟"}' | head -c 300
# 列画板
curl -s http://localhost:18090/api/projects/$PID/drawings -H "Authorization: Bearer $TOKEN" | head -c 300
```
Expected: 建/列成功，key 形如 `<KEY>-DRW-1`。
> 若 boss 账号不存在（worksy 主库可能没有），先 `curl POST /api/auth/register` 注册或用现有账号。

- [ ] **Step 3：commit（无代码改动则跳过；如补了 seed/account 处理则 commit）**

---

## Task 5：excalidraw 子项目整搬

**Files:** `apps/excalidraw/**`

- [ ] **Step 1：取整个 excalidraw 子项目**
```bash
git checkout iter/3 -- apps/excalidraw
```

- [ ] **Step 2：装依赖 + type-check + build**
```bash
cd apps/excalidraw && pnpm install 2>&1 | tail -5
pnpm type-check
pnpm build 2>&1 | tail -5
```
Expected: install 成功、type-check 绿、build 出 dist。

- [ ] **Step 3：commit**
```bash
git add apps/excalidraw
git commit -m "feat(iter/6:drawings): 整搬 excalidraw 0.18 子项目(self-host+中文+字体+缩略图修复)"
```

---

## Task 6：前端取画板文件 + 去依赖

**Files:** api/drawings.ts、components/drawing/**、DrawingDetail.vue、ProjectDrawings.vue

- [ ] **Step 1：取前端画板文件**
```bash
git checkout iter/3 -- apps/admin/src/api/drawings.ts apps/admin/src/components/drawing apps/admin/src/views/project/DrawingDetail.vue apps/admin/src/views/project/ProjectDrawings.vue
```

- [ ] **Step 2：api/drawings.ts 去 req/wiki**

`apps/admin/src/api/drawings.ts`：
- `DrawingTargetType` 改为 `export type DrawingTargetType = 'work_item'`
- 删 `listRequirementDrawings`、`listWikiPageDrawings` 两个 export 函数

- [ ] **Step 3：DrawingLinkPanel.vue 去 req/wiki UI**

`apps/admin/src/components/drawing/DrawingLinkPanel.vue`：删关联 requirement/wiki 的选项/分支，只留 work_item 关联（target_type 固定 work_item）。

- [ ] **Step 4：type-check**

Run: `cd apps/admin && pnpm type-check 2>&1 | tail -15`
Expected: 仅剩"未被引用/router 未接线"类（T7 修）；无 req/wiki 类型错误。

- [ ] **Step 5：commit**
```bash
git add apps/admin/src/api/drawings.ts apps/admin/src/components/drawing apps/admin/src/views/project/DrawingDetail.vue apps/admin/src/views/project/ProjectDrawings.vue
git commit -m "feat(iter/6:drawings): 取前端画板文件 + api/LinkPanel 去 req/wiki"
```

---

## Task 7：前端集成（路由 + Tab + 嵌入 + proxy）

**Files:** router/index.ts、ProjectLayout.vue、WorkItemDialog.vue、vite.config.ts

- [ ] **Step 1：router 加画板路由**

参照 `git show iter/3:apps/admin/src/router/index.ts`（drawings 路由段），把 `projects/:id/drawings`（ProjectDrawings）+ `drawings/:drwId`（DrawingDetail）路由搬到 dev 的 router（项目子路由处 + import）。

- [ ] **Step 2：ProjectLayout 加画板 Tab**

参照 `git show iter/3:apps/admin/src/views/project/ProjectLayout.vue`（画板 Tab 段），在 dev 的 ProjectLayout 的 tabs 数组加 `{ value: 'project-drawings', label: '画板' }`（+ detail 路由名映射）。

- [ ] **Step 3：WorkItemDialog 嵌 DrawingLinkPanel**

参照 iter/3 的 DrawingLinkPanel 嵌入方式，在 dev 的 `WorkItemDialog.vue` 编辑模式合适区段（如附件区附近）嵌入：
```vue
<DrawingLinkPanel :target-type="'work_item'" :target-id="form.id" />
```
并 import `DrawingLinkPanel`（from `@/components/drawing`）。仅编辑模式（有 id）显示。

- [ ] **Step 4：vite.config 加 proxy**

`apps/admin/vite.config.ts` 的 `server.proxy` 加：
```ts
'/excalidraw': { target: 'http://localhost:5274', changeOrigin: true },
```

- [ ] **Step 5：type-check 绿**

Run: `cd apps/admin && pnpm type-check`
Expected: PASS。

- [ ] **Step 6：commit**
```bash
git add apps/admin/src/router/index.ts apps/admin/src/views/project/ProjectLayout.vue apps/admin/src/components/WorkItemDialog.vue apps/admin/vite.config.ts
git commit -m "feat(iter/6:drawings): 前端集成 — 路由/画板 Tab/WorkItemDialog 嵌 LinkPanel/vite proxy"
```

---

## Task 8：生产构建脚本集成

**Files:** scripts/build-prod.sh

- [ ] **Step 1：build-prod.sh 加 excalidraw 构建**

参照 `git show iter/3:scripts/build-prod.sh`，把 `build_excalidraw()` 及其在 `all` 流程中的调用搬到 dev 的 build-prod.sh。

- [ ] **Step 2：验证脚本语法**

Run: `bash -n scripts/build-prod.sh && echo OK`
Expected: OK。

- [ ] **Step 3：commit**
```bash
git add scripts/build-prod.sh
git commit -m "feat(iter/6:drawings): build-prod 纳入 excalidraw 构建"
```

---

## Task 9：整体验证（headless 截图）

- [ ] **Step 1：起全栈**
```bash
# backend 已起(T4)；起 excalidraw dev + admin
cd apps/excalidraw && nohup pnpm dev > /tmp/worksy-logs/exc-dev.log 2>&1 & disown
cd /home/karl/Working/creation/working/apps/admin && (ss -lnt 'sport = :5273' | grep -q LISTEN || nohup pnpm dev > /tmp/worksy-logs/admin.log 2>&1 & disown)
sleep 5
for p in 5434 18090 5274 5273; do ss -lnt "sport = :$p" | grep -q LISTEN && echo ":$p UP" || echo ":$p DOWN"; done
```
Expected: 四端口 UP。

- [ ] **Step 2：截图验证画板列表 + 编辑器**

建画板后 headless 截图（带 token 经 admin proxy），确认：画板编辑器中文渲染、工具栏全、卡片美化样式。
```bash
TOKEN=$(cat /tmp/worksy-logs/boss_token.txt 2>/dev/null || curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"username":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
DID=$(curl -s http://localhost:18090/api/projects/$PID/drawings -H "Authorization: Bearer $TOKEN" | grep -oE '"id":[0-9]+' | head -1 | cut -d: -f2)
google-chrome --headless=new --no-sandbox --window-size=1500,950 --virtual-time-budget=18000 \
  --screenshot=/tmp/worksy-logs/migrate-board.png "http://localhost:5273/excalidraw/index.html?id=$DID&token=$TOKEN"
```
Expected: 用 Read 看截图——画板编辑器渲染、中文界面、不裂。

- [ ] **Step 3：手动验收清单**

浏览器（admin → 项目 → 画板 Tab）：列表缩略图正常 → 新建/打开 → 画图保存 → 保存版本自动更新缩略图 → 字体切换 → 卡片美化；WorkItemDialog 关联画板。

- [ ] **Step 4：门禁 + 回归**
```bash
cd backend && cargo check
cd ../apps/admin && pnpm type-check
cd ../excalidraw && pnpm type-check && pnpm build
```
Expected: 全绿。dev 现有功能（看板/工作项/测试/文档）冒烟不受影响。

- [ ] **Step 5：最终 commit（如有验证期微调）**

---

## 完成定义（DoD）

- [ ] 画板功能在 iter/6（dev 基线）全可用：CRUD/快照/缩略图/work_item 关联/中文字体
- [ ] requirement/wiki 依赖全砍净（cargo check + type-check 无残留）
- [ ] drawing_link 保留多态、仅放行 work_item
- [ ] 三处门禁绿；dev 现有功能无回归
- [ ] 全程 commit 在 iter/6，前缀 `feat(iter/6:drawings)`

## 风险与回退

- bootstrap drawings 迁移与 dev 现有顺序：纯新增表加末尾，IF NOT EXISTS 幂等
- WorkItemDialog 嵌入点结构差异：对照 dev 实际结构找区段
- excalidraw 0.18：子项目独立整搬，已在 iter/3 验证
- 若某步出错：按 systematic-debugging 定位；iter/6 是独立分支，dev 不受影响
