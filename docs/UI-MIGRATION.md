# Worksy 前端 UI 迁移接力文档

> **目的**：把整个 admin 前端从 **Element Plus** 迁到 **reka-ui + Tailwind v4 + lucide-vue-next** 的组合。
> 这份文档让任意新会话都能无缝接力 — 不用反复发现命名、路径、约定。

最近一次更新：2026-05-21（🎉 **迁移全部完成 + Element Plus 已卸载**）。

---

## 1. 当前进度（一目了然）

### 🎉 已 100% 迁移完毕

源码层面零 `element-plus` / `@element-plus/icons-vue` 引用，`package.json` 已卸载这两个依赖，`pnpm type-check` + `pnpm build` 双绿通过（生产 build 39.56s，dist 产物正常）。

### ✅ 已完成总览

**基础设施**
- 依赖：`reka-ui 2.9.7`、`tailwindcss@^4` + `@tailwindcss/vite`、`lucide-vue-next@0.543`、`class-variance-authority`、`tailwind-merge`、`clsx`
- Tailwind v4 配置：`src/styles/tailwind.css`（CSS-first，含暗色 `.dark` 覆盖、9 系语义色、自定义 `@utility kbd`）
- `vite.config.ts` 接入 `@tailwindcss/vite` 插件
- `main.ts` 已去除 `ElementPlus` / icon 全局注册 / element-plus CSS import；只剩 Pinia + Router + tailwind.css + global.css

**UI 套件（`src/ui/`，13 个组件 + 4 个工具）**
- 表单原子：`Button` / `Input` / `Textarea` / `Select` / `Badge` / `Card` / `Avatar` / `RadioGroup`
- Overlay：`Dialog`（reka-ui DialogRoot 一套 + scale-up 动画 + header/default/footer 槽位）/ `Drawer`（右侧滑入 + size 可控）
- 反馈：`ToastViewport` + `useToast()` / `toast.{success,error,warning,info}`（全局响应式队列，挂在 `App.vue`）
- 弹问：`ConfirmHost` + `confirmDialog(opts)`（Promise<boolean>，替代 ElMessageBox.confirm 的 throw 行为 — 取消 = false）
- 导航：`Tabs`（generic 泛型，用作路由 nav bar）
- 工具：`cn()` 类名合并 / `index.ts` 桶式导出

**视图层迁移完成**
- 布局：`layouts/DefaultLayout.vue`（侧栏 + 顶栏，含用户 reka-ui DropdownMenu）、`layouts/AuthLayout.vue`（双径向渐变 + blob 装饰）
- 工作台：`views/workspace/Index.vue`（Hero + 3 metric + 双列面板）
- 项目空间 8 Tab：`ProjectLayout`（UiTabs）、`ProjectOverview`、`ProjectBoard`（vuedraggable + 状态拖拽）、`ProjectList`（卡片 + 进度环 SVG + 新建 UiDialog 表单）、`ProjectWorkItems`（自写 table + 工具栏 4 select + 1 input）、`ProjectIterations`（table + 编辑弹窗 + 校验）、`ProjectMembers`（table + 添加成员搜索 + 角色 UiSelect 内联编辑）、`ProjectGantt`（vue-ganttastic + 顶部 UiSelect + 图例）、`ProjectDocs`（自写递归 `_DocsTreeNode.vue` 树 + md-editor-v3 + 版本侧栏）、`ProjectActivity`
- 老板驾驶舱：`DashboardLayout`（UiTabs）、`BossOverview`（5 数字卡 + 项目网格）、`BossGantt`（UiRadioGroup scope/range + 甘特）、`BurndownView`（双 chart.js）、`AuditOverview`、`MailQueue`（SMTP 状态卡 + 4 数字卡 + 过滤芯片 + table）
- 详情页：`views/WorkItemPage.vue`（样本基线，最早完成）
- 鉴权：`views/auth/Login.vue` + `Register.vue`（自写表单 + lucide icon + UiButton submit）

**组件层迁移完成**
- 大件抽屉：`WorkItemDialog.vue`（UiDrawer + 全屏切换 + UiSelect 全套 + 附件上传 + Bug 专属字段）
- 通信件：`NotificationBell.vue`（reka-ui PopoverRoot/Trigger/Portal/Content + 自写未读角标）、`SearchPalette.vue`（Teleport + 自写键盘导航 ↑↓ Enter Esc + tip-examples 一键填充）、`ShortcutCheatsheet.vue`（UiDialog 包装的 2 列分组）、`CommentSection.vue`（@ mention 自动完成 + UiAvatar）、`WorkItemLinksSection.vue`（自写搜索下拉 + 4 种关联类型分组）、`AuditTimeline.vue`（时间线 + sticky 日期 + 分页加载）
- 小件：`ThemeToggle.vue`（lucide Sun/Moon 旋转）、`EmptyArt.vue`（纯 SVG，无需迁移）

**Element Plus 替代工程**
- `api/client.ts`：401 → location.replace + 其他错误用 `toast.error`
- 全站 `ElMessage.{success,error,warning,info}` → `toast.xxx`（sed 一次过 14 文件）
- 全站 `ElMessageBox.confirm()` → `confirmDialog({ message, type })` + `if (!await ...) return` 模式（9 处，逐个 Edit）
- `ElMessageBox.prompt()`（仅 ProjectDocs 用了 3 次：新建文件夹 / 重命名 / 版本备注）→ 临时用原生 `window.prompt()`，等下次有更多 prompt 需求再抽 `UiPromptDialog`

**专属端口** — 后端 `18090`、前端 `5273`、PG `5434`（容器）

---

## 2. 技术栈与决策

### 选型

| 层 | 选型 | 备注 |
|---|---|---|
| Headless 组件 | **reka-ui 2.x**（前身 Radix Vue） | 提供 Dialog / Select / Popover / Tabs / Tooltip / Toast 等行为 + 无障碍 |
| 样式系统 | **Tailwind CSS v4** | 用 Vite 插件 `@tailwindcss/vite`，CSS-first 配置 |
| 图标 | **lucide-vue-next 0.543** | 1.0.0 被打了 deprecated 标，但 0.543 是稳定可用版 |
| 工具函数 | `class-variance-authority` + `tailwind-merge` + `clsx` | 处理变体 + 类名冲突合并 |
| 类型 | TypeScript 5.x（已有） | `<script setup lang="ts">` 全程 |

### 关键决策

- **Element Plus 与 reka-ui 并存**：迁移过程中 `element-plus` 暂不卸载，每个页面单独迁移完才能切换。最后一步统一移除。
- **暗色模式 via `.dark` class on `<html>`**：不用 `prefers-color-scheme`，由 `ThemeToggle` 组件用 `useDark()` 切类。Tailwind v4 用 `@custom-variant dark (&:where(.dark, .dark *))` 桥接。
- **设计令牌存在 CSS 变量**：所有色彩走 `var(--color-*)`，便于亮/暗一套定义两套值。**新组件用 Tailwind 任意 utility 写**，颜色用 `bg-[var(--color-primary)]` 这种 arbitrary value 引用。
- **不做 inline 文档化**：reka-ui 组件丰富，**不要急于全部包装**。需要哪个再加哪个，避免提前抽象。
- **WorkItemPage 是审美基线**：迁移其他页时参照它的间距/字号/层次。如果觉得"哪儿不对"，先在 WorkItemPage 上改、定型，再传染开。

---

## 3. 现有 UI 套件 API 速查

引入路径统一从 `@/ui` 桶式导入：

```ts
import { UiButton, UiInput, UiSelect, UiBadge, UiCard, UiAvatar, UiTextarea, cn } from '@/ui'
import type { SelectOption } from '@/ui'
```

### `UiButton`

```vue
<UiButton variant="primary" size="md" :loading="saving" @click="save">
  <Save :size="14" /> 保存
</UiButton>
```

- `variant`: `primary` | `secondary`（默认）| `outline` | `ghost` | `danger`
- `size`: `sm` | `md`（默认）| `lg` | `icon`
- `loading`：内置 spinner
- `as`：渲染为其他标签（默认 `button`）
- 内容自带 `flex gap-2`，可以塞 icon + 文字

### `UiInput`

```vue
<UiInput v-model="form.title" placeholder="标题..." :error="hasError" />
```

- `type`: 默认 `text`，也支持 `date` / `number` / `email` / `password` 等
- `size`: `sm` | `md`（默认）| `lg`
- `error`：红边

### `UiTextarea`

```vue
<UiTextarea v-model="form.description" :rows="6" autosize />
```

- `autosize`：随内容长高（resize: none）

### `UiSelect`

```vue
<UiSelect
  v-model="form.status"
  :options="[{ value: 'a', label: '一' }, { value: 'b', label: '二' }]"
  placeholder="选择..."
  clearable
  @update:model-value="markDirty"
/>
```

- `options`: `{ value: string|number, label: string }[]`
- `clearable`：下拉里加"清除选择"
- 使用 **reka-ui 的 SelectRoot / Portal**，自带键盘 ↑↓ / Enter / Esc

### `UiBadge`

```vue
<UiBadge variant="primary">主色</UiBadge>
<UiBadge :color="TYPE_META[type].color">动态色</UiBadge>
```

- `variant`: `default` / `primary` / `success` / `warning` / `danger` / `outline` / `ghost`
- `color`：直接传一个 hex 色，覆盖 variant（用于动态着色）

### `UiCard`

```vue
<UiCard padding="md" hoverable>...</UiCard>
```

- `padding`: `none` / `sm` / `md`（默认）/ `lg`
- `hoverable`：hover 抬起 + 阴影

### `UiAvatar`

```vue
<UiAvatar name="老板娘" :size="32" />
<UiAvatar :src="user.avatar_url" :size="48" name="fallback" />
```

- 没 `src` 时显示首字 + 名字 hash 颜色
- 有 `src` 时显示图片

---

## 4. 设计令牌（一定要记住的颜色）

定义在 `src/styles/tailwind.css` 里。**新页面写颜色时只用这些变量**，不要硬编码：

| 变量 | 用途 |
|---|---|
| `--color-bg` | 全局背景 |
| `--color-surface` | 卡片表面 |
| `--color-surface-soft` | 侧栏 / 输入框背景 / hover |
| `--color-border` | 边线 |
| `--color-border-strong` | 强化边线 / hover 边 |
| `--color-text` | 主文本 |
| `--color-text-soft` | 次要文本 |
| `--color-text-muted` | 弱文本 |
| `--color-text-faint` | 极弱文本（meta、时间） |
| `--color-primary` | 主色（蓝 `#3b6fe0`） |
| `--color-primary-soft` | 主色软底（hover / unread） |
| `--color-primary-strong` | 主色加深（hover button） |
| `--color-success` `--color-warning` `--color-danger` | 语义色 |
| `--color-success-soft` etc | 语义色软底 |

用法：

```vue
<div class="bg-[var(--color-surface)] border border-[var(--color-border)] text-[var(--color-text)]">
```

### 圆角 / 阴影

- `--radius-sm` (6px) / `--radius` (10px) / `--radius-lg` (14px)
- `--shadow-sm` / `--shadow` / `--shadow-lg`
- Tailwind 写法：`rounded-md`（用默认 6px）/ `rounded-lg`（10px）/ `rounded-xl`（14px）

---

## 5. 迁移工作流（每个文件按这个套路走）

1. **读原文件**：列出所有 `el-*` 标签 + `@element-plus/icons-vue` 引用
2. **对应到 UI 套件**：
   - `<el-button>` → `<UiButton>`
   - `<el-input>` → `<UiInput>`
   - `<el-textarea>` → `<UiTextarea>`
   - `<el-select>` + `<el-option>` → `<UiSelect :options>`
   - `<el-tag>` → `<UiBadge>`
   - `<el-card>` → `<UiCard>`（或直接 div + Tailwind classes）
   - `<el-avatar>` → `<UiAvatar>`
   - `<el-row :gutter="N">` + `<el-col :span="N">` → Tailwind `grid` 或 `flex`
   - `<el-icon><X /></el-icon>` → 直接 `<X :size="14" />` （lucide）
   - `<el-empty description="...">` → 复用 `<EmptyArt>`（或简单 div + 灰字）
   - `<el-divider>` → `<hr class="border-[var(--color-border)]">` 或 `<div class="h-px bg-[var(--color-border)]">`
   - `<el-form>` / `<el-form-item>` → 自写 `<form>` + `<label>`，验证用 `error` prop 暂时
   - `<el-dialog>` / `<el-drawer>` → 用 `reka-ui` 的 `DialogRoot/Portal/Content`（**待办：包装成 `UiDialog` / `UiDrawer`，下次会话首要任务**）
   - `<el-table>` → 自写 `<table>` + Tailwind，或用 `@tanstack/vue-table`（**待办：评估**）
   - `<el-tabs>` → 用 `reka-ui` 的 `TabsRoot/List/Trigger/Content`（**待办：包装 `UiTabs`**）
   - `<el-tree>` → 自写递归组件（**待办：`UiTree` 或就用现成 reka-ui 的 ?**, reka-ui 暂无 Tree primitive ）
   - `<el-dropdown>` → reka-ui 的 `DropdownMenu`（**待办：包装 `UiDropdown`**）
   - `<el-date-picker>` → 用原生 `<input type="date">`（已演示）或装 `@vuepic/vue-datepicker`
   - `<el-upload>` → 自写 `<input type="file">` + Tailwind（已演示）
   - `<el-message>` / `<el-message-box>` → **临时保留**（替换太散），最后做 Toast 系统统一替换
   - `<el-loading>` 指令 → 临时用 `<Loader2 class="animate-spin">` 包一层
   - `<el-radio-group>` / `<el-radio-button>` → 自写 button group + Tailwind
3. **写新模板**：参照 `WorkItemPage.vue` 的间距/字号/层次
4. **类型检查**：`pnpm type-check`
5. **视觉对照**：浏览器看一下，特别注意暗色模式
6. **提交（如果使用 git）**

---

## 6. 启动与验证

### 端口约定（专属，永不变）

| 服务 | 端口 |
|---|---|
| 后端 | **18090** |
| 前端 | **5273** |
| PG（docker） | **5434** |

### 命令

```bash
# 1. PG（如果没起）
cd /home/karl/Working/creation/working
docker compose up -d

# 2. 后端
cd /home/karl/Working/creation/working/backend
cargo run                              # 监听 18090

# 3. 前端
cd /home/karl/Working/creation/working/apps/admin
pnpm dev                                # 监听 5273

# 4. 类型检查
cd /home/karl/Working/creation/working/apps/admin
pnpm type-check
```

### 访问

- 登录：[http://172.30.252.124:5273/auth/login](http://172.30.252.124:5273/auth/login)
- 工作项详情（reka-ui 样本页）：[http://172.30.252.124:5273/work-items/2](http://172.30.252.124:5273/work-items/2)

### 已有账号

| 用户 | 密码 | 角色 |
|---|---|---|
| `boss` | `boss123` | super_admin |
| `dev01` | `dev01123` | member（多项目 dev） |
| `qa01` | `qa01pwd` | member（qa） |
| `evan` | `evanpwd` | member（pm） |
| `alice` | `alicepwd` | member（设计师） |
| `bob` | `bobpwd` | member（前端） |
| `charlie` | `charliepwd` | member（后端） |
| `diana` | `dianapwd` | member（QA） |
| `frank` | `frankpwd` | member（移动端） |

### 数据规模（种子已铺）

- 7 个项目（DEMO / TEST / FE / BE / MOB / DSGN / OPS）
- 71+ 个工作项跨多个迭代
- ~24 个文档、100+ 条通知 / 邮件队列条目

---

## 7. 关键 gotchas

1. **lucide-vue-next 1.0.0 deprecated**：实际锁定到 `0.543`。装时如果 1.0.0 被强行装上，运行 `pnpm add lucide-vue-next@0` 回到 0.x。
2. **Tailwind v4 vs v3 不同**：v4 用 CSS 写配置 (`@theme {}` 块)，没有 `tailwind.config.js`。我们用 v4。
3. **`:deep()` 仍然要用**：覆盖 reka-ui Portal 渲染的元素时（如 SelectContent）。
4. **暗色变量切换**：不要写 `dark:bg-zinc-900` 这类硬编码，**只用 `var(--color-*)`**，暗色由 `.dark` class 自动覆盖。
5. **reka-ui Select 内部值是 string**：我们的 `UiSelect` 已做了 number/string 转换包装，注意 `update:model-value` 会传回原始类型。
6. **WorkItemPage 内嵌的旧组件**：`<WorkItemLinksSection>` 和 `<CommentSection>` 仍是 Element Plus 写法。迁移它们时视觉风格要对齐样本页（间距、字号、色彩）。
7. **`el-message` / `el-message-box` 暂留**：迁完所有视图组件后，最后一波统一替换。建议建一个 `useToast()` composable + reka-ui 的 Toast。
8. **Element Plus 全局图标注册仍在 main.ts**：`for (const [name, component] of Object.entries(ElementPlusIconsVue)) { app.component(name, component) }` — 迁完所有页面再删。
9. **vite.config.ts 的 host: '0.0.0.0'**：是 WSL2 → Windows 主机访问必需的。不要去掉。
10. **package.json 的 dev 脚本是 `vite --host`**：之前用户手改过，保留。`--host` 是 CLI flag，效果同 `host: true`。

---

## 8. 下一步建议从哪开始

按优先级 1 起步 — **DefaultLayout（侧栏 + 顶栏）**。理由：
- 用户每个页面都会看到，迁完它即刻就有"全站一致感"
- 包含的 el 组件最多（container/aside/dropdown/avatar/tag/icon），迁完之后小组件 API 都会沉淀几个
- 工作量约 40 min，单次会话能消化

**第二步**：Auth 路径上的两个文件（`AuthLayout.vue` + `Login.vue` + `Register.vue`）— 进入门户改观感最明显。

**第三步**：`workspace/Index.vue` 工作台首页 — 用户登录后看到的第一屏。

**包装 `UiDialog` / `UiDrawer` / `UiTabs` / `UiDropdown`** — 任何时候第一次遇到对应 `el-*` 时顺手包装，**只包目前用到的 props**，不要面面俱到。这些会沉淀进 `src/ui/` 然后被后续页面复用。

---

## 9. 提示给"接力 agent"的 prompt 模板

> 我们正在迁移 Worksy 项目的前端，从 Element Plus 换成 reka-ui + Tailwind v4 + lucide-vue-next。
> 接力文档：`docs/UI-MIGRATION.md`，请先读它。
> 这次会话目标：迁移 [文件/区块]。
> 端口：后端 18090，前端 5273。
> 启动：`cd backend && cargo run` 和 `cd apps/admin && pnpm dev`。
> 完成后跑 `pnpm type-check` 验证。
> 完成多个文件后更新接力文档第 1 节"已完成"清单。

---

## 10. 进度记录（每次迁移更新）

| 日期 | 完成项 | 备注 |
|---|---|---|
| 2026-05-21 | 装依赖、配 Tailwind v4、`src/ui/*` 6 组件、`WorkItemPage.vue` 重写 | 样本页阶段 |
| 2026-05-21 | `layouts/DefaultLayout.vue`（侧栏 + 顶栏） | reka-ui DropdownMenu inline 用，未抽 `UiDropdown`；lucide 替换全部图标；type-check 通过 |
| 2026-05-21 | `views/workspace/Index.vue`（工作台首页） | el-card 自写壳；UiBadge 颜色全部走 `:color` / `variant`；v-loading → 行内 Loader2 |
| 2026-05-21 | `src/ui/Dialog.vue` + `views/project/ProjectList.vue` | UiDialog 沉淀（reka-ui Dialog 一套 + 进出场动画）；ProjectList 含表单校验改自写 validate()；进度环 SVG inline |
| 2026-05-21 | `ProjectBoard` + `ProjectWorkItems` + `ProjectLayout/DashboardLayout` + `UiTabs` + `ProjectOverview` + `ProjectActivity` + `AuditOverview` + `ProjectIterations` + `ProjectMembers` + `ProjectGantt` + `ProjectDocs`（+ `_DocsTreeNode`） | 一波单会话推进；新沉淀 `UiTabs`；ProjectDocs 树用独立 SFC 递归避免双 default export 冲突；prompt() 临时用原生 |
| 2026-05-21 | `BossOverview` + `BossGantt` + `BurndownView` + `MailQueue` + `UiRadioGroup` | 老板驾驶舱 4 件套；RadioGroup 沉淀给 BossGantt 用；图表色全换 `--color-*` |
| 2026-05-21 | `AuthLayout` + `Login` + `Register` | 登录入口全套，含极光 + blob 装饰背景 + 渐变 logo |
| 2026-05-21 | `UiDrawer` + `WorkItemDialog`（大件抽屉） | reka-ui Dialog 适配右侧 slide-in；含全屏切换 + 附件上传 + Bug 专属字段 |
| 2026-05-21 | 7 个 components（NotificationBell / SearchPalette / ShortcutCheatsheet / ThemeToggle / CommentSection / WorkItemLinksSection / AuditTimeline） | NotificationBell 用 reka-ui Popover；@ mention 自动完成保留 |
| 2026-05-21 | toast / confirmDialog 系统 + 全站 ElMessage 替换 + 卸载 element-plus | sed 一次过 14 文件 imports + 方法名；9 处 confirm 手改；`main.ts` 清干净；`pnpm remove element-plus @element-plus/icons-vue`；type-check + build 双绿 ✅ |
| | | |

---

🚀 **路线清晰，可以多会话接力推进。建议每次会话承诺 2-3 个文件，避免战线过长。**
