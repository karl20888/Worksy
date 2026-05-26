# iter/3 设计稿 — Excalidraw 画板集成(原 #4 Pencil 路线)

**版本**: v0.1 · **日期**: 2026-05-26 · **分支**: `iter/3`
**对应**: v0.1.0 → 路线图 #4 Pencil。iter/1（产品文档）和 iter/2（测试端）已合并到 dev。

---

## 0. 背景与定位

路线图 #4 原本是「集成 Pencil」线框工具，但 Pencil 桌面版自 2018 年后几乎停更。本期把"Pencil 集成"演化为**「Worksy 内嵌画板能力」**，技术选型为 **Excalidraw**：

- 开源、社区活跃、React 库 `@excalidraw/excalidraw` 稳定可靠
- JSON 格式，便于后端存 JSONB + 版本快照
- 官方支持导出 PNG/SVG，可做缩略图
- 视觉风格与 Worksy 现有的轻量设计一致

iter/1 给 requirements 留了 `requirement_revisions`，iter/2 没有版本相关能力。iter/3 把"画板 + 版本快照 + 多对多挂载"三件事一并落地。

## 1. 关键决策清单（brainstorming 收敛）

| # | 决策点 | 选择 |
|---|---|---|
| 1 | iter/3 主题 | 路线图 #4，但换骨为 **Excalidraw 集成**（Pencil 桌面版已停更） |
| 2 | 画板实体 | **独立 drawings 表**，可被多处引用（类比 iter/1 requirements / iter/2 test_cases） |
| 3 | Vue × Excalidraw 集成路径 | **iframe + postMessage**（apps/excalidraw 子项目，React build） |
| 4 | 版本/协作 | **单用户 + 显式快照**（drawing_revisions），不做实时协作 |
| 5 | 缩略图 | 前端 Excalidraw 导出 PNG → 走现有 attachments 通道 |
| 6 | target 多态关联 | 一张 `drawing_links` 表 + `target_type` 区分（requirement / work_item / wiki_page） |

## 2. 范围

iter/3 一气呵成。**比 iter/1+2 略轻量**：数据模型只 3 张新表，主要工程量在 React 子项目搭建 + iframe 通信。

| # | 模块 | 一句话 |
|---|---|---|
| 2.1 | drawings 实体 | 独立表 + content_json JSONB + thumbnail_attachment_id 引用 + 单用户编辑 |
| 2.2 | drawing_revisions 快照 | 显式生成（用户点"保存版本"按钮），列表与回放 |
| 2.3 | drawing_links 多态关联 | 一张 link 表挂多种 target，反向查询完整 |
| 2.4 | apps/excalidraw React 子项目 | 独立 Vite 项目内嵌 Excalidraw，iframe 暴露给 admin |
| 2.5 | apps/admin 接入 | 新 Tab + 列表/详情页 + DrawingLinkPanel 通用挂载组件，注入 WorkItemDialog / RequirementDetail / ProjectWiki |

**不在本期**：实时多人协作 / 自动版本快照 / 跨项目画板复用 / 移动端编辑 / 离线编辑。

## 3. 数据模型

### 3.1 新建表

#### `drawings` — 画板实体

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| project_id | BIGINT NOT NULL | FK projects |
| key | VARCHAR(64) UNIQUE NOT NULL | `<PROJ_KEY>-DRW-<seq>`，事务原子取自 `projects.next_drawing_seq` |
| title | VARCHAR(255) NOT NULL DEFAULT '未命名画板' | |
| content_json | JSONB NOT NULL DEFAULT '{}'::jsonb | Excalidraw 完整 scene JSON |
| thumbnail_path | VARCHAR(255) | 缩略图本地路径，可空（见 §8） |
| author_id | BIGINT NOT NULL | FK users |
| created_at / updated_at / deleted_at | TIMESTAMPTZ | 标准三件套 |

索引：`(project_id, deleted_at)`、`(author_id)`、`key` unique。

`projects` 加列 `next_drawing_seq BIGINT NOT NULL DEFAULT 1`（对齐 next_*_seq 模式）。

#### `drawing_revisions` — 显式版本快照

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| drawing_id | BIGINT NOT NULL | FK drawings |
| title_snap | VARCHAR(255) NOT NULL | 快照那一刻的 title |
| content_json_snap | JSONB NOT NULL | 快照那一刻的完整 content_json |
| snapshotted_by | BIGINT NOT NULL | FK users |
| note | TEXT | 用户输入的版本备注 |
| created_at | TIMESTAMPTZ NOT NULL | |

索引：`(drawing_id, created_at DESC)`。

#### `drawing_links` — 多态多对多关联

| 列 | 类型 | 说明 |
|---|---|---|
| drawing_id | BIGINT NOT NULL | FK drawings |
| target_type | VARCHAR(32) NOT NULL | `requirement | work_item | wiki_page` |
| target_id | BIGINT NOT NULL | 目标 id（不加 FK，多态） |
| org_id | BIGINT NOT NULL DEFAULT 1 | |
| linked_by | BIGINT NOT NULL | FK users |
| created_at | TIMESTAMPTZ NOT NULL | |

复合主键 `(drawing_id, target_type, target_id)`。
索引 `(target_type, target_id)` — 用于反向查询「这个 target 挂了哪些画板」。

后端在 INSERT 时校验 `target_type` 合法 + 目标存在；多态 FK 由业务层保证。

### 3.2 扩展现有表

- `projects` + `next_drawing_seq`
- `attachments`：target_type 已支持 `requirement / wiki_page / work_item / document / test_case / test_run`，**本期不再扩**——缩略图直接作为 attachment 上传（`target_type='drawing'` 在 attachments 表里需要新增，但其语义和 thumbnail_attachment_id 重复，本期决定走「不挂 attachment 到 drawing，直接把 attachment_id 写到 drawings.thumbnail_attachment_id」）

### 3.3 迁移策略

走 `bootstrap::ensure_schema` 的 `IF NOT EXISTS` 风格，纯新增，无破坏性 ALTER，无历史数据迁移。

## 4. Excalidraw 集成路径

### 4.1 子项目 apps/excalidraw

新增 React 子项目：

```
apps/excalidraw/
├── package.json         (react, react-dom, @excalidraw/excalidraw, vite, @vitejs/plugin-react)
├── vite.config.ts       (base: '/excalidraw/', server.port: 5274)
├── index.html
├── tsconfig.json
└── src/
    ├── main.tsx         (createRoot + 解析 URL params)
    ├── App.tsx          (Excalidraw + postMessage 通信)
    └── api.ts           (fetch drawing / patch drawing 用 token)
```

启动流程：
1. URL：`/excalidraw/index.html?id=<drawing_id>&token=<jwt>`
2. App 启动时 fetch `/api/drawings/:id` 拿 content_json
3. 注入到 `<Excalidraw initialData={...} />`
4. `onChange` 收 scene → debounce 1s → `window.parent.postMessage({ type: 'drawing-changed', json })`
5. 父 Vue 收消息 → PATCH `/api/drawings/:id` { content_json }
6. 父发 `{ type: 'export-png' }` → 子调 `exportToBlob` → postMessage 回 base64 PNG
7. 父收 PNG → POST attachments → 拿 attachment_id → PATCH drawings 的 thumbnail_attachment_id

### 4.2 Vue admin 端

#### 路由
```
/projects/:id/drawings              新 Tab "画板"
/projects/:id/drawings/:drwId       画板详情 + iframe 编辑
```

#### 新组件
- `apps/admin/src/views/project/ProjectDrawings.vue` — 画板列表（缩略图卡片网格）
- `apps/admin/src/views/project/DrawingDetail.vue` — 标题 + iframe + 版本快照面板 + 关联列表
- `apps/admin/src/components/drawing/DrawingDialog.vue` — 创建/重命名
- `apps/admin/src/components/drawing/DrawingLinkPanel.vue` — 通用挂载组件
- `apps/admin/src/components/drawing/DrawingSnapshotDialog.vue` — 弹出输入 note 创建快照

#### 嵌入点（DrawingLinkPanel）
- `WorkItemDialog.vue`：Story/Task/Bug 类型都显示"关联画板"区段
- `RequirementDetail.vue`：在「关联 Story」区段下方加"关联画板"
- `ProjectWiki.vue`：每页 wiki 下方"关联画板"

### 4.3 Build 与部署

- `apps/excalidraw/package.json` 加独立 `build` script
- `scripts/build-prod.sh`：先 `cd apps/excalidraw && pnpm install && pnpm build`，再 `cd apps/admin && pnpm build`
- backend `main.rs` 若 `STATIC_DIR` 已设置，需要额外挂载 `apps/excalidraw/dist` → `/excalidraw/`（通过 ServeDir 二次挂或专门的路由前缀）
- dev 模式：admin Vite dev (`:5273`) proxy `/excalidraw` → `:5274`（apps/excalidraw 的 Vite dev）

具体 dev/prod 部署细节：
- **dev**：`pnpm dev` 在 apps/excalidraw 启 `:5274`，apps/admin 的 `vite.config.ts` 加 `proxy: { '/excalidraw': 'http://localhost:5274' }`
- **prod**：build 后两个 dist 都被 backend 静态服务

## 5. API 蓝图

前缀统一 `/api`。

```
# 画板 CRUD
POST   /projects/:id/drawings              新建空画板
GET    /projects/:id/drawings?q=&author=   列表（不返 content_json，仅元数据 + thumbnail URL）
GET    /drawings/:id                        详情（含 content_json）
PATCH  /drawings/:id                        改 title / content_json / thumbnail_attachment_id
DELETE /drawings/:id                        软删

# 版本快照
POST   /drawings/:id/snapshot               body: { note? }
GET    /drawings/:id/revisions              快照列表（不返 content_json_snap）
GET    /drawing-revisions/:rid              单快照详情（含 content_json_snap）

# 多态关联
POST   /drawings/:id/links                  body: { target_type, target_id }
DELETE /drawings/:id/links/:target_type/:target_id
GET    /drawings/:id/links                  画板挂的所有 target

# 反向查询
GET    /requirements/:id/drawings           某需求挂的画板
GET    /work-items/:id/drawings             某工作项挂的画板
GET    /wiki-pages/:id/drawings             某 wiki 页挂的画板

# 缩略图（见 §8）
POST   /drawings/:id/thumbnail              multipart file= 上传 PNG，落地后更新 thumbnail_path
GET    /drawings/:id/thumbnail              流式返回 PNG（Cache-Control: private, max-age=3600）
```

## 6. 权限

| 动作 | 允许角色 |
|---|---|
| 创建/编辑/快照/关联画板 | `owner / pm / po / dev / qa`（任何项目角色都能画） |
| 删除（软删） | `owner / pm` |
| 读 | 所有项目成员 |

## 7. 通知 + Audit

通知（复用 NotifyDispatcher.emit fire-and-forget）：

| 事件 | 触发 | 接收人 |
|---|---|---|
| `drawing.snapshot.created` | POST /drawings/:id/snapshot | 画板作者（actor ≠ author 时） |

Audit 常量：
- `ACTION_DRAWING_CREATE / UPDATE / DELETE / SNAPSHOT / LINK / UNLINK`
- `TARGET_DRAWING = "drawing"`

## 8. 缩略图策略

不走 attachments 通道（避免 target_type='drawing' 与 thumbnail 语义重复）。drawings 表自带 `thumbnail_path` 列，专属 endpoint 处理：

### 流程

1. 用户编辑后 debounce 触发，或显式点 "更新缩略图"
2. 父 Vue 发 `{ type: 'export-thumbnail' }` postMessage 给 iframe
3. iframe 内 Excalidraw 调用 `exportToBlob({ type: 'image/png', exportPadding: 16 })`
4. iframe postMessage 回 `{ type: 'drawing-thumbnail', pngBase64 }`
5. 父 Vue 把 base64 转 Blob，调 `POST /drawings/:id/thumbnail` multipart 上传
6. 后端落地到本地缩略图目录（与 inline uploads 同根），更新 `drawings.thumbnail_path`

### 专属 endpoint

- `POST /drawings/:id/thumbnail` — multipart `file=` 字段；落地后更新 `thumbnail_path`，返回 `{ ok: true, path }`
- `GET /drawings/:id/thumbnail` — 流式返回 PNG，`Content-Type: image/png`，`Cache-Control: private, max-age=3600`

### 列表如何展示

- list endpoint 返回每个 drawing 的相对 `thumbnail_url`（即 `/api/drawings/:id/thumbnail`）
- 前端 `<img :src="d.thumbnail_url">` 直接显示，无 thumbnail 时占位卡片（首字符 / Excalidraw 图标）

## 9. iframe 通信协议（详）

postMessage 数据契约：

子 → 父：
```ts
type ChildToParent =
  | { type: 'drawing-changed', json: ExcalidrawScene }     // 编辑产生，debounce 1s
  | { type: 'drawing-thumbnail', pngBase64: string }       // 主动导出 PNG 后
  | { type: 'drawing-saved', ok: boolean }                 // 自动保存成功/失败
  | { type: 'ready' }                                      // 子项目初始化完成
```

父 → 子：
```ts
type ParentToChild =
  | { type: 'export-thumbnail' }                            // 触发缩略图导出
  | { type: 'set-readonly', readonly: boolean }             // 设置只读模式（用于查看快照回放）
  | { type: 'load-revision', json: ExcalidrawScene }        // 加载历史版本到画布（不写回 db）
```

origin 校验：父端 postMessage 时指定 origin，子端用 `event.origin === window.location.origin` 校验。

## 10. 风险与权衡

| 风险 | 处理 |
|---|---|
| Excalidraw 升级影响 | iframe 路径隔离；apps/excalidraw 子项目独立升级 |
| content_json 体积（MB 级） | list endpoint 不返 content_json；只 detail 返 |
| 并发编辑覆写 | "后发者赢"语义；UI 加协作状态提示（看到对方头像）；本期不上 ETag |
| iframe 跨域 token | URL `?token=` 简单方案；same-origin 部署零跨域 |
| 缩略图缺失 | DrawingsList 占位卡片（首字符 / 默认 SVG） |
| 多态关联 target_type 拼错 | 后端常量白名单校验：`["requirement", "work_item", "wiki_page"]` |
| build 顺序 | scripts/build-prod.sh 文档清楚两步顺序，先 excalidraw 再 admin |
| dev 体验 | admin Vite proxy `/excalidraw` → `:5274`，需要同时跑两个 dev server |

## 11. 验收清单

- [ ] 19 表 → **22 表**（+drawings / drawing_revisions / drawing_links）
- [ ] iframe 加载 Excalidraw，画图 → 1 秒内自动保存 JSON
- [ ] 显式快照按钮：填 note 提交 → 快照列表新增一条；点快照能回放到画布
- [ ] 关联：在 WorkItemDialog/RequirementDetail/ProjectWiki 都能挂画板 + 反向查询
- [ ] 缩略图：编辑后自动更新；列表网格能看到
- [ ] `cargo check` + `pnpm type-check`（两个项目）全绿
- [ ] `scripts/build-prod.sh` 一键构建两个前端 dist
- [ ] seed-demo 可选加 1-2 张 demo 画板

## 12. iter/4+ 接口预留

| 未来需要 | 本期预留 |
|---|---|
| 实时多人协作 | 不破坏 PATCH /drawings/:id 契约；未来 WebSocket endpoint 是新增 |
| 画板模板库 | drawings 表已有 author_id，未来 is_template BOOLEAN 一列扩 |
| 跨项目画板复用 | drawing_links.target_type 是开放枚举；project_id 索引清晰 |
| AI 文字生成图（路线 #6） | content_json 已 JSONB，AI 生成的 Excalidraw JSON 直接 PATCH 即可 |

---

**审阅状态**：待用户验收 spec 文件后，进入 writing-plans 阶段拆步骤实施。
