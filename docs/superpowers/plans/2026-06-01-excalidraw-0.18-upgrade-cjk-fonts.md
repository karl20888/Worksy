# Excalidraw 0.18 升级 + 多中文字体 + 资源自托管 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 iter/3 的 Excalidraw 画板从 0.17.6 升级到 0.18.1（含 React 18→19），界面中文、资源全自托管、画板字体选择器提供多款开源中文字体可切换。

**Architecture:** 分 4 模块/8 任务，分阶段递进——每个任务产出可独立验证的改动（type-check / build / headless 截图），出问题立刻定位。M4 字体注册因依赖 0.18 experimental API，第一步为 spike（实地读类型与源码）再实现。

**Tech Stack:** Vite 5 + React 19 + `@excalidraw/excalidraw@0.18.1` + TypeScript；字体走 `FontFace` API + 自托管 woff2。

**分支：** 在 `iter/3` 上续做（已与用户确认）。

**设计依据：** [docs/superpowers/specs/2026-06-01-excalidraw-0.18-upgrade-cjk-fonts-design.md](../specs/2026-06-01-excalidraw-0.18-upgrade-cjk-fonts-design.md)

---

## 前置说明（执行前必读）

- 本计划全部改动限 `apps/excalidraw/`（前端子项目）+ `scripts/build-prod.sh`，**不动后端、不动 admin 业务逻辑**（仅 DrawingDetail.vue 若 iframe 集成受影响才微调）。
- 验证画板需要起服务：后端(18090, 连临时库 worksy_iter3)、excalidraw dev(5274)、admin dev(5273)。当前后端可能已停，验证前用 `scripts/start-services.sh` 系列 + 手动起 excalidraw（见 Task 3 验证步骤）。
- 升级是探索性工程：React 19 与各依赖的兼容问题会在 `pnpm install` / `type-check` 时暴露，**遇到具体报错按 systematic-debugging 逐个解决**，不要跳过验证步骤。
- 每个任务结束 commit，message 前缀 `feat(iter/3:exc-upgrade)`。

---

## File Structure（改动地图）

| 文件 | 职责 | 任务 |
|---|---|---|
| `apps/excalidraw/package.json` | 依赖版本（excalidraw/react/types/plugin） | T1 |
| `apps/excalidraw/tsconfig.json` | `moduleResolution` 适配 ESM | T2 |
| `apps/excalidraw/index.html` | 注入 `window.EXCALIDRAW_ASSET_PATH` | T2,T5 |
| `apps/excalidraw/src/App.tsx` | 组件 API 适配 + langCode | T3,T4 |
| `apps/excalidraw/public/excalidraw-assets/` | 自托管 assets（字体/语言包） | T5 |
| `apps/excalidraw/public/fonts/` | 自托管中文字体 woff2 | T7 |
| `apps/excalidraw/src/fonts/registerCjkFonts.ts` | **新增** CJK 字体注册模块（隔离 experimental API） | T6,T7 |
| `apps/excalidraw/vite.config.ts` | base / assets 处理 | T5 |
| `scripts/build-prod.sh` | excalidraw 构建 + assets 复制流程 | T8 |

---

## Task 1：升级依赖（Excalidraw 0.18.1 + React 19）

**Files:**
- Modify: `apps/excalidraw/package.json`

- [ ] **Step 1：改 package.json 版本**

把 dependencies / devDependencies 改为：
```json
"dependencies": {
  "@excalidraw/excalidraw": "0.18.1",
  "react": "^19.0.0",
  "react-dom": "^19.0.0"
},
"devDependencies": {
  "@types/react": "^19.0.0",
  "@types/react-dom": "^19.0.0",
  "@vitejs/plugin-react": "^4.3.4",
  "typescript": "^5.4.0",
  "vite": "^5.4.0"
}
```
> `@vitejs/plugin-react` 取当时兼容 React 19 的最新 4.x；若装后报 peer 警告，按提示升到兼容版本。

- [ ] **Step 2：安装并观察 peer 冲突**

Run: `cd apps/excalidraw && pnpm install`
Expected: 安装成功。**留意输出里的 peer dependency 警告**（React 19 相关）。若有 unmet peer，记录下来，升级对应包到兼容版本后重装。

- [ ] **Step 3：确认装入版本**

Run: `pnpm ls @excalidraw/excalidraw react react-dom`
Expected: excalidraw 0.18.1、react/react-dom 19.x。

- [ ] **Step 4：commit**

```bash
git add apps/excalidraw/package.json apps/excalidraw/pnpm-lock.yaml
git commit -m "feat(iter/3:exc-upgrade): 升级 excalidraw 0.18.1 + React 19 依赖"
```

---

## Task 2：tsconfig 适配 ESM + asset path 占位

**Files:**
- Modify: `apps/excalidraw/tsconfig.json`
- Modify: `apps/excalidraw/index.html`

- [ ] **Step 1：tsconfig moduleResolution 改 bundler**

把 `compilerOptions.moduleResolution` 从 `"node"` 改为 `"bundler"`（0.18 转为 ESM-only bundle，要求 `bundler`/`node16`/`nodenext`）。若 tsconfig 用了 `"module": "commonjs"` 也一并改为 `"ESNext"`。

- [ ] **Step 2：index.html 注入 asset path（先指向 CDN，T5 再切本地）**

在 `apps/excalidraw/index.html` 的 `<head>` 内、加载脚本前加：
```html
<script>
  // T5 会把第一个 URL 换成本地自托管路径；数组形式 = 多 fallback（0.18 支持）
  window.EXCALIDRAW_ASSET_PATH = ["https://esm.run/@excalidraw/excalidraw@0.18.1/dist/prod/"];
</script>
```
> 0.18 起字体/语言包默认从 esm.run 加载；这里显式声明，T5 改成本地优先。

- [ ] **Step 3：type-check（预期仍报 App.tsx 的 API 错误，T3 修）**

Run: `cd apps/excalidraw && pnpm type-check 2>&1 | head -30`
Expected: 报错集中在 `src/App.tsx`（`excalidrawAPI`/`updateScene` 等 prop 不匹配新类型）——这是预期的，T3 修。**记录报错的确切 prop 名与期望类型**，作为 T3 的精确依据。

- [ ] **Step 4：commit**

```bash
git add apps/excalidraw/tsconfig.json apps/excalidraw/index.html
git commit -m "feat(iter/3:exc-upgrade): tsconfig 改 bundler + 注入 EXCALIDRAW_ASSET_PATH"
```

---

## Task 3：App.tsx breaking changes 适配 + 中文

**Files:**
- Modify: `apps/excalidraw/src/App.tsx`

> 以 T2 Step 3 记录的真实类型报错为准；下面是基于 0.18 changelog 的预期改法。

- [ ] **Step 1：`excalidrawAPI` → `onExcalidrawAPI`**

把 `<Excalidraw excalidrawAPI={(api)=>{apiRef.current=api}} ...>` 改为：
```tsx
onExcalidrawAPI={(api: unknown) => { apiRef.current = api }}
```
> 0.18 重命名了该 prop，且改为 mount 时触发、unmount 时以 `null` 再触发。`apiRef.current` 接到 null 也无妨（现有代码已 `if (!api) return` 守卫）。

- [ ] **Step 2：加 `langCode="zh-CN"`**

`<Excalidraw>` 上加 `langCode="zh-CN"`（若 T2 之后该行还在则保留）。

- [ ] **Step 3：`updateScene` 的 captureUpdate 适配**

把 `load-revision` 分支里的 `api.updateScene({ elements, appState })` 改为带 `captureUpdate`：
```tsx
import { CaptureUpdateAction } from '@excalidraw/excalidraw'
// ...
api?.updateScene?.({
  elements: (msg.json.elements as unknown[] | undefined) ?? [],
  appState: msg.json.appState ?? {},
  captureUpdate: CaptureUpdateAction.NEVER, // 加载历史快照不计入 undo 栈
})
```
> 0.18 用 `captureUpdate`（枚举 `IMMEDIATELY`/`EVENTUALLY`/`NEVER`）替代旧 `commitToHistory`。确切导出名以 `node_modules/@excalidraw/excalidraw/types` 为准。

- [ ] **Step 4：type-check 转绿**

Run: `cd apps/excalidraw && pnpm type-check`
Expected: PASS（无报错）。若仍有错，按报错对照 0.18 类型逐个修，**不要 `as any` 蒙混**。

- [ ] **Step 5：起服务，截图验证空白画板能加载**

```bash
# 起 excalidraw dev（5274）
cd apps/excalidraw && nohup pnpm dev > /tmp/worksy-logs/exc-dev.log 2>&1 & disown
sleep 4 && curl -s -o /dev/null -w "%{http_code}\n" http://localhost:5274/excalidraw/
# 确保 backend(18090,临时库) + admin(5273) 在跑（参考 start-services.sh），再截图
google-chrome --headless=new --no-sandbox --window-size=1500,950 --virtual-time-budget=15000 \
  --screenshot=/tmp/worksy-logs/t3-blank.png "http://localhost:5273/excalidraw/index.html?id=1&token=$(cat /tmp/worksy-logs/boss_token.txt)"
```
Expected: 截图里画板工具栏 + 画布正常渲染、Console 无致命报错。**用 Read 看截图确认**，blank frame 即失败。

- [ ] **Step 6：commit**

```bash
git add apps/excalidraw/src/App.tsx
git commit -m "feat(iter/3:exc-upgrade): App.tsx 适配 0.18 API + langCode 中文"
```

---

## Task 4：collaborators 复查 + 旧画板全功能回归

**Files:**
- Modify (可能): `apps/excalidraw/src/App.tsx`

- [ ] **Step 1：确认 collaborators 现有修复在 0.18 下行为**

现有代码在加载/保存两处 `delete appState.collaborators`。在 0.18 下：
- 注入污染数据测试是否仍需该修复：
```bash
TOKEN=$(cat /tmp/worksy-logs/boss_token.txt)
curl -s -X PATCH http://localhost:18090/api/drawings/1 -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"content_json":{"elements":[],"appState":{"collaborators":{}},"files":{}}}' >/dev/null
google-chrome --headless=new --no-sandbox --window-size=1500,950 --virtual-time-budget=15000 \
  --screenshot=/tmp/worksy-logs/t4-collab.png "http://localhost:5273/excalidraw/index.html?id=1&token=$TOKEN"
```
Expected: 截图正常渲染（不崩）。若 0.18 已原生修复（即去掉 `delete` 也不崩），可保留防御不动——**不为简化引入风险**。

- [ ] **Step 2：旧画板 加载→画→自动保存→重载 回归**

手动在浏览器（admin → 项目 DRAW → 画板）画几个图形，切走再回来，确认 content_json 存住、重载不崩。检查：
```bash
curl -s http://localhost:18090/api/drawings/1 -H "Authorization: Bearer $(cat /tmp/worksy-logs/boss_token.txt)" \
 | python3 -c "import sys,json; d=json.load(sys.stdin)['content_json']; print('elements:',len(d.get('elements',[])), '| collaborators in appState:', 'collaborators' in d.get('appState',{}))"
```
Expected: elements > 0、collaborators 不在 appState（保存治本仍生效）。

- [ ] **Step 3：快照 / 缩略图 / 链接面板回归**

逐一手动验证：保存版本→版本历史出现快照→加载快照（只读）；点"更新缩略图"→列表缩略图刷新；DrawingLinkPanel 关联工作项正常。**任一挂掉则按 systematic-debugging 定位 0.18 对应 API 变化再修。**

- [ ] **Step 4：commit**

```bash
git add -A apps/excalidraw/src
git commit -m "feat(iter/3:exc-upgrade): 0.18 下 collaborators 复查 + 画板全功能回归通过"
```

---

## Task 5：self-host assets + 断网中文

**Files:**
- Modify: `apps/excalidraw/index.html`
- Create: `apps/excalidraw/public/excalidraw-assets/`（复制产物）
- Modify (可能): `apps/excalidraw/vite.config.ts`、`scripts/build-prod.sh`

- [ ] **Step 1：复制 0.18 assets 到 public**

```bash
cd apps/excalidraw
mkdir -p public/excalidraw-assets
cp -r node_modules/@excalidraw/excalidraw/dist/prod/* public/excalidraw-assets/ 2>/dev/null || \
cp -r node_modules/@excalidraw/excalidraw/dist/* public/excalidraw-assets/
ls public/excalidraw-assets/ | head
```
Expected: 目录里有 fonts/ 与 locales 等。**确认实际 assets 子路径**（0.18 的 dist 结构以实际为准），据此定下面的 ASSET_PATH。

- [ ] **Step 2：index.html 改为本地优先 + CDN 兜底**

```html
<script>
  window.EXCALIDRAW_ASSET_PATH = ["/excalidraw/excalidraw-assets/", "https://esm.run/@excalidraw/excalidraw@0.18.1/dist/prod/"];
</script>
```
> base 是 `/excalidraw/`（vite.config base），故本地路径带前缀。

- [ ] **Step 3：断网验证中文 + 零 CDN 请求**

重启 excalidraw dev，截图并检查网络面板/日志确认字体语言包走本地：
```bash
google-chrome --headless=new --no-sandbox --window-size=1500,950 --virtual-time-budget=15000 \
  --screenshot=/tmp/worksy-logs/t5-zhcn-local.png "http://localhost:5273/excalidraw/index.html?id=1&token=$(cat /tmp/worksy-logs/boss_token.txt)"
```
Expected: 截图界面中文、Read 确认无 unpkg/esm.run 报错。理想：临时断网/屏蔽 esm.run 后仍正常。

- [ ] **Step 4：commit**

```bash
git add apps/excalidraw/index.html apps/excalidraw/public apps/excalidraw/vite.config.ts
git commit -m "feat(iter/3:exc-upgrade): self-host assets + 本地优先 ASSET_PATH，中文断网可用"
```

---

## Task 6：字体注册 spike（确认 0.18 实际 API）

**这是探索任务——产出是"确认的 API 用法笔记"，不写业务代码。**

- [ ] **Step 1：读 0.18 字体相关类型与导出**

```bash
cd apps/excalidraw
grep -rn "FONT_FAMILY\|FONT_METRICS\|registerFont\|FontFace\|fontFamily" node_modules/@excalidraw/excalidraw/types/ | head -40
ls node_modules/@excalidraw/excalidraw/dist/prod/fonts/ 2>/dev/null || ls node_modules/@excalidraw/excalidraw/dist/*/fonts 2>/dev/null
```
确认：`FONT_FAMILY` 现有键值、是否导出 `FONT_METRICS`、有无 `registerFont` / 字体注册入口。

- [ ] **Step 2：定位字体注册机制**

读 `node_modules/@excalidraw/excalidraw/dist/` 中字体相关源码（搜 `FontFace`、`document.fonts`、`registerFontsForVendor` 之类），确认：自定义字体如何被 (a) 注册成可用、(b) 出现在字体选择器、(c) 提供 FONT_METRICS。把结论写入计划 Task 7 的代码前作为注释。

- [ ] **Step 3：记录结论**

在 `apps/excalidraw/src/fonts/NOTES.md` 写下确认的注册方式（API 名、需扩展的对象、字体选择器接入点）。**Task 7 据此写精确代码。** 若发现 0.18 确实无可行注册路径，停下来与用户同步（回退到 spec 方案1 借位 fallback）。

- [ ] **Step 4：commit**

```bash
git add apps/excalidraw/src/fonts/NOTES.md
git commit -m "feat(iter/3:exc-upgrade): spike 确认 0.18 字体注册 API"
```

---

## Task 7：实现多中文字体注册

**Files:**
- Create: `apps/excalidraw/src/fonts/registerCjkFonts.ts`
- Create: `apps/excalidraw/public/fonts/*.woff2`
- Modify: `apps/excalidraw/src/App.tsx`（启动时调用注册）

> 具体 API 调用以 Task 6 NOTES.md 为准；下面是基于 `FontFace` 机制的实现骨架。

- [ ] **Step 1：下载开源中文字体 woff2 到 public/fonts**

挑定：霞鹜文楷（LXGW WenKai Screen）、思源黑体（Noto Sans SC）、一款开源楷体。从各自开源发布处取 woff2（优先 screen/subset 版控制体积），放 `apps/excalidraw/public/fonts/`。记录来源与许可（开源可分发）。

- [ ] **Step 2：写 registerCjkFonts.ts（按 NOTES.md 落实）**

骨架（占位的 API 名换成 Task 6 确认的真实名）：
```ts
// 注册自托管 CJK 字体：FontFace 加载 + 接入 Excalidraw 字体选择器 + FONT_METRICS
const CJK_FONTS = [
  { family: 'LXGW WenKai Screen', url: '/excalidraw/fonts/lxgw-wenkai-screen.woff2' },
  { family: 'Noto Sans SC',       url: '/excalidraw/fonts/noto-sans-sc.woff2' },
  { family: 'Kai',                url: '/excalidraw/fonts/<开源楷体>.woff2' },
]
export async function registerCjkFonts(): Promise<void> {
  await Promise.all(CJK_FONTS.map(async (f) => {
    const face = new FontFace(f.family, `url(${f.url})`, { display: 'swap' })
    await face.load()
    ;(document.fonts as FontFaceSet).add(face)
  }))
  // + 按 NOTES.md：扩展 FONT_FAMILY / FONT_METRICS / 注册到选择器
}
```
雅黑兜底：字体栈写 `"Microsoft YaHei", <注册字体>, sans-serif`（系统有则用，不打包）。

- [ ] **Step 3：App.tsx 启动时调用**

在 boot useEffect 里 `void registerCjkFonts()`（在 setInitialData 前或并行）。

- [ ] **Step 4：type-check + 字体切换验证**

Run: `pnpm type-check`（PASS）。截图验证：画板字体选择器出现 3 款中文字体、各自切换后中文渲染正确。
```bash
google-chrome --headless=new --no-sandbox --window-size=1500,950 --virtual-time-budget=18000 \
  --screenshot=/tmp/worksy-logs/t7-fonts.png "http://localhost:5273/excalidraw/index.html?id=1&token=$(cat /tmp/worksy-logs/boss_token.txt)"
```
Expected: Read 截图确认字体选择器含中文字体项；手动切换各款确认生效。

- [ ] **Step 5：commit**

```bash
git add apps/excalidraw/src/fonts apps/excalidraw/public/fonts apps/excalidraw/src/App.tsx
git commit -m "feat(iter/3:exc-upgrade): 注册 3 款自托管中文字体到画板字体选择器"
```

---

## Task 8：生产构建流程 + 整体回归

**Files:**
- Modify: `scripts/build-prod.sh`

- [ ] **Step 1：build-prod 带上 assets/字体**

确认 `build_excalidraw()` 的 `pnpm build` 会把 `public/excalidraw-assets` 与 `public/fonts` 一并产出到 `dist/`（vite 默认拷贝 public）。若 EXCALIDRAW_ASSET_PATH 在 prod 下路径不同，在 index.html 用相对路径或构建变量处理。

- [ ] **Step 2：dev 构建门禁全绿**

```bash
cd apps/excalidraw && pnpm type-check && pnpm build
```
Expected: type-check + build 均 PASS。

- [ ] **Step 3：整体回归清单（手动 + 截图）**

逐条过 spec 的验收线：M1 空画板✓ / M2 旧画板加载保存快照缩略图链接✓ / M3 中文+断网零CDN✓ / M4 字体切换✓。

- [ ] **Step 4：最终 commit**

```bash
git add scripts/build-prod.sh
git commit -m "feat(iter/3:exc-upgrade): build-prod 纳入 self-host assets/字体 + 整体回归通过"
```

---

## 完成定义（DoD）

- [ ] Excalidraw 0.18.1 + React 19 装入，`type-check` + `build` 绿
- [ ] 画板全功能（加载/保存/快照/缩略图/链接）无回归
- [ ] 界面中文，资源全自托管，断网/Tracking Prevention 下零 CDN 报错
- [ ] 画板字体选择器提供 ≥3 款开源中文字体可切换，雅黑系统兜底
- [ ] 全程 commit 在 iter/3，message 前缀 `feat(iter/3:exc-upgrade)`

## 风险与回退

- React 19 连锁不兼容 → 逐个对齐版本；实在卡死可考虑 React 18 + Excalidraw 0.18 是否兼容（spike 验证）。
- 0.18 字体注册无可行路径（Task 6 发现）→ 停下同步用户，回退 spec 方案1（借位 3 档 CSS fallback，仍能给 2-3 款中文字体）。
- 旧画板数据不兼容 → 用 drawings/1 回归；必要时写一次性数据迁移。

---

## 执行记录（2026-06-01，inline 执行）

实际执行比预想顺利，关键偏差：

- **T3**：0.18.1 的 `excalidrawAPI` **未改名**（changelog/WebFetch 总结不准，实地查 types.d.ts 才发现），App.tsx 几乎零适配；仅加 `captureUpdate: CaptureUpdateAction.NEVER`（load-revision 不计 undo）。教训：别信二手 changelog，实地查类型。
- **T4**：0.18 ESM-only **CSS 不再自动注入** → 布局崩；补 `import '@excalidraw/excalidraw/index.css'` 修复。旧画板数据（3 elements）、collaborators 修复在 0.18 均兼容。
- **T5**：self-host fonts(234 woff2)+locales 到 `public/excalidraw-assets`，`copy-excalidraw-assets.mjs` 挂 predev/prebuild 自动复制（15MB gitignore 不入库）；屏蔽 esm.run 验证断网中文 OK。
- **T6 spike 关键发现**：0.18 **内置 Xiaolai 中文手写体**作为 CJK fallback（`CJK_HAND_DRAWN_FALLBACK_FONT` + `containsCJK()`），中文开箱即好看（实证截图）；而 `Fonts.register` 是 **private**，无公开 API 往字体选择器加多款。
- **T7 pivot（用户决策）**：鉴于 Xiaolai 已满足「中文好看」核心诉求、「多款切换」只能脆弱 hack private API（升级易崩），**用户决定止于 Xiaolai、跳过多款注册**。T7 不产出 hack 代码。
- **T8**：`pnpm build` 通过（37.78s），dist 自带 self-host assets；chunk>500kB 警告（excalidraw 含 mermaid/katex/cytoscape 等大库，非阻塞，后续可 manualChunks 优化）。

**升级达成**：0.18.1 + React 19 全跑通（type-check / dev / prod build），界面中文、断网可用、中文 Xiaolai 手写体好看，画板全功能（渲染/旧数据/collaborators）无回归。**显式未做**：多款中文字体切换（0.18 无公开 API，性价比低，已与用户对齐）。

**待最终人工验收**：快照保存/加载、缩略图回流、DrawingLinkPanel 关联（需鼠标交互，headless 难全覆盖）。
