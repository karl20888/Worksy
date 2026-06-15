# OpenPencil 去标题栏 + 文件菜单精简 + 持久化到 Worksy 实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 OpenPencil 设计编辑器顶部精简为"无标题栏 + 文件菜单仅 4 项（保存/导出/导出所选内容/导入）"，并让"保存"真正把设计数据写进 Worksy 后端（手动 + 自动），补齐加载/导入/导出闭环。

**Architecture:** OpenPencil（vendored 上游，经 `worksy-subpath.patch` 维护）内新增 `worksy-bridge` 模块，经 postMessage 与父页 admin 通信；父页 `DesignDetail.vue` 用现成 axios client 落库 `designs.content_json`（`.fig` 字节 base64）。所有 API 由父页经手，OpenPencil 不碰 token/API。

**Tech Stack:** Vue 3 + TypeScript（OpenPencil & admin）、Rust/Axum（既有 design 接口，无需改）、bun test（OpenPencil 纯逻辑单测）、playwright（OpenPencil e2e）。

**对应 spec：** `docs/superpowers/specs/2026-06-16-openpencil-menu-persistence-design.md`

---

## 背景常量（每个任务都要用）

- upstream 根：`apps/openpencil/upstream/`
- pin commit：`4bc1698e9359fd395c9cc57c158c96bc19d8add4`（见 `apps/openpencil/build.sh`）
- 补丁文件：`apps/openpencil/worksy-subpath.patch`
- 消息协议常量：`source: 'worksy-openpencil'`；消息类型 `op-ready`(OP→父) / `op-load`(父→OP) / `op-save`(OP→父) / `op-saved`(父→OP)
- content_json 形态：`{ format: 'fig', v: 1, data: '<base64 of .fig bytes>' }`

## 文件改动总览

OpenPencil（upstream，最终都进补丁）：
- **新增** `src/app/worksy/codec.ts` — 纯编解码（base64 ↔ Uint8Array、wrap/unwrap content_json）
- **新增** `src/app/worksy/codec.test.ts` — codec 单测（bun test）
- **新增** `src/app/worksy/bridge.ts` — postMessage 桥（加载/保存/自动保存胶水）
- **改** `src/app/tabs/index.ts` — 抽 `loadFileIntoStore` + 加 `openFileInCurrentTab`
- **改** `src/app/shell/menu/files.ts` — 导入改为"载入当前 tab"
- **改** `src/app/shell/menu/schema.ts` — File 组 → 4 项
- **改** `src/app/shell/menu/app-menu.ts` — save 路由桥、新增 export-doc-*/import action
- **改** `src/app/shell/keyboard/registry.ts` — Ctrl+S 路由桥
- **改** `src/components/AppMenu.vue` — 删标题栏整行
- **改** `src/views/EditorView.vue` — onMounted 初始化桥

admin：
- **改** `apps/admin/src/views/project/DesignDetail.vue` — postMessage handler（回传内容/落库/缩略图）

工程：
- **改** `apps/openpencil/worksy-subpath.patch` — 重新生成（含新增文件，需 `git add -N`）
- 重建 dist + 端到端验收

---

## Task 1: OpenPencil 持久化编解码纯函数（TDD / bun test）

**Files:**
- Create: `apps/openpencil/upstream/src/app/worksy/codec.ts`
- Test: `apps/openpencil/upstream/src/app/worksy/codec.test.ts`

- [ ] **Step 1: 写失败测试**

`apps/openpencil/upstream/src/app/worksy/codec.test.ts`：

```ts
import { test, expect } from 'bun:test'

import { base64ToBytes, bytesToBase64, unwrapFigContent, wrapFigContent } from './codec'

test('base64 round-trips arbitrary bytes', () => {
  const bytes = new Uint8Array([0, 1, 2, 255, 128, 64, 7, 13, 0, 200])
  expect(Array.from(base64ToBytes(bytesToBase64(bytes)))).toEqual(Array.from(bytes))
})

test('wrap then unwrap returns identical bytes', () => {
  const bytes = new Uint8Array([10, 20, 30, 200, 0, 99])
  const content = wrapFigContent(bytes)
  expect(content.format).toBe('fig')
  expect(content.v).toBe(1)
  expect(Array.from(unwrapFigContent(content)!)).toEqual(Array.from(bytes))
})

test('unwrap rejects null / empty / wrong format', () => {
  expect(unwrapFigContent(null)).toBeNull()
  expect(unwrapFigContent({})).toBeNull()
  expect(unwrapFigContent({ format: 'fig', v: 1, data: '' })).toBeNull()
  expect(unwrapFigContent({ format: 'png', v: 1, data: 'AAAA' })).toBeNull()
})
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd apps/openpencil/upstream && bun test src/app/worksy/codec.test.ts`
Expected: FAIL（`Cannot find module './codec'`）

- [ ] **Step 3: 写实现**

`apps/openpencil/upstream/src/app/worksy/codec.ts`：

```ts
// Worksy 持久化编解码：.fig 字节 <-> designs.content_json。纯函数、无副作用、可单测。
export interface FigContent {
  format: 'fig'
  v: 1
  data: string // base64(.fig bytes)
}

export function bytesToBase64(bytes: Uint8Array): string {
  let binary = ''
  const chunk = 0x8000 // 分片避免 String.fromCharCode 参数过多爆栈
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

export function base64ToBytes(b64: string): Uint8Array {
  const binary = atob(b64)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i)
  return bytes
}

export function wrapFigContent(bytes: Uint8Array): FigContent {
  return { format: 'fig', v: 1, data: bytesToBase64(bytes) }
}

export function unwrapFigContent(content: unknown): Uint8Array | null {
  if (!content || typeof content !== 'object') return null
  const c = content as Partial<FigContent>
  if (c.format !== 'fig' || typeof c.data !== 'string' || c.data.length === 0) return null
  try {
    return base64ToBytes(c.data)
  } catch {
    return null
  }
}
```

- [ ] **Step 4: 跑测试确认通过**

Run: `cd apps/openpencil/upstream && bun test src/app/worksy/codec.test.ts`
Expected: PASS（3 tests）

- [ ] **Step 5: Commit**

```bash
git add apps/openpencil/upstream/src/app/worksy/codec.ts apps/openpencil/upstream/src/app/worksy/codec.test.ts
git commit -m "feat(iter/18): OpenPencil 持久化编解码纯函数 + 单测（codec）"
```

---

## Task 2: tabs 抽 `loadFileIntoStore` + 加 `openFileInCurrentTab`

把 `openFileInNewTab` 的加载体抽成可复用、可指定 store 的 helper，并新增"载入当前 tab（替换）"入口，供导入与桥加载共用。

**Files:**
- Modify: `apps/openpencil/upstream/src/app/tabs/index.ts:94-131`

- [ ] **Step 1: 抽 helper 并改写 openFileInNewTab + 新增 openFileInCurrentTab**

把 `openFileInNewTab`（现 94-131 行）整体替换为：

```ts
async function loadFileIntoStore(
  store: EditorStore,
  file: File,
  handle?: FileSystemFileHandle,
  path?: string
): Promise<void> {
  store.state.documentName = file.name.replace(/\.[^.]+$/i, '')
  store.state.loading = true
  await yieldToUI()

  try {
    const isFig = file.name.toLowerCase().endsWith('.fig')
    const { graph: imported, sourceFormat } = isFig
      ? { graph: await readFigFile(file, { populate: 'first-page' }), sourceFormat: 'fig' }
      : await io.readDocument({
          name: file.name,
          mimeType: file.type || undefined,
          data: new Uint8Array(await file.arrayBuffer())
        })

    const firstPageId = imported.getPages()[0]?.id
    if (firstPageId) computeAllLayouts(imported, firstPageId)
    store.replaceGraph(imported)
    store.undo.clear()
    store.setDocumentSource(file.name, sourceFormat, handle, path)
    store.clearSelection()
    const pageId = store.graph.getPages()[0]?.id ?? store.graph.rootId
    await store.switchPage(pageId)
    await store.fitCurrentPageToViewport()
  } finally {
    store.state.loading = false
  }
}

export async function openFileInNewTab(
  file: File,
  handle?: FileSystemFileHandle,
  path?: string
): Promise<void> {
  const current = activeTab.value
  const isUntouched =
    current?.store.state.documentName === 'Untitled' && !current.store.undo.canUndo
  const store = isUntouched ? current.store : createTab().store
  await loadFileIntoStore(store, file, handle, path)
}

// Worksy: 始终载入当前活动 tab（替换其内容），用于"导入到当前设计"与桥的内容加载。
export async function openFileInCurrentTab(
  file: File,
  handle?: FileSystemFileHandle,
  path?: string
): Promise<void> {
  await loadFileIntoStore(getActiveStore(), file, handle, path)
}
```

> `EditorStore` 类型已在本文件顶部 `import type { EditorStore } from '@/app/editor/session'`（line 11），`getActiveStore`/`activeTab`/`createTab`/`io`/`readFigFile`/`computeAllLayouts`/`yieldToUI` 均已在文件内可用，无需新增 import。

- [ ] **Step 2: 类型检查 + 构建确认无回归**

Run: `cd apps/openpencil/upstream && bun run build`
Expected: 构建成功（无 TS 报错；`openFileInCurrentTab` 已导出）

- [ ] **Step 3: Commit**

```bash
git add apps/openpencil/upstream/src/app/tabs/index.ts
git commit -m "refactor(iter/18): tabs 抽 loadFileIntoStore + 加 openFileInCurrentTab"
```

---

## Task 3: OpenPencil `worksy-bridge` 模块

postMessage 收发 + `.fig` 序列化/加载 + 防抖自动保存。仅在 iframe 且 URL 带 `?id` 时启用。

**Files:**
- Create: `apps/openpencil/upstream/src/app/worksy/bridge.ts`

- [ ] **Step 1: 写 bridge 实现**

`apps/openpencil/upstream/src/app/worksy/bridge.ts`：

```ts
// Worksy 持久化桥：iframe 内 OpenPencil 经 postMessage 与父页(admin)通信，完成
// 加载 / 手动保存 / 防抖自动保存。纯胶水：消息收发 + .fig 序列化(exportFigFile)/加载。
// 仅当处于 iframe 且 URL 带 ?id 时启用；独立打开 OpenPencil 退化为原生本地文件行为。
import { watch } from 'vue'

import { exportFigFile } from '@open-pencil/core/io/formats/fig'

import type { EditorStore } from '@/app/editor/session'
import { openFileInCurrentTab } from '@/app/tabs'
import { base64ToBytes, bytesToBase64, unwrapFigContent, wrapFigContent } from '@/app/worksy/codec'

const SOURCE = 'worksy-openpencil'
const AUTOSAVE_DEBOUNCE_MS = 2000

type GetStore = () => EditorStore

let active = false
let manualSaveHandler: (() => void) | null = null

// 供菜单「保存」/ Ctrl+S 调用。已启用桥则触发 Worksy 保存并返回 true；否则 false（回退原生）。
export function worksyManualSave(): boolean {
  if (manualSaveHandler) {
    manualSaveHandler()
    return true
  }
  return false
}

function isFromWorksy(ev: MessageEvent): boolean {
  return (
    ev.origin === window.location.origin &&
    !!ev.data &&
    typeof ev.data === 'object' &&
    (ev.data as { source?: string }).source === SOURCE
  )
}

function post(message: Record<string, unknown>): void {
  window.parent.postMessage({ source: SOURCE, ...message }, window.location.origin)
}

// 与 src/app/document/io/source.ts:53-55 的 buildFigFile 同构
function buildFigBytes(store: EditorStore): Uint8Array {
  return exportFigFile(store.graph, undefined, store.renderer ?? undefined, store.state.currentPageId)
}

export function initWorksyBridge(getStore: GetStore): void {
  if (active) return
  const params = new URLSearchParams(window.location.search)
  const id = params.get('id')
  const inIframe = window.parent !== window
  if (!inIframe || !id) return // 非嵌入 / 无文档 id：保留原生行为
  active = true

  let loaded = false
  let savedVersion = -1
  let saving = false
  let timer: ReturnType<typeof setTimeout> | null = null

  async function load(content: unknown): Promise<void> {
    const bytes = unwrapFigContent(content)
    if (bytes) {
      const file = new File([bytes], 'worksy.fig', { type: 'application/octet-stream' })
      try {
        await openFileInCurrentTab(file)
      } catch (e) {
        console.error('[worksy-bridge] load failed', e)
      }
    }
    loaded = true
    savedVersion = getStore().state.sceneVersion // 加载后基线，避免立刻自动保存
  }

  async function save(reason: 'manual' | 'auto'): Promise<void> {
    if (!loaded || saving) return
    const store = getStore()
    const version = store.state.sceneVersion
    if (reason === 'auto' && version === savedVersion) return
    saving = true
    try {
      const content = wrapFigContent(buildFigBytes(store))
      let thumbnail: string | undefined
      try {
        const png = await store.renderExportImage([], 0.5, 'png') // 空 ids = 整页
        if (png) thumbnail = bytesToBase64(png)
      } catch {
        /* 缩略图 best-effort，失败不阻断保存 */
      }
      post({ type: 'op-save', content, thumbnail, reason })
      savedVersion = version
    } finally {
      saving = false
    }
  }

  window.addEventListener('message', (ev) => {
    if (!isFromWorksy(ev)) return
    const msg = ev.data as { type?: string; content?: unknown; ok?: boolean; error?: string }
    if (msg.type === 'op-load') void load(msg.content)
    else if (msg.type === 'op-saved' && msg.ok === false)
      console.error('[worksy-bridge] save rejected', msg.error)
  })

  // 自动保存：sceneVersion 变化 → 防抖
  watch(
    () => getStore().state.sceneVersion,
    () => {
      if (!loaded) return
      if (timer) clearTimeout(timer)
      timer = setTimeout(() => void save('auto'), AUTOSAVE_DEBOUNCE_MS)
    }
  )

  manualSaveHandler = () => void save('manual')
  post({ type: 'op-ready' })
}
```

- [ ] **Step 2: 类型检查 + 构建**

Run: `cd apps/openpencil/upstream && bun run build`
Expected: 构建成功（无 TS 报错）

> 若 `store.renderExportImage` / `store.state.sceneVersion` / `store.renderer` 类型不被 `EditorStore` 暴露而报错：确认 `@/app/editor/session` 导出的 `EditorStore` 含 `...documentExport` 与 `graph`/`renderer` getter（见 `src/app/editor/session/modules.ts:67-83` 与 `defineEditorStoreAccessors`）。如类型确实未覆盖，改为在调用处 `store as unknown as { renderExportImage: ... }` 局部断言（最后手段），不要改 store 内部结构。

- [ ] **Step 3: Commit**

```bash
git add apps/openpencil/upstream/src/app/worksy/bridge.ts
git commit -m "feat(iter/18): OpenPencil worksy-bridge（postMessage 持久化桥）"
```

---

## Task 4: EditorView onMounted 初始化桥

**Files:**
- Modify: `apps/openpencil/upstream/src/views/EditorView.vue`（import 区 + onMounted）

- [ ] **Step 1: 加 import**

在 `src/views/EditorView.vue` 的 import 区（`import { createTab, activeTab, getActiveStore, tabCount } from '@/app/tabs'` 之后）加：

```ts
import { initWorksyBridge } from '@/app/worksy/bridge'
```

- [ ] **Step 2: 在 onMounted 调用**

在 `onMounted(async () => {` 块体最前面（line 88 之后第一行）加：

```ts
  initWorksyBridge(getActiveStore)
```

- [ ] **Step 3: 构建**

Run: `cd apps/openpencil/upstream && bun run build`
Expected: 构建成功

- [ ] **Step 4: Commit**

```bash
git add apps/openpencil/upstream/src/views/EditorView.vue
git commit -m "feat(iter/18): EditorView 启动初始化 worksy-bridge"
```

---

## Task 5: 文件菜单 → 4 项（schema + actions + 导入 + Ctrl+S 路由）

**Files:**
- Modify: `apps/openpencil/upstream/src/app/shell/menu/schema.ts:31-54`（File 组）
- Modify: `apps/openpencil/upstream/src/app/shell/menu/files.ts`（导入载入当前）
- Modify: `apps/openpencil/upstream/src/app/shell/menu/app-menu.ts`（actions）
- Modify: `apps/openpencil/upstream/src/app/shell/keyboard/registry.ts:117-119`（Ctrl+S）

- [ ] **Step 1: 改 schema.ts 的 File 组**

把 `APP_MENU_SCHEMA` 第一个分组（`label: 'File'` 的 `items`，现 33-53 行）整体替换为：

```ts
    items: [
      { id: 'save', label: 'Save', shortcut: 'MOD+S' },
      {
        id: 'export',
        label: '导出',
        sub: [
          { id: 'export-doc-fig', label: '.fig' },
          { id: 'export-doc-png', label: 'PNG' },
          { id: 'export-doc-svg', label: 'SVG' }
        ]
      },
      {
        id: 'export-selection',
        label: 'Export Selection',
        shortcut: 'MOD+SHIFT+E',
        sub: [
          { id: 'export-png', label: 'PNG' },
          { id: 'export-svg', label: 'SVG' },
          { id: 'export-fig', label: '.fig' }
        ]
      },
      { id: 'import', label: '导入' }
    ]
```

> `save` 仍走 i18n（`translatedMenuItemLabels.save → 'save'` = 保存）；`export-selection` 保持现状（i18n）；`export`/`import` 用硬编码中文 label（`menuLabel` 在无 i18n 映射时回退 `entry.label`）。

- [ ] **Step 2: 改 files.ts 让导入载入当前 tab**

`src/app/shell/menu/files.ts`：
- 顶部 import 把 `openFileInNewTab` 换成同时引入 `openFileInCurrentTab`：

```ts
import { openFileInCurrentTab } from '@/app/tabs'
```

- 第 10-13 行 `fileDialog.onChange` 内：`void openFileInNewTab(file)` → `void openFileInCurrentTab(file)`
- 第 69 行 showOpenFilePicker 分支：`await openFileInNewTab(file, handle)` → `await openFileInCurrentTab(file, handle)`
- 第 15-23 行 `setOpenPencilOpenFileHandler` 内第 21 行：`await openFileInNewTab(file, undefined, path)` → `await openFileInCurrentTab(file, undefined, path)`

> Tauri 路径（第 43 行 `openFileFromPath`）保持 `openFileInNewTab`（桌面端非本次目标，避免误改）。`importFileDialog()`（第 79-81 行）保持不变，作为导入入口。

- [ ] **Step 3: 改 app-menu.ts 的 actions**

`src/app/shell/menu/app-menu.ts`：
- 顶部加 import：

```ts
import { importFileDialog } from '@/app/shell/menu/files'
import { worksyManualSave } from '@/app/worksy/bridge'
```

（注意：原 `import { openFileDialog } from '@/app/shell/menu/use'` 保留即可，`open` action 不再需要但留着无害。）

- 把 `actions`（现 63-76 行）替换为：

```ts
  const actions: Partial<Record<string, () => void>> = {
    save: () => {
      if (!worksyManualSave()) void store.saveFigFile()
    },
    import: () => void importFileDialog(),
    'export-doc-fig': () => void store.exportTarget({ scope: 'document' }, 'fig'),
    'export-doc-png': () => void store.exportTarget({ scope: 'document' }, 'png', { scale: 1 }),
    'export-doc-svg': () => void store.exportTarget({ scope: 'document' }, 'svg'),
    'export-selection': () => exportSelection('png'),
    'export-png': () => exportSelection('png'),
    'export-svg': () => exportSelection('svg'),
    'export-fig': () => exportSelection('fig'),
    cut: () => document.execCommand('cut'),
    ...createSharedEditorMenuActions(setTheme)
  }
```

> 移除了 `new` / `open` / `save-as` 三个 action（菜单已无对应项）。`exportSelection` 局部函数（59-61 行）与 `store.exportSelection` 保持不动。

- [ ] **Step 4: 改 keyboard/registry.ts 的 Ctrl+S**

`src/app/shell/keyboard/registry.ts`：
- 顶部加 import：

```ts
import { worksyManualSave } from '@/app/worksy/bridge'
```

- 把 `id: 'save'` 项（现 117-119 行）的 `run` 改为：

```ts
      run: ({ store }) => {
        if (!worksyManualSave()) void store.saveFigFile()
      }
```

> `save-as`（MOD+Shift+S，91-93 行）键盘绑定保留不动（菜单虽无入口，快捷键仍可本地另存，无害且非本次目标）。

- [ ] **Step 5: 构建**

Run: `cd apps/openpencil/upstream && bun run build`
Expected: 构建成功（无 TS 报错；`store.exportTarget`/`store.saveFigFile` 均为已暴露方法）

- [ ] **Step 6: Commit**

```bash
git add apps/openpencil/upstream/src/app/shell/menu/schema.ts apps/openpencil/upstream/src/app/shell/menu/files.ts apps/openpencil/upstream/src/app/shell/menu/app-menu.ts apps/openpencil/upstream/src/app/shell/keyboard/registry.ts
git commit -m "feat(iter/18): OpenPencil 文件菜单精简为 保存/导出/导出所选/导入 + Ctrl+S 路由 Worksy 保存"
```

---

## Task 6: 删除左上角标题栏整行

**Files:**
- Modify: `apps/openpencil/upstream/src/components/AppMenu.vue:62-89`

- [ ] **Step 1: 删标题栏 div**

删除 `src/components/AppMenu.vue` 模板里第一个内层 `<div class="flex items-center gap-2 px-2 py-1.5">...</div>`（现 62-89 行整块：logo `<img>` + 文件名 `<input>`/`<span>` + 折叠按钮 `<Tip>`）。保留外层 `<div class="shrink-0 border-b border-border">`（61 行）与菜单栏行（90-166 行）。

删除后模板顶部应为：

```html
  <div class="shrink-0 border-b border-border">
    <div v-if="!IS_TAURI" class="flex items-center px-1 pb-1">
      <MenubarRoot ...>
```

- [ ] **Step 2: 清理因删模板而未用的 script 绑定**

标题栏删除后，以下仅服务标题栏的绑定变为未用，删之以免 TS/lint 报未用变量：
- 删 `import { templateRef } from '@vueuse/core'`（line 3）
- 删 `import { useDocumentNameRename } from '@/app/shell/menu/document-name'`（line 27）
- 删 `const { rename, editingName, startRename, commitRename } = useDocumentNameRename(store)`（line 45）
- 删 `const nameInput = templateRef<HTMLInputElement>('nameInput')`（line 46）
- 删 `watch(nameInput, (input) => { if (input) void rename.focusInput(input) })`（line 48-50）及顶部 `import { watch } from 'vue'`（line 2，若 watch 不再被用到）
- `store`（line 43）仍被菜单/折叠逻辑外的部分使用？删标题栏后 `store.state.showUI`、`store.state.documentName` 不再在模板引用。`store` 仍由 `useAppMenu()` 内部用，但本组件 `const store = useEditorStore()`（line 43）若无其他引用则删之；`appMenuShortcutLabel`、`t`（useI18n）若仅标题栏 Tip 用到也一并清理。

> 实操：删完模板后跑构建，按 TS "declared but never used" 报错逐个清理 import/const，直到构建干净。**不要保留未用绑定。**

- [ ] **Step 3: 构建**

Run: `cd apps/openpencil/upstream && bun run build`
Expected: 构建成功，无未用变量报错

- [ ] **Step 4: Commit**

```bash
git add apps/openpencil/upstream/src/components/AppMenu.vue
git commit -m "feat(iter/18): OpenPencil 去掉左上角标题栏整行（logo/文件名/折叠按钮）"
```

---

## Task 7: admin DesignDetail postMessage handler（落库 + 缩略图）

**Files:**
- Modify: `apps/admin/src/views/project/DesignDetail.vue`

- [ ] **Step 1: 扩展 import**

把第 6 行 import 改为加入 `uploadThumbnail`：

```ts
import { getDesign, getDesignAiConfig, updateDesign, uploadThumbnail, type DesignDetail } from '@/api/designs'
```

- [ ] **Step 2: 替换 postMessage 段（现 69-85 行）**

把现有 `onMessage` 占位（69-85 行）整段替换为：

```ts
const OP_SOURCE = 'worksy-openpencil'

function postToIframe(message: Record<string, unknown>) {
  iframeRef.value?.contentWindow?.postMessage(
    { source: OP_SOURCE, ...message },
    window.location.origin,
  )
}

function base64PngToBlob(b64: string): Blob {
  const bin = atob(b64)
  const bytes = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i)
  return new Blob([bytes], { type: 'image/png' })
}

// 持久化桥：与 iframe 内 OpenPencil 的 worksy-bridge 配对。
async function onMessage(ev: MessageEvent) {
  if (ev.origin !== window.location.origin) return
  const msg = ev.data
  if (!msg || typeof msg !== 'object' || msg.source !== OP_SOURCE) return
  switch (msg.type) {
    case 'op-ready': {
      // 兜底：op-ready 早于 loadAll 完成时，按需补拉
      if (!design.value) {
        try {
          design.value = await getDesign(dsnId.value)
        } catch {
          /* 加载失败：下发空内容，编辑器留白 */
        }
      }
      postToIframe({ type: 'op-load', content: design.value?.content_json ?? null })
      break
    }
    case 'op-save': {
      try {
        await updateDesign(dsnId.value, { content_json: msg.content })
        if (typeof msg.thumbnail === 'string' && msg.thumbnail) {
          try {
            await uploadThumbnail(dsnId.value, base64PngToBlob(msg.thumbnail))
          } catch {
            /* 缩略图 best-effort */
          }
        }
        postToIframe({ type: 'op-saved', ok: true })
      } catch (e) {
        toast.error('保存失败')
        postToIframe({ type: 'op-saved', ok: false, error: String(e) })
      }
      break
    }
    default:
      break
  }
}

onMounted(() => window.addEventListener('message', onMessage))
onUnmounted(() => window.removeEventListener('message', onMessage))
```

> `iframeRef`、`design`、`dsnId`、`toast`、`onMounted`、`onUnmounted`、`getDesign`、`updateDesign` 均已在文件内可用。

- [ ] **Step 3: 类型检查 + 构建**

Run: `cd apps/admin && pnpm type-check && pnpm build`
Expected: 通过（无 vue-tsc 报错）

- [ ] **Step 4: Commit**

```bash
git add apps/admin/src/views/project/DesignDetail.vue
git commit -m "feat(iter/18): DesignDetail 接通 OpenPencil 持久化桥（落库 content_json + 缩略图）"
```

---

## Task 8: 重新生成补丁（含新增文件）并校验可应用

**Files:**
- Modify: `apps/openpencil/worksy-subpath.patch`

- [ ] **Step 1: 标记新增文件为 intent-to-add（否则 git diff 不含它们）**

```bash
UP=apps/openpencil/upstream
git -C "$UP" add -N src/app/worksy/codec.ts src/app/worksy/codec.test.ts src/app/worksy/bridge.ts
```

- [ ] **Step 2: 重新生成补丁**

```bash
git -C apps/openpencil/upstream diff > apps/openpencil/worksy-subpath.patch
echo "新增文件应出现 3 处 new file mode:"
grep -c "new file mode" apps/openpencil/worksy-subpath.patch
```
Expected: `3`（codec.ts / codec.test.ts / bridge.ts）

- [ ] **Step 3: 校验补丁能在干净 pin 上应用**

```bash
UP=apps/openpencil/upstream
PIN=4bc1698e9359fd395c9cc57c158c96bc19d8add4
git -C "$UP" reset -q                 # 取消 intent-to-add 暂存
git -C "$UP" checkout -f "$PIN"
git -C "$UP" clean -fd src/app/worksy  # 清掉新增文件，模拟干净 pin
git -C "$UP" apply --check apps/openpencil/worksy-subpath.patch && echo "✅ apply --check 通过"
git -C "$UP" apply apps/openpencil/worksy-subpath.patch   # 恢复工作树
```
Expected: `✅ apply --check 通过`

- [ ] **Step 4: Commit**

```bash
git add apps/openpencil/worksy-subpath.patch
git commit -m "build(iter/18): 重生成 worksy-subpath.patch（含菜单/标题栏/bridge 改动）"
```

---

## Task 9: 重建 dist + playwright 冒烟

**Files:**
- 产物：`apps/openpencil/dist/`（gitignore，不提交）

- [ ] **Step 1: 重建 dist**

Run: `./apps/openpencil/build.sh`
Expected: 末行 `✅ OpenPencil dist 就绪 …`；构建成功

- [ ] **Step 2: 跑 OpenPencil playwright 冒烟（编辑器仍能启动）**

Run: `cd apps/openpencil/upstream && bun run test 2>&1 | tail -20`
Expected: 既有 e2e 通过（编辑器加载、canvas 渲染）。**若既有用例断言到"标题栏文件名 / 新建 / 打开 / 关闭标签页"等已删元素而失败**，按本次改动更新该断言（记录改了哪条），不得为绿而跳过有效用例。

- [ ] **Step 3: Commit（若上一步更新了 e2e 用例则提交；否则跳过）**

```bash
git add apps/openpencil/upstream/tests
git -C apps/openpencil/upstream add -N tests   # 若有新增测试文件
git commit -m "test(iter/18): 对齐 OpenPencil 菜单/标题栏改动的 e2e 断言"
# 注：若更新了 upstream/tests，需重跑 Task 8 把改动并进补丁
```

---

## Task 10: 端到端人工验收（决定性验证）

**前置：** `./scripts/start-services.sh`（4 进程全起）；浏览器登录 admin。

- [ ] **Step 1: 保存往返**
进任一项目 → 设计 Tab → 新建/打开一个设计 → 画几个图形 → 按 Ctrl+S（或文件→保存）→ 刷新整页 → **设计内容仍在**。
Expected: 内容持久化；无"保存失败"toast。

- [ ] **Step 2: 自动保存**
画一个图形后**不手动保存**，停手等约 3 秒 → 刷新 → **新图形仍在**。
Expected: 防抖自动保存生效。

- [ ] **Step 3: 导入**
文件→导入 → 选本地一个 `.fig` 文件 → **当前画布被替换为该文件内容**（不新开标签）→ 保存 → 刷新仍在。
Expected: 导入到当前设计。

- [ ] **Step 4: 导出**
文件→导出→.fig / PNG / SVG，分别触发 → 浏览器各下载一个对应文件。
文件→导出所选内容（先选中元素）→ PNG/SVG/.fig 仍可用。
Expected: 4 项导出均下载成功。

- [ ] **Step 5: UI 形态**
顶部**无标题栏**（无 logo/Untitled/折叠按钮那一行）；文件菜单**仅 4 项**：保存 / 导出 / 导出所选内容 / 导入。
Expected: 与需求一致。

- [ ] **Step 6: 缩略图（best-effort）**
返回设计列表 → 该设计卡片显示**缩略图**（保存后回写）。
Expected: 有缩略图（失败不阻断、可后续排查）。

- [ ] **Step 7: 记录验收结果**
把每步实际结果（通过/问题）如实记下；有问题回到对应 Task 修复 → 重跑 Task 8/9。

---

## 自检（已完成）

**1. spec 覆盖：**
- 标题栏整行去掉 → Task 6 ✅
- 文件菜单 4 项 → Task 5（schema/actions）✅
- 保存写进 Worksy（手动+自动）→ Task 3（bridge save/autosave）+ Task 5（save 路由）+ Task 7（落库）✅
- 加载闭环 → Task 3（op-load）+ Task 7（op-ready→回传 content_json）✅
- 导入到当前 → Task 2（openFileInCurrentTab）+ Task 5（files.ts/import action）✅
- 导出 .fig/PNG/SVG 整文档 → Task 5（export-doc-* → exportTarget scope:'document'）✅
- 导出所选内容保持 → Task 5（保留 export-selection）✅
- 缩略图 → Task 3（renderExportImage）+ Task 7（uploadThumbnail）✅
- 存储格式 content_json base64 → Task 1（codec）✅
- 补丁含新增文件 → Task 8（git add -N）✅

**2. 占位符扫描：** 无 TBD/TODO；每个代码步含完整代码。

**3. 类型/命名一致性：** `worksyManualSave`（bridge 导出，Task 3）在 Task 5 的 app-menu.ts/registry.ts 调用名一致；`openFileInCurrentTab`（Task 2 导出）在 Task 3/5 调用名一致；`content_json` 字段名前后端一致；消息类型 `op-ready/op-load/op-save/op-saved` + `source:'worksy-openpencil'` 两端一致。
