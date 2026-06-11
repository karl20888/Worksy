# Worksy AI 能力 #6 首版设计 —— 工作项智能起草

> 状态：设计已评审通过，待转实施计划
> 日期：2026-06-09
> 范围：路线图方向 #6「接入 AI 能力」首个落地点。从 dev 切 `iter/8`。

## 1. 概述与目标

Worksy AI 首版 = 两块：

1. **LLM 配置基础设施**（借用 `~/Working/TianXing/amis-ai/` 的成熟方案，做减法精简）—— 在「系统设置」里配置 LLM 供应商 + 模型，不硬编码。
2. **工作项 AI 起草**（流式）—— 用户在 WorkItemDialog 输入一句话，AI 流式生成一个结构化工作项草稿，填进表单待人审阅保存。

**为什么先做这个**：贴合「敏捷协作工作台」核心、价值直接（PM/PO 高频）、复用现有 WorkItemDialog、闭环短风险低，可作为后续 AI 场景（拆解/总结/归因）的基础设施。

## 2. 背景与约束

- **"零外部依赖"定位的取舍**：Worksy 招牌是「单 Rust 进程 + 单 PG，零外部中间件」。AI 通过 **opt-in 外接** LLM 服务实现，不破坏定位：没配 provider 就禁用「AI 起草」（像 SMTP 没配就停邮件）；可纯本地 Ollama，数据不出内网。核心工作台仍零中间件。
- **技术底座现成**：后端已有 `reqwest 0.12`（json/rustls）调 LLM；SSE 流式（M3 通知 + 前端 `@microsoft/fetch-event-source`）现成；tokio 异步现成。
- **同栈借用**：amis-ai 后端也是 Rust + SeaORM，provider/model 配置代码可高度借用；前端 React/TSX 需重写为 Vue3 + `@/ui`(reka-ui + Tailwind v4，项目自封装组件库，非 Element Plus)。

## 3. 整体架构与数据流

```
用户在 WorkItemDialog 顶部输入:「做个登录页，支持手机验证码登录」
        │
        ▼  POST /api/ai/work-item-draft   (SSE)
  后端 ai handler
        │  ① llm_selector 按 task_type="work_item_draft" 查表 → provider+model+protocol
        │  ② 按 protocol(openai/anthropic) 组装请求, stream=true 调 LLM
        ▼
  LLM 流式吐 token ──┬─→ SSE「delta」事件(摘要部分) → 前端"AI 起草中…"预览区逐字显示
        │ 后端累积    │
        ▼            │
  收完整→抠 json fence→解析 ─→ SSE「result」事件(结构化字段) → 前端灌进表单
        │
        ▼
  用户审阅/修改 → 点保存(走现有 POST /api/projects/:id/work-items)
```

## 4. 数据模型（借 amis-ai 两张表，套 Worksy 约定）

### `llm_providers`
| 字段 | 类型 | 说明 |
|---|---|---|
| id | i64 | 主键 |
| org_id | i64 | 默认 1（多租户预留） |
| name | String | 供应商显示名（如「DeepSeek 官方」） |
| base_url | String | API 基址 |
| api_key | String | `skip_serializing`，不回前端 |
| protocol | String | `openai` \| `anthropic`（显式选，按它路由不猜模型名） |
| is_active | bool | 是否启用 |
| created_at / updated_at / deleted_at | DateTime<FixedOffset> | Worksy 时间戳 + 软删 |

> 砍掉 amis-ai 的 `capability_tier` / `preferred_model`（auto 模式专用）。

### `model_configs`
| 字段 | 类型 | 说明 |
|---|---|---|
| id | i64 | 主键 |
| org_id | i64 | 默认 1 |
| task_type | String | 首版只 `work_item_draft`，保留字段以备扩展 |
| provider_id | i64 | FK → llm_providers |
| model_name | String | 如 `deepseek-chat` |
| temperature | f32 | 采样温度 |
| max_tokens | Option<i32> | 上限 |
| is_active | bool | 是否启用 |
| created_at / updated_at / deleted_at | DateTime<FixedOffset> | 同上 |

bootstrap 建这 2 表；不种子数据（由 super_admin 在 UI 配置）。

## 5. 后端设计（`backend/src/`）

### 5.1 services/llm_selector.rs（精简版）
- 借 amis-ai 的 `fetch_default_for_task_type` 核心：按 `task_type` 查 `model_configs`(is_active) → 关联 `llm_providers`(is_active) → 返回 `LlmDecision { base_url, api_key, model, protocol }`。
- 对外入口 `select_for_work_item_draft(state) -> Result<LlmDecision, String>`，task_type fallback 链 `["work_item_draft"]`（首版单元素，未配置则报错引导去「系统设置」）。保留 fallback 链结构便于将来加 `generation` 兜底。
- **砍掉** amis-ai 的 auto 复杂度评分（`score_amis_complexity`）、历史成功率、A/B、category override、quota 降级、capability_tier 分档 —— 均为 amis 生成场景专用。

### 5.2 services/llm_client.rs（双协议 + 流式）
- `LlmConfig { base_url, api_key, model, protocol, temperature, max_tokens }`。
- `chat_stream(config, system_prompt, user_msg, on_token)`：按 `protocol` 分支构造请求，`reqwest` 取 `bytes_stream()`，逐块解析 SSE 行，回调 `on_token(&str)`。
  - **openai**：`POST {base_url}/v1/chat/completions`，body `{model, messages, stream:true, temperature, max_tokens}`，解析 `data: {choices:[{delta:{content}}]}`，遇 `data: [DONE]` 结束。
  - **anthropic**：先**规范化 base_url**（去尾部 `/v1` 防 `/v1/v1`），`POST {base_url}/v1/messages`，header `anthropic-version` + `x-api-key`，body `{model, system, messages, stream:true, max_tokens}`，解析 `event: content_block_delta` 的 `delta.text`。
- 借 amis-ai 的调用实现（`handlers/conversation.rs` 的 openai stream、`claw_agent_client.rs` 的协议路由）作参照。

### 5.3 handlers/llm_admin.rs（配置后台，super_admin）
- `GET/POST /api/llm/providers`、`PATCH/DELETE /api/llm/providers/:id`
- `GET/POST /api/llm/models`、`PATCH/DELETE /api/llm/models/:id`
- `POST /api/llm/providers/:id/test`：用最小请求测试连通性（返回 ok/错误信息）
- 权限门：`super_admin`（沿用 `CurrentUser` + system_role 校验）。

### 5.4 handlers/ai.rs（起草端点，SSE）
- `POST /api/ai/work-item-draft`，body `{ input: String, project_id: i64, type?: String }`。
- 鉴权：`CurrentUser` + 项目成员（沿用现有「创建工作项」角色门）。
- 流程：selector 选模型 → 取项目名作上下文 → 构造 messages → `llm_client.chat_stream` → axum `Sse` 响应。
- **流式状态机**（B 方案）：维护 buffer + `in_json` 标志。
  - 检测 ```` ```json ```` 标记**之前**的 token → 发 `delta` 事件 `{text}`（摘要）。
  - 标记**之后**的 token → 仅累积。
  - 流结束 → 从 buffer 抠出 json fence 内容，解析为 `WorkItemDraft` → 发 `result` 事件。
  - LLM 报错 / JSON 解析失败 → 发 `error` 事件 `{message}`。
- 收尾记一笔 `audit_log`（action=`ai_work_item_draft`，target_type=project，留痕谁用了 AI）。

### 5.5 起草输入/输出契约
**输入**：`{ input(必填), project_id, type?(用户预选则 AI 优先按它，否则 AI 判断) }`

**输出 schema**（严格对齐 work_items 字段，type 为 **story/task/bug**）：
```json
{
  "type": "story | task | bug",
  "title": "简短标题(≤30字)",
  "description": "详细描述(markdown)",
  "priority": "p0 | p1 | p2 | p3",
  "acceptance_criteria": "Given-When-Then(story 必填, 其他可选)",
  "story_point": "1/2/3/5/8/13/21 之一(可选, AI 建议)",
  "extras": { "severity": "...", "reproduce_steps": "..." }
}
```
> `extras` 仅 `type=bug` 时填。AI **不碰**：key（系统生成）/ status（默认 backlog）/ assignee / iteration_id（上下文带）/ parent_id（关系，首版单项起草不涉及）。

### 5.6 system prompt 草稿（实现时微调）
````
你是 Worksy 敏捷工作台的「工作项起草助手」。根据用户一句话，产出一个结构良好的工作项。

类型(type)三选一：
- story：用户故事/需求（顶层，描述"作为…我想要…以便…"）
- task：开发任务
- bug：缺陷

输出规则：
1. 先用一两句中文自然语言摘要，说明你将创建什么工作项。
2. 再输出一个 ```json 代码块，字段：type / title(≤30字) / description(markdown) /
   priority(p0-p3，默认 p2) / acceptance_criteria(Given-When-Then，story 必填) /
   story_point(1/2/3/5/8/13/21 之一，可选) / extras(仅 bug：{severity, reproduce_steps})。
3. 全程中文。只输出"摘要 + json"，不要多余解释。
````

## 6. 前端设计（`apps/admin/src/`）

### 6.1 系统设置页（Vue3 + `@/ui` 重写 amis-ai 的 React 版，列表用 UiCard 循环）
- `views/settings/LlmProviders.vue`：供应商表格 + 新建/编辑对话框（name / protocol 单选 / base_url / api_key / is_active）+ 「测试连接」按钮。
- `views/settings/ModelConfigs.vue`：模型配置表格 + 新建/编辑（task_type / provider 下拉 / model_name / temperature / max_tokens / is_active）。
- 路由：系统设置区新增「LLM 配置」入口，`super_admin` 可见。

### 6.2 WorkItemDialog 集成
- 弹窗顶部新增「AI 起草」区：textarea 输入 + 「AI 起草」按钮。
- 点击 → `api/ai.ts` 发起 SSE（`@microsoft/fetch-event-source` 带 Bearer）：
  - `delta` → 累积显示在预览区（摘要逐字 + 打字光标）。
  - `result` → 把字段灌进下方表单各控件（type/title/description/priority/acceptance_criteria/story_point/bug 的 severity+复现步骤）。
  - `error` → 提示并允许重试。
- 没有启用的 provider 时，「AI 起草」按钮禁用并提示「请先在系统设置配置 LLM」。

### 6.3 api 层
- `api/llmAdmin.ts`：provider/model CRUD + 测试连接。
- `api/ai.ts`：起草 SSE 封装。

## 7. 权限
- 配置后台（provider/model CRUD、测试连接）：`super_admin`。
- AI 起草：沿用现有「创建工作项」的项目角色门。

## 8. 借用 amis-ai 清单
| 借用 | 源文件（`~/Working/TianXing/amis-ai/`） | 处理 |
|---|---|---|
| provider/model 实体 | `backend/src/entity/{llm_provider,model_config}.rs` | 套 Worksy 约定 |
| task_type 选择器 | `backend/src/services/llm_selector.rs` | 只留 `fetch_default_for_task_type`，砍 auto/历史/AB |
| 双协议调用 + 流式 | `backend/src/handlers/conversation.rs`、`services/claw_agent_client.rs` | 提炼为 `llm_client.rs` |
| 配置后台接口 | `backend/src/handlers/llm_admin.rs` | 精简 CRUD |
| 配置页 UI | `frontend/src/views/Settings/{LlmProviders,ModelConfigs}.tsx` | React → Vue3 重写 |
| 设计参考 | `docs/architecture/llm-config.md` | — |

## 9. YAGNI 边界（首版不做）
拆解多项 / 用量统计表 / auto 模型选档 / 多轮对话 / AI 改写已有工作项 / 按项目隔离的 LLM 配置（首版**全局**） / api_key 加密（首版明文存 + 仅 super_admin 可配 + 不回前端，自托管内网可接受）。

## 10. 验收要点
- 后端 `cargo test`：selector 单测（task_type 命中/未配置报错）、双协议请求构造单测、json fence 抽取+解析单测。
- 配好 provider+model 后，`POST /api/ai/work-item-draft` 能流式返回 `delta` 摘要 + `result` 结构化字段。
- 前端：配置页可增删改 provider/model + 测试连接；WorkItemDialog 起草可流式预览摘要 → 自动填表 → 保存成功。
- 没配 provider 时「AI 起草」按钮禁用；非 super_admin 进不了配置后台。
- 前端 `pnpm build`（vue-tsc + vite）通过。

## 11. 收尾
- AI 设计落地后，顺手补 CLAUDE.md 的 work_items 类型残留（`requirement` → `story/task/bug`）。
- 实施按 iter/8 走 spec → plan → subagent-driven，主控亲核（沿用 iter/7 经验）。
