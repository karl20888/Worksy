# apps/openpencil — OpenPencil 设计子应用

Worksy 内置的**高保真 UI 设计画布**（AI 辅助设计 + 设计转代码），基于开源 **OpenPencil**
（MIT, [open-pencil/open-pencil](https://github.com/open-pencil/open-pencil) @ v0.13.2），与 Excalidraw「白板」互补、各司其职。

## 状态
- ✅ 编辑器已在 Worksy 子路径 `/openpencil/` **跑通**（完整 Figma 风格界面 + 自带 AI/Code tab；playwright 自验：loader 移除、canvas 渲染、wasm/字体 200）。
- ⚠️ **已知问题**：raster 图片导出（PNG/缩略图）用 `canvaskit-wasm/full`，子路径下其 wasm 路径未解决——**懒加载、不阻塞编辑器**，仅"导出图片"时失效，待后续修。

## 形态（与 excalidraw 的区别）
- A 是**纯静态 Vue 客户端**，以 `base=/openpencil/` 构建 dist，由 **backend 直接托管**
  （`main.rs` 的 `nest_service("/openpencil")` + `OPENPENCIL_STATIC_DIR`），**dev + prod 统一、不跑独立 dev server**。
- admin vite dev 把 `/openpencil` 代理到 backend(18090)；前端经 iframe 嵌入项目空间「设计」Tab。

## Worksy 子路径 patch（`worksy-subpath.patch`）
A 假设独占根路径 `/`，子路径嵌入须修正 3 处 base 路径假设（否则资源 404 / 编辑器卡 loading）：
1. `src/router.ts` — `createWebHistory()` → `createWebHistory(import.meta.env.BASE_URL)`
2. `packages/core/src/canvaskit.ts` — `'env' in import.meta` 守卫在生产 build 运行时为 **false** → 改用 `import.meta.env.BASE_URL`（否则主画布 wasm 请求根路径 404、onReady 不触发、永久 loading）
3. `packages/core/src/text/fonts.ts` — `BUNDLED_FONTS` 硬编码根路径 `/Inter-*.ttf` → 加 base 前缀

> backend 侧另有 1 处（已在 `backend/src/main.rs`）：`/openpencil` 的 ServeDir **去掉 SPA fallback**，让缺失资源返回干净 404，避免被伪装成 index.html(HTML)、令浏览器把 HTML 当 wasm 报 "magic word" 错。

## 构建 dist
```bash
./apps/openpencil/build.sh    # clone pin 版 A → apply worksy-subpath.patch → vite build --base=/openpencil/ → 同步 dist
```
> 升级 A 版本时：改 `build.sh` 的 `PIN`，重新核对/重做 `worksy-subpath.patch`（base 假设可能变）。

## 集成点（分阶段）
- **AI**（阶段 3）：iframe 加载前预置 localStorage——`customBaseURL` 指向 Worksy 的 OpenAI 兼容 LLM 代理、`apiKey` 用 Worksy JWT。真实供应商 key 留后端、不下发前端。
- **持久化**（阶段 2）：设计以 `.pen` 文件存 Worksy attachment（A 默认存浏览器 IndexedDB、无后端存储钩子，故 MVP 走文件式）。
- **转代码**（阶段 4）：A 导出 JSX/Tailwind（React 风）→ 写进内置 git 仓库、开 PR。
