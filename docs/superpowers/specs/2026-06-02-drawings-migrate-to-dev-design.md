# iter/3 画板移植到 dev — 设计稿

- **日期**：2026-06-02
- **分支**：`iter/6`（从 dev 切）
- **状态**：设计待评审
- **缘起**：把 iter/3 的 Excalidraw 画板（0.18 升级 + 缩略图修复 + 卡片美化）干净并入主线 dev

---

## Context（背景）

iter/3 的画板功能已在临时库验收通过（含 Excalidraw 0.18 升级 + React 19 + self-host + 中文、collaborators 崩溃修复、缩略图裂开修复、卡片美化）。现需进主线 dev。

**硬 `git merge iter/3 → dev` 不可行**（已实测）：iter/3 仍带着 dev 已于 iter/4 撤掉的 requirement/wiki 子系统，merge 会带回 13 个文件 + 8 文件冲突（含 bootstrap.rs/main.rs），僵尸复活 iter/4 的撤回。

**正道**：从 dev 切 `iter/6`，只搬画板、砍掉对 requirement/wiki 的依赖。

## 决策记录

- **去依赖方式**：保留 `drawing_link` 多态框架（`target_type` + `target_id`），只砍 requirement/wiki 的具体实现（常量/校验分支/反向查询），当前只支持 `work_item`。将来 dev 若加回 requirement 或别的 target，加个分支即可，不必重构表。
- **分支**：`iter/6`（按 roadmap 的 iter/N 命名空间）。
- **执行策略**：`git checkout iter/3 -- <画板文件>` 整批取文件（比 cherry-pick 干净——不带 requirement 依赖的 commit 历史/冲突），再改去依赖 + 配套集成。
- **验证用 dev 主库**（不再建临时库）：dev 已无 module 炸点（昨日已修 commit 890c317），drawings 是纯新增表、与 dev 现有 schema 不冲突。

## 移植清单（从 iter/3 取）

**后端文件（直接取）**
- `backend/src/entity/drawing.rs`、`drawing_link.rs`、`drawing_revision.rs`
- `backend/src/handlers/drawings.rs`

**前端文件（直接取）**
- `apps/admin/src/api/drawings.ts`
- `apps/admin/src/components/drawing/`（`DrawingDialog.vue`、`DrawingLinkPanel.vue`、`DrawingSnapshotDialog.vue`、`index.ts`）
- `apps/admin/src/views/project/DrawingDetail.vue`、`ProjectDrawings.vue`

**excalidraw 子项目（整个取）**
- `apps/excalidraw/`（0.18 + self-host + 中文 + 缩略图修复版；含 `src/`、`index.html`、`package.json`、`pnpm-lock.yaml`、`vite.config.ts`、`tsconfig.json`、`scripts/copy-excalidraw-assets.mjs`、`.gitignore`）

## 配套集成（在 dev 基线上接线）

**后端**
- `entity/mod.rs`：注册 `drawing`、`drawing_link`、`drawing_revision`
- `handlers/mod.rs`：注册 `drawings`
- `main.rs`：加 drawings 路由（CRUD/snapshot/revisions/links/thumbnail + `/work-items/:id/drawings` 反向查询）；**不加** `/requirements/:id/drawings`、`/wiki-pages/:id/drawings`
- `bootstrap.rs`：末尾追加 drawings 3 表建表 + `ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_drawing_seq`（drawings 是纯新增，加在迁移序列末尾不冲突）；建上传缩略图目录（`ensure_upload_dir` 加 drawing-thumbnails）
- `entity/project.rs`：加 `next_drawing_seq` 字段

**前端**
- `router/index.ts`：加 `projects/:id/drawings` + `drawings/:drwId` 路由
- `views/project/ProjectLayout.vue`：加「画板」Tab
- `components/WorkItemDialog.vue`：嵌入 `DrawingLinkPanel`（work_item 关联）
- `apps/admin/vite.config.ts`：加 `/excalidraw` proxy（→ excalidraw dev）
- `scripts/build-prod.sh`：加 excalidraw 构建步骤

## 去依赖改动（砍 requirement/wiki）

**后端**
- `handlers/drawings.rs`：删 `requirement`/`wiki_page` import（L21/32）、`list_drawings_for_target` 的 `TARGET_REQUIREMENT`/`TARGET_WIKI_PAGE` 分支（L543-569）、`list_requirement_drawings`/`list_wiki_page_drawings` 函数（L780-806）
- `entity/drawing_link.rs`：删 `TARGET_REQUIREMENT`、`TARGET_WIKI_PAGE` 常量；`is_valid_target_type` 只认 `TARGET_WORK_ITEM`（**多态表结构 target_type/target_id 保留不动**）

**前端**
- `api/drawings.ts`：`DrawingTargetType` 只留 `'work_item'`；删 `listRequirementDrawings`、`listWikiPageDrawings`
- `components/drawing/DrawingLinkPanel.vue`：删 requirement/wiki 关联 UI，只留 work_item 关联

## 验证（dev 主库）

1. 后端起：`cargo build` + 启动，确认 drawings 3 表建好、`schema migrations applied`、health ok
2. 后端链路：登录 → 建项目 → drawings CRUD（list/create/get/update/delete）、snapshot/revisions、thumbnail upload+get、work_item link
3. 前端：画板 Tab → 列表（缩略图正常不裂）→ 新建/打开 → excalidraw 编辑器（中文 + 字体）→ 画图保存 → 保存版本自动更新缩略图 → 卡片美化样式
4. work_item 关联：WorkItemDialog 里 DrawingLinkPanel 关联画板正常
5. 门禁：后端 `cargo check`、admin `pnpm type-check`、excalidraw `pnpm type-check` + `pnpm build` 全绿
6. 回归：dev 现有功能（看板/工作项/测试用例/文档等）不受影响（drawings 纯新增）

## 风险与应对

| 风险 | 应对 |
|---|---|
| bootstrap drawings 迁移与 dev 现有迁移顺序 | drawings 是纯新增表，加在迁移序列末尾；建表 IF NOT EXISTS 幂等 |
| DrawingLinkPanel 嵌入点（dev 的 WorkItemDialog 结构与 iter/3 不同） | 实现时对照 dev 的 WorkItemDialog，找合适区段嵌入 |
| excalidraw 0.18 + React 19 在 dev 的依赖 | 子项目独立（apps/excalidraw 自带 package.json/lock），整搬即可，已在 iter/3 验证 |
| drawing_link 多态校验 | 保留 target_type 多态，is_valid_target_type 仅放行 work_item |

## 参考
- iter/3 画板原始设计：`docs/superpowers/specs/2026-05-26-iter3-drawings-design.md`
- 0.18 升级：`docs/superpowers/specs/2026-06-01-excalidraw-0.18-upgrade-cjk-fonts-design.md`
- iter/3↔dev 不兼容分析、画板各项修复细节：roadmap memory `project_roadmap_post_v0_1.md` 的 iter/3 段
