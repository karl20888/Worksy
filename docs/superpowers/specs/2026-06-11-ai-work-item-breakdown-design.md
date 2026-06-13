# Worksy iter/9 设计 —— AI 需求拆解（Story → 子任务）

> 状态：设计已评审通过，待转实施计划
> 日期：2026-06-11
> 范围：路线图方向 #6 AI 能力延伸（iter/8 起草的下一步）。从 dev 切 `iter/9`。

## 1. 概述与目标

在 iter/8（工作项 AI 起草 + LLM 配置基础设施）之上，新增「**选一个 Story → AI 拆解成多个 Task/Bug 子项**」能力：用户在 Story 详情点「AI 拆解」（可填拆解提示），AI 流式逐条吐出子任务清单，用户勾选/微调后一键批量创建为该 Story 的子项。

**增强版**（用户选定）：含拆解提示输入 + 子项估算（story_point）+ 流式逐条出现。

## 2. 背景与约束

- **层级约束**：Worksy `work_items.type` 只有 story/task/bug（无 Epic）。层级规则 `is_valid_parent_type`：story 必须顶层（无父），task/bug 父可空或父为 story。**所以拆解 = Story 拆成 task/bug 子项**（子项 `parent_id=story_id`），不存在 Epic→Story 多层。
- **复用 iter/8**：`llm_selector`（加 task_type）、`llm_client` 双协议流式（`stream_chat`）、配置后台（`model_configs` 加一行绑定）、`api/ai.ts`（fetchEventSource SSE）。**不新增表**。
- **教训承接 iter/8**：LLM 输出字段必须容错（acceptance_criteria 数组 bug 的教训）——`SubTaskDraft` 全字段宽松解析。

## 3. 整体架构与数据流

```
Story 详情点「AI 拆解」(可选拆解提示 hint)
        │
        ▼  POST /api/ai/work-item-breakdown {story_id, hint?}  (SSE)
  后端 ai_breakdown handler
        │  ① ensure_member 权限
        │  ② llm_selector 按 task_type="work_item_breakdown" 选模型
        │  ③ 取 Story(title+description) + hint 构造拆解 prompt
        │  ④ llm_client.stream_chat 调 LLM，要求输出 JSONL(每行一个子任务 json)
        ▼
  行缓冲逐行解析：每收满一行 → try parse SubTaskDraft
        │  成功 → SSE「item」事件(一条子任务)  ──→ 前端清单逐条追加
        │  失败(空行/解释行) → 静默跳过
        ▼
  流结束 → SSE「done」事件 {count}；错误 → 「error」事件 {message}
        │
        ▼  前端 BreakdownDialog：勾选要的 + 微调(标题/类型/优先级)
        ▼  点「批量创建 N 条」→ POST /api/work-items/batch {parent_id=story_id, items[]}
  批量创建端点(事务)：校验父 Story → 逐条取号 next_work_item_seq + parent_id + 建子项 → 返回子项列表
```

## 4. 数据模型

**不新增表**。仅：
- `model_configs` 加一行配置（admin 在配置后台绑定）：`task_type='work_item_breakdown'` → 某 provider + model。
- `model_config::ALL_TASK_TYPES` 常量加 `work_item_breakdown`。

子项落地复用 `work_items`（parent_id 挂到 Story）。

## 5. 后端设计（`backend/src/`）

### 5.1 model_config 加 task_type
`entity/model_config.rs`：`TASK_WORK_ITEM_BREAKDOWN = "work_item_breakdown"`，加入 `ALL_TASK_TYPES`、`is_valid_task_type`。

### 5.2 llm_selector 加入口
`services/llm_selector.rs` 加 `select_for_breakdown(db)`：复用 `fetch_default(db, TASK_WORK_ITEM_BREAKDOWN)`，未配置则 `ApiError::BadRequest` 引导去配置。

### 5.3 ai_breakdown handler（JSONL 流式逐条）
`handlers/ai.rs` 追加（与 work_item_draft 同文件）：
- `BreakdownRequest { story_id: i64, hint: Option<String> }`
- `SubTaskDraft`（全字段容错）：
  ```
  type(rename, task|bug) / title(String) / description(Option<String>) /
  priority(Option<String>) / story_point(Option<serde_json::Value>)
  ```
- `work_item_breakdown(State, user, Json(body)) -> Result<Sse<...>, ApiError>`：
  - `ensure_member` 取 Story 的 project_id（先查 Story 确认存在 + 是 story）
  - spawn 编排：selector → 取 Story title+description → 构造 prompt（含 hint）→ `stream_chat` token channel
  - **行缓冲状态机**：累积 token，每 `\n` 切行 → trim → 跳过空行/```fence 行 → `serde_json::from_str::<SubTaskDraft>` → 成功发 `item` 事件（type 非 task/bug 强制归 task），失败跳过
  - 结束发 `done`{count}；selector/LLM 错发 `error`
- 单测：`SubTaskDraft` 解析（task/bug、story_point 数字、缺字段容错）；行解析跳过坏行。

### 5.4 拆解 prompt（`SYSTEM_PROMPT_BREAKDOWN` 常量）
```
你是 Worksy 的「需求拆解助手」。把一个用户故事(Story)拆成若干可执行的开发任务(task)或缺陷(bug)。
输入：Story 标题+描述（+可选拆解提示）。
输出规则：
1. 每行输出一个完整 JSON 对象(JSONL)，代表一个子任务。
2. 不要数组、不要 markdown 代码块、不要解释/编号，只有一行行 JSON。
3. 字段：type("task"|"bug") / title(≤30字) / description(markdown) / priority(p0-p3,默认p2) / story_point(1/2/3/5/8/13/21,可选)。
4. 拆成 3-8 条，粒度适中(每条独立可交付)。全程中文。
```
user 消息：`Story：{title}\n描述：{description}\n{hint 提示行}`

### 5.5 批量创建端点 `POST /api/work-items/batch`
`handlers/work_items.rs` 追加：
- `BatchCreateRequest { parent_id: i64, items: Vec<BatchItem> }`，`BatchItem { type, title, description, priority, story_point }`
- `ensure_member`（项目成员）
- **事务**：取父 Story（确认存在、未删、type=story、拿 project_id）→ 逐条：`next_work_item_seq` 取号 + 拼 key + `parent_id=story_id` + `is_valid_parent_type` 校验 + status=backlog + reporter=user.id + 建 work_item → 收集返回
- **复用**：将现有单条创建的取号+建项核心抽成事务内可调函数，批量循环调（不复制逻辑）
- 返回创建的子项列表（含 id/key）

## 6. 前端设计（`apps/admin/src/`）

### 6.1 入口
`WorkItemDialog.vue`：编辑模式且 `form.type==='story'` 时，显示「🪄 AI 拆解子任务」按钮 → 打开 `BreakdownDialog`（传 story_id + title）。

### 6.2 拆解面板 `views/project/BreakdownDialog.vue`（@/ui）
- 顶部：Story 标题 + 「拆解提示」UiTextarea(可选) + 「开始拆解」UiButton
- 中部：流式清单——每个 `item` 事件 push 一行：UiCheckbox(原生 input) + UiInput(title) + UiSelect(type task/bug) + priority 展示 + story_point 展示 + description 折叠
- 底部：「批量创建 {勾选数} 条」UiButton → `batchCreate` → toast 成功 + `emit('created')` 关闭刷新
- 用 `@/ui` 的 UiDialog/UiDrawer + UiButton/UiInput/UiSelect/UiTextarea + toast，参照 iter/8 配置页与 WorkItemDialog 用法。

### 6.3 api
- `api/ai.ts` 加 `streamBreakdown(payload:{story_id,hint?}, handlers:{onItem,onDone,onError})`（fetchEventSource，事件 item/done/error）
- `api/workItems.ts`（或现有工作项 api）加 `batchCreate(parent_id, items)` → POST `/work-items/batch`

## 7. 权限
拆解（调 LLM）+ 批量创建：均 `ensure_member`（项目成员，与"创建工作项"同门）。配置后台仍 super_admin（iter/8 已有）。

## 8. 复用 iter/8 清单
| 复用 | 说明 |
|---|---|
| `llm_selector` | 加 `select_for_breakdown`，复用 `fetch_default` |
| `llm_client.stream_chat` | 双协议流式，原样复用 |
| 配置后台 | model_configs 加 `work_item_breakdown` 绑定（前端配置页 task_type 选项加一个） |
| `api/ai.ts` | 加 `streamBreakdown`，复用 fetchEventSource 模式 |
| ai handler 文件 | `handlers/ai.rs` 追加，与 work_item_draft 并列 |

## 9. YAGNI 边界（首版不做）
多层拆解（Epic 不存在）/ 拆解结果再拆 / AI 自动排期 estimate_hours / 拆解历史记录 / 跨 Story 批量拆 / work_item_links 关系（仅用 parent_id 结构层级）。

## 10. 验收要点
- 后端 `cargo test`：`SubTaskDraft` 解析单测（task/bug/容错/坏行跳过）；批量创建集成测试（#[serial] 连库：建 Story → batch 建 3 子项 → 断言 parent_id/key/取号连续）。
- 配 `work_item_breakdown` 模型后，`POST /api/ai/work-item-breakdown` 流式返回多个 `item` + `done`。
- 前端：Story 编辑弹窗见「AI 拆解」→ 面板流式逐条出现 → 勾选 → 批量创建 → Story 子项列表出现新 task/bug。
- 前端 `pnpm type-check` + `pnpm build` 通过。
- 端到端：配真实 LLM（如 vencho qwen3）真拆一个 Story 验收（spec 实测，吸取 iter/8 教训）。

## 11. 实施备注
- 从 dev 切 `iter/9`，subagent-driven + 主控亲核（沿用 iter/7/8）。
- 环境：docker PG 5434 / 后端 `PORT` (.env 配 18090，验收可换端口) / 登录字段 account / boss 超管。
- 不碰版本号文件。
