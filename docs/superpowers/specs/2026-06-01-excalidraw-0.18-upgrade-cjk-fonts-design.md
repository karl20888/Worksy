# Excalidraw 0.18 升级 + 多中文字体 + 资源自托管 — 设计稿

- **日期**：2026-06-01
- **所属**：iter/3（Excalidraw 画板）· 改进项 ①「中文 + self-host」
- **状态**：设计待评审
- **缘起**：iter/3 画板验收中暴露的中文化 / 外网 CDN 依赖问题

---

## Context（背景与动机）

iter/3 的 Excalidraw 画板在验收中暴露两类问题：

1. **界面默认英文**——`<Excalidraw>` 未传 `langCode`。
2. **依赖外网 CDN**——dev 模式从 unpkg / esm.run 加载 assets（字体、语言包），用户 Edge 的 Tracking Prevention 拦截 → 中文语言包 / 字体加载失败、画板在真实环境不可靠。

用户诉求从「界面能否中文」升级为：**画板内手写中文也要好看，且能在多款中文字体间自由切换**。

经调查：当前 `@excalidraw/excalidraw@0.17.6` 字体族**硬编码**（`Virgil / Helvetica / Cascadia / Assistant`，见 `constants.d.ts`），**无自定义字体注册公开 API**，无法满足「多款中文字体可选」。最新稳定版 **0.18.1** 引入字体选择器（PR #8012）+ experimental 自定义字体注册能力，可支撑该诉求——代价是一次跨 minor 的大升级。

## 决策记录（升级 vs 不升级）

曾提供三个方案：

| 方案 | 内容 | 成本 / 风险 |
|---|---|---|
| 1 | 借位现有 3 档字体，CSS fallback 配 2-3 款中文字体 | 半天、零风险，覆盖 ~90% 场景 |
| 2 | **升级 0.18 + React 19**，自定义字体注册，款数不限 | 2-4 天、React 19 连带升级、整画板回归 |
| 3 | hack 老版字体选择器 | 维护性差，**否决** |

**已向用户明确方案 2 的真实代价**：React 18→19 硬性升级、多处 breaking changes、self-host 重写、整画板回归（含刚修的 collaborators bug）、且这是在「去留未定、搁置约两月」的 iter/3 分支上投入；并指出 0.18 自定义字体 API 仍为 **experimental**（需自行 `FontFace` 注册 + 扩展 `FONT_METRICS`，非开箱 API）。

> **用户在充分知情后坚持方案 2（升级求全）。** 本 spec 据此设计。

> ⚠️ **前置待决（实现前必须定）**：本升级在 `iter/3` 续做，还是 rebase 到 `dev` / 新开分支？`iter/3` 已落后 `dev` 41 commits（缺 iter/4 撤回 requirement、iter/5 测试端改造等）。建议实现前先定分支策略，否则升级成果可能与主线脱节。

## 目标 / 非目标

**目标**
- Excalidraw 升级到 0.18.1、React 升到 19，画板全功能**无回归**；
- 界面中文（`langCode="zh-CN"`）；
- assets / 语言包 / 字体**全自托管**，零外网 CDN 依赖（断网 / Tracking Prevention 下可用）；
- 画板字体选择器提供 **≥3 款开源中文字体**（霞鹜文楷 / 思源黑体 / 开源楷体）可切换，微软雅黑系统兜底。

**非目标**
- 不做实时多人协作（MVP 显式不做）；
- 不打包版权字体（雅黑等仅走系统 fallback）；
- ②「视觉统一」、③「业务深绑定」不在本 spec（各自独立迭代）。

## 需求结论 — 字体清单

| 字体 | 风格 | 来源 | 备注 |
|---|---|---|---|
| 霞鹜文楷 | 温润手写楷 | 开源·自托管 | 默认中文字体，最配手绘风 |
| 思源黑体 | 规整黑体 | 开源·自托管 | 替代雅黑做「可分发的正经体」 |
| 开源楷体（沐瑶随心 / 霞鹜楷体等，实现时定一款） | 传统楷 | 开源·自托管 | |
| 微软雅黑 | 规整 | 系统 fallback | 有版权，**不打包**；用户机器有则用 |

字体文件较大（CJK 全字库通常 3–8MB/款），需 `font-display: swap` + 懒加载，避免拖慢画板首屏。

---

## 设计 — 4 模块 / 4 阶段（分阶段递进，每段独立可验证）

### M1 · 内核升级 + 依赖

- `@excalidraw/excalidraw` `0.17.6 → 0.18.1`
- `react` / `react-dom` `18 → 19`、`@types/react(-dom)` `19`、`@vitejs/plugin-react` 配套版
- `tsconfig.json`：`moduleResolution` `node → bundler`（0.18 转为 ESM-only bundle）
- 锁定兼容版本矩阵，逐一对齐

**✓ 验收线**：`pnpm install` 通过、`pnpm type-check` 绿、空白画板能加载渲染。

### M2 · breaking changes 适配

改 [apps/excalidraw/src/App.tsx](../../../apps/excalidraw/src/App.tsx)：
- `excalidrawAPI` prop → **`onExcalidrawAPI`**（改名 + 时机变为 mount/unmount 触发）
- `updateScene` 的 `commitToHistory: boolean` → **`captureUpdate: CaptureUpdateActionType`**（`load-revision` 分支用到）
- element schema：`ExcalidrawTextElement.baseline` 已移除，验证旧画板元素渲染（垂直偏移改由字体度量计算）
- **collaborators 修复在 0.18 复查**：现有「加载 / 保存两处剔除 collaborators」的修复在新版重验；新版可能已原生修复此问题，若是则可简化

**✓ 验收线**：旧画板（drawings/1）加载 / 自动保存 / 快照回放 / 缩略图导出 / 链接面板 全回归不崩。

### M3 · self-host assets + 中文

- 把 Excalidraw 的 `excalidraw-assets`（字体、语言包）复制进 `apps/excalidraw/public/`（构建时脚本自动复制，避免与版本脱节）
- `window.EXCALIDRAW_ASSET_PATH` 用**数组**：`[本地路径, CDN 兜底]`（0.18 支持多 fallback URL，本地优先）
- `<Excalidraw langCode="zh-CN">`（语言包随之本地加载）

**✓ 验收线**：用户 Edge 里界面全中文、**Console 零 unpkg/CDN 报错**、断网仍可用。

### M4 · 多中文字体注册

- self-host 霞鹜文楷 / 思源黑体 / 开源楷体的 woff2 字体文件到 `public/`
- 新增独立字体注册模块 `apps/excalidraw/src/fonts/registerCjkFonts.ts`：
  - 用 `FontFace` API 注册各字体
  - 扩展 Excalidraw 的 `FONT_METRICS`（自定义字体需补度量）
  - 接入 0.18 字体选择器（experimental API，参考社区方案 jcyh0120/excalidraw-custom-font，**封装在此模块内隔离 API 变化**）
- 字体栈兜底：注册字体 → 微软雅黑 → 系统 sans

**✓ 验收线**：画板字体选择器出现 3 款中文字体、切换即时生效、中文渲染正确、雅黑兜底正常。

---

## 数据流与兼容性

- 画板数据 `content_json = { elements, appState, files }` 结构在 0.18 保持；`appState.baseline` 等被移除字段加载时忽略，向后兼容。
- 已修复的「无 collaborators」存量数据天然安全；M2 复查确保新版加载这类数据不崩。
- 字体信息存在 element 的 `fontFamily`（数值枚举）。新增自定义字体需分配稳定的 `fontFamily` 值，**保证旧画板已存的 fontFamily 值不被占用 / 错位**。

## 已知风险与应对

| 风险 | 应对 |
|---|---|
| React 19 连带依赖不兼容 | 升级后全量 `type-check` + `build`；逐个对齐 vite plugin / 类型版本 |
| 0.18 自定义字体 API 为 experimental、后续可能变 | 封装独立 `registerCjkFonts` 模块隔离；参考社区已验证方案 |
| 旧画板数据在新版渲染异常 | 用现有 drawings/1 + 新建画板双向回归 |
| 字体文件体积拖慢首屏 | `font-display: swap` + 仅加载用到的字体 |
| iter/3 分支沉没成本 | 实现前先定分支策略（见前置待决） |

## 测试与验收策略

- **每模块独立验证**（headless chrome 截图）：M1 空画板 / M2 旧画板加载+保存+快照 / M3 中文+断网 / M4 字体切换；
- **整体手动验收**：用户在自己的 Edge 走完整流程；
- **门禁**：`pnpm type-check` + `pnpm build` 绿；后端冒烟不受影响（本升级仅前端 `apps/excalidraw`）。

## 涉及文件

| 文件 | 改动 |
|---|---|
| `apps/excalidraw/package.json` | 依赖版本（excalidraw / react / 类型 / vite plugin） |
| `apps/excalidraw/tsconfig.json` | `moduleResolution` |
| `apps/excalidraw/src/App.tsx` | API 适配（onExcalidrawAPI / captureUpdate） |
| `apps/excalidraw/src/fonts/registerCjkFonts.ts` | **新增**：字体注册模块 |
| `apps/excalidraw/public/**` | **新增**：self-host assets + 字体文件 |
| `apps/excalidraw/vite.config.ts` | base / assets 处理 |
| `apps/excalidraw/index.html` | `EXCALIDRAW_ASSET_PATH` 注入 |
| `scripts/build-prod.sh` | excalidraw 构建流程（assets 复制） |
| `apps/admin/src/views/project/DrawingDetail.vue` | 仅在 iframe 集成受影响时微调 |

## 参考

- Excalidraw v0.18.0 release notes（breaking changes：onExcalidrawAPI / captureUpdate / ESM-only / React 19 / 字体加载）
- PR #8012（font picker）、PR #8286（multiple fonts fallbacks）
- 社区方案：jcyh0120/excalidraw-custom-font（CJK 自定义字体实操）
