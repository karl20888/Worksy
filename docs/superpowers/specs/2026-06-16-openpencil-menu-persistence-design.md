# OpenPencil 设计编辑器：去标题栏 + 文件菜单精简 + 设计数据持久化到 Worksy

- 状态：草案（待用户复核）
- 日期：2026-06-16
- 迭代：iter/18（OpenPencil 接入）阶段 4（持久化）+ UI 精简
- 相关记忆：`project_iter18_openpencil.md`

## 1. 背景与目标

OpenPencil 已以 iframe 形式嵌入 Worksy「设计」Tab，编辑器能跑、AI 助手已接通（阶段 3）。但**设计数据的持久化（阶段 4）一直留桩未做**：OpenPencil 的「保存」目前仍是把 `.fig` 写到用户本地文件，**没有存进 Worksy**。同时编辑器顶部保留了大量面向独立桌面应用的菜单项（新建 / 打开 / 另存为 / 关闭标签页…）与一行「Untitled」标题栏，在"项目空间内的单设计"语境下冗余且易误导。

本设计要达成三件事：

1. **去掉左上角标题栏整行**（logo + 可编辑文件名 + 面板折叠按钮）。
2. **文件菜单精简为精确 4 项**：保存、导出、导出所选内容、导入。
3. **「保存」真正写进 Worksy 后端**（`designs.content_json`），并补齐「加载、自动保存、导入到当前、导出到本地」闭环。

## 2. 范围

**做：**
- OpenPencil 顶栏 UI 改造（标题栏移除、文件菜单重构）。
- OpenPencil 内新增 `worksy-bridge` 模块，经 postMessage 与父页通信完成 加载 / 保存 / 自动保存。
- admin `DesignDetail.vue` 补齐 postMessage handler（回传内容、落库、回写缩略图）。
- 导入（.fig/.pen → 替换当前画布）、导出（整文档 → .fig/PNG/SVG 下载）。
- 缩略图 best-effort 回写。

**不做（YAGNI）：**
- 多标签页（tabs）UI 治理 —— 不在本次范围，仅移除「新建/关闭标签页」菜单入口。
- 设计版本历史（revisions）—— 后端尚无 design_revisions 表，留待后续。
- 实时多人协作（MVP 显式不做）。
- `.pen` 导出（上游无 writer，技术上不可行）。

## 3. 现状（关键事实，带文件行号）

**后端（已就绪）：**
- `designs` 表含 `content_json: JsonValue (JSONB)` + `thumbnail_path` —— `backend/src/entity/design.rs:16-20`。
- API：`GET /designs/:id` 返回 `content_json`；`PATCH /designs/:id` 接受 `{title, content_json}`；`POST /designs/:id/thumbnail`（multipart）—— `apps/admin/src/api/designs.ts:27-54`。

**前端父页（留桩）：**
- iframe URL：`/openpencil/?id=${dsnId}&token=${token}` —— `DesignDetail.vue:21`。
- 已 `getDesign(id)` 拉到 `content_json`（loadAll）—— `DesignDetail.vue:24-31`。
- postMessage 骨架已在，但仅监听 `design-saved` 且**不落地**，注释明写"持久化与缩略图回写（阶段 4）后续补 handler" —— `DesignDetail.vue:69-85`。

**OpenPencil（待改）：**
- 菜单数据驱动：`APP_MENU_SCHEMA` —— `src/app/shell/menu/schema.ts:30-54`（File 组当前：new/open/—/save/save-as/—/export-selection(png/svg/.fig)/—/autosave/close）。
- 菜单 action 映射 —— `src/app/shell/menu/app-menu.ts:63-76`（`save → store.saveFigFile()`、`open → openFileDialog()` 等）。
- 标题栏整行 —— `src/components/AppMenu.vue:62-89`（logo + documentName + 折叠按钮）。
- 序列化：`exportFigFile(graph, undefined, renderer, currentPageId) → Uint8Array` —— `src/app/document/io/source.ts:53-55`（即 `buildFigFile`）。
- 解析/加载：`readFigFile(file,{populate}) → SceneGraph`，再 `store.replaceGraph(graph)` + `switchPage` + `fitCurrentPageToViewport` —— `src/app/tabs/index.ts:94-129`（`openFileInNewTab`）。
- 自动保存机制：`createAutosave({state, getSavedVersion, hasWritableSource, saveCurrentDocument})` —— `src/app/document/io/source.ts:73-78`。
- `.pen` 仅可读不可写（`packages/core/src/io/formats/pen/` 只有 read/convert，无 write）。

**结论：** 后端与父页的"接口面"早已备齐，缺的是 ①OpenPencil 内把"保存/加载"接到桥、②父页补 handler、③UI 精简。

## 4. 已敲定的设计决策

| # | 决策 | 选择 |
|---|---|---|
| D1 | 标题栏 | **整行去掉**（文件名 Worksy 详情页头部已有；折叠用 Ctrl+\ / 视图菜单） |
| D2 | 保存触发 | **手动 + 自动保存**（Ctrl+S/点保存即存；编辑停顿防抖静默自动存） |
| D3 | 导入语义 | **导入到当前设计**（替换画布内容，用户再保存落库） |
| D4 | 导出格式 | 导出 = 整文档 → **.fig / PNG / SVG** 三项；导出所选内容保持现状 |
| D5 | 通信架构 | **方案 A：postMessage 桥**（父页 admin 经手 API） |
| D6 | 存储格式 | `.fig` 字节 base64 存入现有 `content_json`（无需迁移） |

## 5. 架构：postMessage 桥协议

iframe 与父页同源（dev：admin:5273 经 vite proxy；prod：backend 同源），但所有 API 调用由**父页 admin 经手**（复用 axios client 的 token/401/baseURL），OpenPencil 不直接碰 Worksy API。

消息一律带固定 `source: 'worksy-openpencil'` 字段做识别，`ev.origin === window.location.origin` 做校验。

| 方向 | type | payload | 含义 |
|---|---|---|---|
| OP → 父 | `op-ready` | — | 编辑器 bridge 就绪，请求初始内容 |
| 父 → OP | `op-load` | `{ content: content_json \| null }` | 下发设计内容（null=空白新设计） |
| OP → 父 | `op-save` | `{ content: content_json, thumbnail?: base64png, reason: 'manual'\|'auto' }` | 请求落库 |
| 父 → OP | `op-saved` | `{ ok: boolean, error?: string }` | 落库结果 |

`content_json` 形如：`{ "format": "fig", "v": 1, "data": "<base64(.fig bytes)>" }`。

## 6. 组件分解

### 6.1 OpenPencil `worksy-bridge` 模块（新增，patch 进上游）
- 位置：`src/app/worksy/bridge.ts`（新文件），在编辑器启动后初始化（挂在 main / app 引导处）。
- 职责（单一）：postMessage 收发 + 序列化/反序列化的"胶水"，不含 UI、不含网络。
- 接口：
  - `initWorksyBridge(store)`：注册 message 监听；发 `op-ready`。
  - 收 `op-load`：`content==null` → 留空白；否则 base64→Uint8Array→`readFigFile`→`replaceGraph`+`switchPage`+`fitCurrentPageToViewport`（复用 `openFileInNewTab` 的加载序列，落当前 store）。
  - `saveToWorksy(reason)`：`buildFigFile()`→base64→（best-effort 渲染缩略图）→发 `op-save`。
  - 自动保存：复用 `createAutosave`，把 `hasWritableSource` 视为"Worksy 恒可写"、`saveCurrentDocument` 改为 `saveToWorksy('auto')`；防抖 ~2s。
- 依赖：editor store（`buildFigFile`/`replaceGraph`）、`readFigFile`、`window.postMessage`。
- 仅当处于 iframe 且 URL 带 `id` 时启用（独立打开 OpenPencil 时退化为原生行为，避免污染）。

### 6.2 OpenPencil 菜单 / 标题栏 patch
- `schema.ts`：File 组重写为 4 项 —— `save` / `export`(子: `export-doc-fig`/`export-doc-png`/`export-doc-svg`) / `export-selection`(原样) / `import`。移除 new/open/save-as/autosave/close。
- `app-menu.ts`：
  - `save` action 改接 `worksy-bridge.saveToWorksy('manual')`（iframe 模式下；非 iframe 退回 `saveFigFile`）。
  - 新增 `import` action：选 .fig/.pen 文件 → 加载到**当前** store（替换），不新开 tab。
  - 新增 `export-doc-*` action：整文档导出下载（.fig 复用 `buildFigFile`+`downloadBlob`；PNG/SVG 见 §10 风险 1）。
  - `translatedMenuItemLabels` / i18n：为 `save`/`export`/`import` 配中文标签（默认简体中文已是基线）。
- `AppMenu.vue`：删除 `:62-89` 标题栏整行 `<div>`（保留菜单栏行）。

### 6.3 admin `DesignDetail.vue` 桥 handler
- `onMessage` 扩展：
  - `op-ready` → `postToIframe({type:'op-load', content: design.content_json ?? null})`。
  - `op-save` → `await updateDesign(id, {content_json: msg.content})`；有 `thumbnail` 则 `uploadThumbnail`；`postToIframe({type:'op-saved', ok})`；失败 toast + `ok:false`。
- 复用现有 axios client（token/401/baseURL）。保留同源校验。

### 6.4 存储格式
- 复用 `designs.content_json`（JSONB），存 `{format,v,data(base64 fig)}`。无表迁移。
- 自动保存防抖限制写频率。

## 7. 数据流

**加载**：进设计页 → `loadAll` 取 `content_json` → iframe 启动发 `op-ready` → 父回 `op-load(content)` → bridge 解码渲染。空设计 content=null → 空白画布。

**保存（手动/自动）**：用户 Ctrl+S 或防抖触发 → bridge `buildFigFile`→base64(+缩略图) → `op-save` → 父 `updateDesign`(+`uploadThumbnail`) → `op-saved(ok)` → bridge 更新 savedVersion；失败父页 toast。

**导入**：菜单导入 → 选本地 .fig/.pen → `readFigFile`/`io.readDocument` → `replaceGraph` 到当前 store（不新建 tab）→ 画布更新（用户随后保存落库）。

**导出**：菜单导出 ▸ .fig/PNG/SVG → 整文档导出为对应格式 → 浏览器下载到用户电脑。

## 8. 错误处理
- 保存失败：父页 toast「保存失败」+ 回 `op-saved{ok:false}`；bridge 不推进 savedVersion，下次自动保存重试。
- 加载失败（base64/解析坏）：bridge 留空白画布 + console.error，不崩编辑器。
- 缩略图渲染失败：吞掉，不阻断保存主路径（best-effort）。
- 非 iframe / 无 id：bridge 不启用，菜单 action 退回原生本地文件行为。
- 同源校验：`ev.origin !== window.location.origin` 直接丢弃。

## 9. 测试策略
- **OpenPencil（playwright，沿用 iter/18 套路）**：mock 父页 postMessage，验证 `op-ready`→`op-load`→画布渲染、`op-save` payload 结构、导入替换当前画布、导出触发下载、4 项菜单/无标题栏。
- **后端**：`PATCH /designs/:id {content_json}` 往返、`thumbnail` 上传（既有接口，补回归即可）。
- **端到端手测**：浏览器进设计页 → 画几笔 → Ctrl+S → 刷新 → 内容还在；导入 .fig → 替换；导出 .fig/PNG/SVG 下载。
- **硬信号**：OpenPencil build 绿、playwright 计数、后端 `cargo test` 计数、grep 验证 patch 应用。

## 10. 已知风险 / 待解
1. **整文档 PNG/SVG 导出**：现有 `exportSelection` 需先选中元素。整文档导出需确认上游有无页面级/全选导出路径；若无，实现为"全选当前页→导出"或直接调渲染器导出整页。规划阶段先行勘验，必要时降级为"导出仅 .fig + 选中 PNG/SVG"并与用户确认。
2. **content_json 体积**：大设计 base64 进 JSONB 偏大；MVP 可接受，超限再切附件式存储 + content_json 放引用。
3. **补丁规模**：本次动到 OpenPencil 内部（bridge + 菜单 + 标题栏），全程经 `worksy-subpath.patch` 维护，`build.sh` 重建后必须重新 `git apply --check` 验证；升级 pin 版时重核补丁。
4. **autosave 与 savedVersion**：复用上游 autosave 时需正确桥接 `getSavedVersion`/`setSavedVersion`，避免"永远 dirty 狂存"或"存了不标记又重复存"。

## 11. 交付与验证流程
1. 改 `apps/openpencil/upstream/**`（标题栏 + 菜单 + bridge）→ `git -C upstream diff > worksy-subpath.patch`（重生成补丁）→ `git apply --check` 验证。
2. 改 `apps/admin/src/views/project/DesignDetail.vue`（桥 handler）。
3. `./apps/openpencil/build.sh` 重建 dist（已修：先 `rm -rf dist` 防累积）。
4. playwright + cargo test + 浏览器端到端验收。
5. commit（iter/18 风格）；ff 回 dev 的时机听用户。
