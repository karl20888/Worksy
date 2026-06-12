# AI 需求拆解（Story→子任务）实施计划（iter/9）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 选一个 Story → AI 流式逐条拆成多个 Task/Bug 子任务清单 → 勾选微调 → 批量创建为该 Story 的子项。

**Architecture:** 复用 iter/8 的 LLM 基础设施（selector/llm_client 双协议流式/配置后台/api/ai SSE）。新增：`ai_breakdown` handler（JSONL 行缓冲逐条解析，发 item/done/error 事件）+ `work-items/batch` 批量创建端点（事务 lock 取号 + parent_id 层级校验）+ 前端 BreakdownDialog（流式清单+勾选+批量创建）。不新增表。

**Tech Stack:** Rust + Axum 0.7(SSE) + SeaORM + reqwest(stream) + PG；Vue 3 + `@/ui`(reka-ui+Tailwind) + `@microsoft/fetch-event-source`。

**设计依据:** `docs/superpowers/specs/2026-06-11-ai-work-item-breakdown-design.md`

**约定提醒（沿用 iter/7/8）:**
- entity：`id/org_id: i64` + 时间戳 + 软删；`crate::utils::time::now()`。
- 错误：`crate::error::ApiError`(`Forbidden`/`NotFound`/`BadRequest`/`Internal`)；SSE handler 返回 `Result<Sse<...>, ApiError>`。
- 权限：拆解(调 LLM)用 `ensure_member`(成员都能拆预览)；批量创建用 `ensure_role_in(&[ROLE_OWNER, ROLE_PM, ROLE_DEV])`（与 create_work_item 一致，能建 task/bug）。
- 取号：事务内 `lock_exclusive` 锁 project 行 + 连续取号（比 create_work_item 的无锁更稳，参照 `services/git_pull.rs` 的 lock_exclusive 用法）。
- 集成测试 `#[ignore]` + `#[serial]`，连库 fallback `postgres://worksy:worksy@127.0.0.1:5434/worksy`。
- 路由全在 `src/lib.rs` build_app。

---

## M1 后端：拆解链路

### Task 1: model_config 加 task_type + selector 加 select_for_breakdown

**Files:**
- Modify: `backend/src/entity/model_config.rs`
- Modify: `backend/src/services/llm_selector.rs`

- [x] **Step 1: model_config 加常量**

In `backend/src/entity/model_config.rs`，把 `TASK_WORK_ITEM_DRAFT` 那段改成：
```rust
pub const TASK_WORK_ITEM_DRAFT: &str = "work_item_draft";
pub const TASK_WORK_ITEM_BREAKDOWN: &str = "work_item_breakdown";
pub const ALL_TASK_TYPES: &[&str] = &[TASK_WORK_ITEM_DRAFT, TASK_WORK_ITEM_BREAKDOWN];
```
（`is_valid_task_type` 不变，自动覆盖新值。）

- [x] **Step 2: selector 加拆解入口 + 单测**

In `backend/src/services/llm_selector.rs`，在 `select_for_work_item_draft` 后追加：
```rust
/// 需求拆解入口：task_type=work_item_breakdown。
pub async fn select_for_breakdown(db: &DatabaseConnection) -> Result<LlmDecision, ApiError> {
    if let Some(d) = fetch_default(db, model_config::TASK_WORK_ITEM_BREAKDOWN).await? {
        return Ok(d);
    }
    Err(ApiError::BadRequest(
        "未配置可用的拆解 LLM：请在「系统设置 → 模型配置」给 task_type=work_item_breakdown 绑定一个启用的供应商和模型".into(),
    ))
}
```
并在 `#[cfg(test)] mod tests` 内追加（与现有 `picks_active_binding` 同款 seed 模式）：
```rust
    #[tokio::test]
    #[ignore]
    #[serial]
    async fn breakdown_picks_active_binding() {
        let db = db().await;
        model_config::Entity::delete_many()
            .filter(model_config::Column::TaskType.eq("work_item_breakdown"))
            .exec(&db).await.unwrap();
        let now = time::now();
        let p = llm_provider::ActiveModel {
            org_id: Set(1), name: Set(format!("bd-{}", uuid::Uuid::new_v4().simple())),
            base_url: Set("https://api.test/v1".into()), api_key: Set("sk-x".into()),
            protocol: Set("openai".into()), is_active: Set(true),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None), ..Default::default()
        }.insert(&db).await.unwrap();
        model_config::ActiveModel {
            org_id: Set(1), task_type: Set("work_item_breakdown".into()), provider_id: Set(p.id),
            model_name: Set("m1".into()), temperature: Set(0.7), max_tokens: Set(Some(2048)),
            is_active: Set(true), created_at: Set(now), updated_at: Set(now), deleted_at: Set(None), ..Default::default()
        }.insert(&db).await.unwrap();
        let d = select_for_breakdown(&db).await.unwrap();
        assert_eq!(d.provider_id, p.id);
    }
```

- [x] **Step 3: 跑测试**

Run: `cd backend && cargo test services::llm_selector -- --ignored` （docker PG 已起）
Expected: `breakdown_picks_active_binding` + 原有 selector 测试全 PASS

- [x] **Step 4: Commit**

```bash
git add backend/src/entity/model_config.rs backend/src/services/llm_selector.rs
git commit -m "feat(iter/9:ai): model_config 加 work_item_breakdown + selector::select_for_breakdown"
```

---

### Task 2: ai_breakdown handler（JSONL 流式逐条）

**Files:**
- Modify: `backend/src/handlers/ai.rs`（追加）

- [x] **Step 1: 追加 SubTaskDraft + prompt + 行解析 + handler + 单测**

Append to `backend/src/handlers/ai.rs`（注意：这段代码含 `"```"` 字面用于跳过 markdown 围栏行，下方整段是 Rust 代码）:
````rust
use crate::services::llm_selector::select_for_breakdown;

const SYSTEM_PROMPT_BREAKDOWN: &str = r#"你是 Worksy 的「需求拆解助手」。把一个用户故事(Story)拆成若干可执行的开发任务(task)或缺陷(bug)。
输入：Story 标题+描述（+可选拆解提示）。
输出规则：
1. 每行输出一个完整 JSON 对象(JSONL)，代表一个子任务。
2. 不要数组、不要 markdown 代码块、不要解释/编号，只有一行行 JSON。
3. 字段：type("task"|"bug") / title(≤30字) / description(markdown) / priority(p0-p3,默认p2) / story_point(1/2/3/5/8/13/21,可选)。
4. 拆成 3-8 条，粒度适中(每条独立可交付)。全程中文。"#;

#[derive(Deserialize)]
pub struct BreakdownRequest {
    pub story_id: i64,
    #[serde(default)]
    pub hint: Option<String>,
}

/// 一条拆解子任务（全字段容错，吸取 iter/8 教训）。
#[derive(Serialize, Deserialize)]
pub struct SubTaskDraft {
    #[serde(rename = "type")]
    pub item_type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub story_point: Option<serde_json::Value>,
}

/// 解析 JSONL 一行：空行/markdown 围栏行/坏 json 跳过；type 非 task/bug 归 task；空标题跳过。
fn parse_subtask_line(line: &str) -> Option<SubTaskDraft> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("```") {
        return None;
    }
    let mut d: SubTaskDraft = serde_json::from_str(line).ok()?;
    if d.title.trim().is_empty() {
        return None;
    }
    if d.item_type != "task" && d.item_type != "bug" {
        d.item_type = "task".to_string();
    }
    Some(d)
}

pub async fn work_item_breakdown(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<BreakdownRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    // 取 Story，确认存在、未删、是 story，并据其 project_id 做成员校验
    let story = crate::entity::work_item::Entity::find_by_id(body.story_id)
        .one(&state.db)
        .await?
        .filter(|w| w.deleted_at.is_none())
        .ok_or_else(|| ApiError::NotFound("Story 不存在".into()))?;
    if story.r#type != "story" {
        return Err(ApiError::BadRequest("只能拆解 Story 类型的工作项".into()));
    }
    crate::auth::project_role::ensure_member(&state.db, story.project_id, &user).await?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        let decision = match select_for_breakdown(&state.db).await {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(Ok(Event::default().event("error").data(e.to_string()))).await;
                return;
            }
        };

        let hint_line = body.hint.as_deref().filter(|s| !s.trim().is_empty())
            .map(|h| format!("\n拆解提示：{h}")).unwrap_or_default();
        let user_msg = format!(
            "Story：{}\n描述：{}{}",
            story.title,
            story.description.as_deref().unwrap_or(""),
            hint_line
        );

        let (tok_tx, mut tok_rx) = mpsc::channel::<String>(64);
        let http = reqwest::Client::new();
        let dec = decision.clone();
        let umsg = user_msg.clone();
        tokio::spawn(async move {
            let _ = llm_client::stream_chat(&http, &dec, SYSTEM_PROMPT_BREAKDOWN, &umsg, tok_tx).await;
        });

        // 行缓冲：每满一行 → 解析 → item 事件
        let mut buf = String::new();
        let mut count = 0u32;
        while let Some(tok) = tok_rx.recv().await {
            buf.push_str(&tok);
            while let Some(pos) = buf.find('\n') {
                let line: String = buf.drain(..=pos).collect();
                if let Some(item) = parse_subtask_line(&line) {
                    count += 1;
                    if let Ok(ev) = Event::default().event("item").json_data(&item) {
                        let _ = tx.send(Ok(ev)).await;
                    }
                }
            }
        }
        // 处理最后无换行结尾的残留行
        if let Some(item) = parse_subtask_line(&buf) {
            count += 1;
            if let Ok(ev) = Event::default().event("item").json_data(&item) {
                let _ = tx.send(Ok(ev)).await;
            }
        }

        let _ = tx.send(Ok(Event::default().event("done").data(count.to_string()))).await;
    });

    Ok(Sse::new(ReceiverStream::new(rx)))
}

#[cfg(test)]
mod breakdown_tests {
    use super::*;

    #[test]
    fn parse_line_ok_and_normalizes_type() {
        let d = parse_subtask_line(r#"{"type":"task","title":"后端接口","priority":"p1"}"#).unwrap();
        assert_eq!(d.item_type, "task");
        assert_eq!(d.title, "后端接口");
        // 非 task/bug 归 task
        let d2 = parse_subtask_line(r#"{"type":"story","title":"x"}"#).unwrap();
        assert_eq!(d2.item_type, "task");
        // bug 保留
        let d3 = parse_subtask_line(r#"{"type":"bug","title":"修复登录"}"#).unwrap();
        assert_eq!(d3.item_type, "bug");
    }

    #[test]
    fn parse_line_skips_junk() {
        assert!(parse_subtask_line("").is_none());
        assert!(parse_subtask_line("   ").is_none());
        assert!(parse_subtask_line("```json").is_none());
        assert!(parse_subtask_line("这是一段解释文字").is_none());
        assert!(parse_subtask_line(r#"{"type":"task","title":"  "}"#).is_none()); // 空标题
    }
}
````

- [x] **Step 2: 注册 handler（mod.rs 已含 `pub mod ai;`，无需改）+ 编译 + 单测**

Run: `cd backend && cargo test handlers::ai && cargo build`
Expected: `parse_line_ok_and_normalizes_type`、`parse_line_skips_junk` + iter/8 原有 ai 单测全 PASS；编译通过。
> 若 `story.r#type != "story"` 的字段访问或 `work_item` 导入报错，按 `entity::work_item` 实际路径调整（type 字段是 `r#type`）。

- [x] **Step 3: Commit**

```bash
git add backend/src/handlers/ai.rs
git commit -m "feat(iter/9:ai): ai_breakdown handler(JSONL 行缓冲逐条 item/done/error)+单测"
```

---

### Task 3: 批量创建端点（事务 lock 取号 + 层级校验）

**Files:**
- Modify: `backend/src/handlers/work_items.rs`（追加 service + handler + 集成测试）

- [x] **Step 1: 顶部 import 补 QuerySelect**

In `backend/src/handlers/work_items.rs` 的 `use sea_orm::{...}` 里加 `QuerySelect`（`lock_exclusive` 需要它；`TransactionTrait` 已在）。

- [x] **Step 2: 追加 BatchItem + service + handler**

Append to `backend/src/handlers/work_items.rs`:
```rust
#[derive(Deserialize, Clone)]
pub struct BatchItem {
    pub r#type: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub story_point: Option<i32>,
}

#[derive(Deserialize)]
pub struct BatchCreateRequest {
    pub parent_id: i64,
    pub items: Vec<BatchItem>,
}

/// 事务内把多条 task/bug 子项挂到父 Story 下：lock project 行连续取号 + 建项。
/// 调用方负责鉴权 + 已取/校验父为 Story。
pub async fn batch_create_children(
    db: &sea_orm::DatabaseConnection,
    parent: &work_item::Model,
    items: &[BatchItem],
    reporter_id: i64,
) -> ApiResult<Vec<work_item::Model>> {
    for it in items {
        if it.r#type != work_item::TYPE_TASK && it.r#type != work_item::TYPE_BUG {
            return Err(ApiError::BadRequest("子项类型只能是 task 或 bug".into()));
        }
        if !is_valid_parent_type(&it.r#type, Some(parent.r#type.as_str())) {
            return Err(ApiError::BadRequest(format!("{} 不能挂到 {} 下", it.r#type, parent.r#type)));
        }
        if it.title.trim().is_empty() {
            return Err(ApiError::BadRequest("子项标题不能为空".into()));
        }
        let pr = it.priority.clone().unwrap_or_else(|| "p2".to_string());
        if !is_valid_priority(&pr) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
        if let Some(sp) = it.story_point {
            if !work_item::is_valid_story_point(sp) {
                return Err(ApiError::BadRequest("故事点取值需为 1/2/3/5/8/13/21".into()));
            }
        }
    }

    let now = time::now();
    let txn = db.begin().await?;
    // lock project 行，避免并发取号撞 key（比 create_work_item 无锁更稳）
    let proj = project::Entity::find_by_id(parent.project_id)
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let base = proj.next_work_item_seq;
    let proj_key = proj.key.clone();
    let dod_init = build_dod_from_template(proj.dod_template.as_ref());

    let mut created = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let seq = base + i as i64;
        let am = work_item::ActiveModel {
            project_id: Set(parent.project_id),
            parent_id: Set(Some(parent.id)),
            key: Set(format!("{}-{}", proj_key, seq)),
            r#type: Set(it.r#type.clone()),
            title: Set(it.title.clone()),
            description: Set(it.description.clone()),
            status: Set(work_item::STATUS_BACKLOG.to_string()),
            priority: Set(it.priority.clone().unwrap_or_else(|| "p2".to_string())),
            reporter_id: Set(reporter_id),
            story_point: Set(it.story_point),
            dod_checklist: Set(dod_init.clone()),
            extras: Set(JsonValue::Object(Default::default())),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        created.push(am.insert(&txn).await?);
    }

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_work_item_seq = Set(base + items.len() as i64);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;
    txn.commit().await?;
    Ok(created)
}

pub async fn batch_create_work_items(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<BatchCreateRequest>,
) -> ApiResult<Json<Vec<work_item::Model>>> {
    if body.items.is_empty() {
        return Err(ApiError::BadRequest("items 不能为空".into()));
    }
    let parent = work_item::Entity::find_by_id(body.parent_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("父 Story"))?;
    if parent.r#type != work_item::TYPE_STORY {
        return Err(ApiError::BadRequest("只能批量挂到 Story 下".into()));
    }
    ensure_role_in(&state.db, parent.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_DEV]).await?;
    let created = batch_create_children(&state.db, &parent, &body.items, user.id).await?;
    Ok(Json(created))
}
```

- [x] **Step 3: 集成测试（连库，取号连续 + parent_id）**

Append to `backend/src/handlers/work_items.rs`（若文件已有 `#[cfg(test)] mod tests` 则并入，否则新增）:
```rust
#[cfg(test)]
mod batch_tests {
    use super::*;
    use sea_orm::{ActiveModelTrait, ActiveValue::Set, Database, DatabaseConnection};
    use serial_test::serial;

    async fn db() -> DatabaseConnection {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();
        db
    }

    #[tokio::test]
    #[ignore]
    #[serial]
    async fn batch_creates_children_with_consecutive_seq() {
        let db = db().await;
        let now = time::now();
        let uid: i64 = 1; // boss
        // seed project
        let proj = project::ActiveModel {
            org_id: Set(1),
            key: Set(format!("BD{}", &uuid::Uuid::new_v4().simple().to_string()[..4]).to_uppercase()),
            name: Set("批量拆解测试".into()),
            status: Set("active".into()),
            owner_id: Set(uid),
            next_work_item_seq: Set(1),
            next_test_case_seq: Set(1),
            next_drawing_seq: Set(1),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None),
            ..Default::default()
        }.insert(&db).await.unwrap();
        // seed 父 story
        let story = work_item::ActiveModel {
            project_id: Set(proj.id),
            key: Set(format!("{}-{}", proj.key, 0)),
            r#type: Set("story".into()),
            title: Set("作为用户我要登录".into()),
            status: Set("backlog".into()),
            priority: Set("p2".into()),
            reporter_id: Set(uid),
            extras: Set(serde_json::json!({})),
            created_at: Set(now), updated_at: Set(now), deleted_at: Set(None),
            ..Default::default()
        }.insert(&db).await.unwrap();

        let items = vec![
            BatchItem { r#type: "task".into(), title: "后端登录接口".into(), description: None, priority: Some("p1".into()), story_point: Some(3) },
            BatchItem { r#type: "bug".into(), title: "修复验证码过期".into(), description: None, priority: None, story_point: None },
        ];
        let created = batch_create_children(&db, &story, &items, uid).await.unwrap();
        assert_eq!(created.len(), 2);
        // 都挂在 story 下
        assert!(created.iter().all(|w| w.parent_id == Some(story.id)));
        // key 连续(seq 自父 story 创建后的 next 起算)
        let seqs: Vec<i64> = created.iter()
            .map(|w| w.key.rsplit('-').next().unwrap().parse().unwrap())
            .collect();
        assert_eq!(seqs[1] - seqs[0], 1, "取号应连续");
        assert_eq!(created[0].r#type, "task");
        assert_eq!(created[1].r#type, "bug");
        // project.next_work_item_seq 应推进 2
        let p2 = project::Entity::find_by_id(proj.id).one(&db).await.unwrap().unwrap();
        assert_eq!(p2.next_work_item_seq, story_seq_base(&proj) + 2);
    }

    // 父 story 已占用了 proj 初始 seq=1，故子项从 next（story 插入未走取号逻辑，这里父 seq 固定为 0 占位）
    fn story_seq_base(_p: &project::Model) -> i64 { 1 }
}
```
> 注：父 story 用固定 key `{proj.key}-0` 占位（测试 seed 不走取号），子项从 proj 的 `next_work_item_seq`(初始 1) 起连续。`status="active"` 若与 projects 约束不符按实际调整。

- [x] **Step 4: 编译 + 集成测试**

Run: `cd backend && cargo build && cargo test handlers::work_items::batch_tests -- --ignored`
Expected: 编译通过；`batch_creates_children_with_consecutive_seq` PASS（2 子项、parent_id 对、取号连续）。

- [x] **Step 5: Commit**

```bash
git add backend/src/handlers/work_items.rs
git commit -m "feat(iter/9:ai): work-items batch 批量建子项(事务 lock 取号+层级校验)+集成测试"
```

---

### Task 4: 挂载拆解 + 批量路由

**Files:**
- Modify: `backend/src/lib.rs`

- [x] **Step 1: build_app 追加两条路由**

In `backend/src/lib.rs` 的 `api` Router 链上追加（紧邻 iter/8 的 `/ai/work-item-draft`）：
```rust
        .route("/ai/work-item-breakdown", post(handlers::ai::work_item_breakdown))
        .route("/work-items/batch", post(handlers::work_items::batch_create_work_items))
```

- [x] **Step 2: 编译**

Run: `cd backend && cargo build`
Expected: 编译通过

- [x] **Step 3: Commit**

```bash
git add backend/src/lib.rs
git commit -m "feat(iter/9:ai): 挂载 /ai/work-item-breakdown 与 /work-items/batch 路由"
```

> **M1 后端拆解链路完成** —— selector→breakdown JSONL 流式 + batch 批量建子项就绪。下一步 M2 前端。

---

## M2 前端：拆解面板

### Task 5: api 层（streamBreakdown + batchCreate）

**Files:**
- Modify: `apps/admin/src/api/ai.ts`、`apps/admin/src/api/workItems.ts`

- [x] **Step 1: api/ai.ts 加 streamBreakdown**

Append to `apps/admin/src/api/ai.ts`:
```ts
export interface SubTaskDraft {
  type: string
  title: string
  description?: string
  priority?: string
  story_point?: number | string
}
export interface BreakdownHandlers {
  onItem: (item: SubTaskDraft) => void
  onDone: (count: number) => void
  onError: (message: string) => void
}

export async function streamBreakdown(
  payload: { story_id: number; hint?: string },
  handlers: BreakdownHandlers,
  signal?: AbortSignal,
): Promise<void> {
  const auth = useAuthStore()
  await fetchEventSource('/api/ai/work-item-breakdown', {
    method: 'POST',
    headers: { 'content-type': 'application/json', authorization: `Bearer ${auth.token}` },
    body: JSON.stringify(payload),
    signal,
    openWhenHidden: true,
    onmessage(msg) {
      if (msg.event === 'item') {
        try { handlers.onItem(JSON.parse(msg.data) as SubTaskDraft) } catch { /* 跳过坏行 */ }
      } else if (msg.event === 'done') {
        handlers.onDone(Number(msg.data) || 0)
      } else if (msg.event === 'error') {
        handlers.onError(msg.data)
      }
    },
    onerror(err) { handlers.onError(String(err)); throw err },
  })
}
```

- [x] **Step 2: api/workItems.ts 加 batchCreate**

Append to `apps/admin/src/api/workItems.ts`（`WorkItem` 类型该文件已有；若导出名不同按实际）:
```ts
export interface BatchItemInput {
  type: 'task' | 'bug'
  title: string
  description?: string | null
  priority?: string | null
  story_point?: number | null
}
export async function batchCreateWorkItems(parent_id: number, items: BatchItemInput[]): Promise<WorkItem[]> {
  const { data } = await client.post<WorkItem[]>('/work-items/batch', { parent_id, items })
  return data
}
```

- [x] **Step 3: 类型检查 + Commit**

Run: `cd apps/admin && pnpm type-check`
Expected: 通过
```bash
git add apps/admin/src/api/ai.ts apps/admin/src/api/workItems.ts
git commit -m "feat(iter/9:ai): 前端 api streamBreakdown(SSE) + batchCreateWorkItems"
```

---

### Task 6: BreakdownDialog.vue（流式清单 + 勾选 + 批量创建）

**Files:**
- Create: `apps/admin/src/views/project/BreakdownDialog.vue`

- [x] **Step 1: 写拆解面板**

Create `apps/admin/src/views/project/BreakdownDialog.vue`:
```vue
<script setup lang="ts">
import { ref } from 'vue'
import { Sparkles, Trash2 } from 'lucide-vue-next'
import { UiDialog, UiButton, UiInput, UiSelect, UiTextarea, toast, type SelectOption } from '@/ui'
import { streamBreakdown, type SubTaskDraft } from '@/api/ai'
import { batchCreateWorkItems, type BatchItemInput } from '@/api/workItems'

const props = defineProps<{ open: boolean; storyId: number; storyTitle: string }>()
const emit = defineEmits<{ (e: 'update:open', v: boolean): void; (e: 'created'): void }>()

interface Row { checked: boolean; type: 'task' | 'bug'; title: string; description?: string; priority?: string; story_point?: number | null }

const hint = ref('')
const loading = ref(false)
const creating = ref(false)
const rows = ref<Row[]>([])

const TYPE_OPTIONS: SelectOption[] = [
  { label: 'Task', value: 'task' },
  { label: 'Bug', value: 'bug' },
]

function toNum(v: unknown): number | null {
  const n = Number(v)
  return [1, 2, 3, 5, 8, 13, 21].includes(n) ? n : null
}

async function onBreakdown() {
  loading.value = true
  rows.value = []
  try {
    await streamBreakdown(
      { story_id: props.storyId, hint: hint.value.trim() || undefined },
      {
        onItem: (it: SubTaskDraft) => {
          rows.value.push({
            checked: true,
            type: it.type === 'bug' ? 'bug' : 'task',
            title: it.title ?? '',
            description: it.description,
            priority: it.priority,
            story_point: toNum(it.story_point),
          })
        },
        onDone: () => { loading.value = false },
        onError: (m) => { loading.value = false; toast.error(`拆解失败：${m}`) },
      },
    )
  } finally {
    loading.value = false
  }
}

async function onCreate() {
  const picked = rows.value.filter((r) => r.checked && r.title.trim())
  if (picked.length === 0) { toast.warning('请至少勾选一条'); return }
  const items: BatchItemInput[] = picked.map((r) => ({
    type: r.type, title: r.title.trim(), description: r.description ?? null,
    priority: r.priority ?? null, story_point: r.story_point ?? null,
  }))
  creating.value = true
  try {
    await batchCreateWorkItems(props.storyId, items)
    toast.success(`已创建 ${items.length} 个子任务`)
    emit('created')
    emit('update:open', false)
  } finally {
    creating.value = false
  }
}
</script>

<template>
  <UiDialog :open="open" title="AI 拆解子任务" @update:open="(v: boolean) => emit('update:open', v)">
    <div class="space-y-3">
      <div class="text-sm text-[var(--color-text-faint)]">拆解：{{ storyTitle }}</div>
      <UiTextarea v-model="hint" :rows="2" placeholder="可选：拆解提示，如「按前后端拆」「细化到接口级」" />
      <UiButton variant="primary" :loading="loading" @click="onBreakdown">
        <Sparkles :size="14" /> 开始拆解
      </UiButton>

      <div v-if="rows.length" class="space-y-2 max-h-[50vh] overflow-auto">
        <div v-for="(r, i) in rows" :key="i" class="flex items-start gap-2 rounded-md border border-[var(--color-border)] p-2">
          <input type="checkbox" v-model="r.checked" class="mt-2" />
          <div class="flex-1 space-y-1">
            <div class="flex items-center gap-2">
              <UiSelect v-model="r.type" :options="TYPE_OPTIONS" class="w-24" />
              <UiInput v-model="r.title" placeholder="子任务标题" class="flex-1" />
              <span class="text-xs text-[var(--color-text-faint)]">{{ r.priority ?? 'p2' }}{{ r.story_point ? ` · ${r.story_point}pt` : '' }}</span>
            </div>
            <div v-if="r.description" class="text-xs text-[var(--color-text-faint)] line-clamp-2">{{ r.description }}</div>
          </div>
          <button class="text-[var(--color-text-faint)] hover:text-[var(--color-danger,#dc2626)] mt-1" @click="rows.splice(i, 1)">
            <Trash2 :size="14" />
          </button>
        </div>
      </div>
      <div v-else-if="!loading" class="text-sm text-[var(--color-text-faint)]">点「开始拆解」让 AI 生成子任务清单。</div>

      <div class="flex justify-end gap-2 pt-2">
        <UiButton variant="secondary" @click="emit('update:open', false)">取消</UiButton>
        <UiButton variant="primary" :loading="creating" :disabled="rows.length === 0" @click="onCreate">
          批量创建 {{ rows.filter((r) => r.checked).length }} 条
        </UiButton>
      </div>
    </div>
  </UiDialog>
</template>
```

- [x] **Step 2: 类型检查 + Commit**

Run: `cd apps/admin && pnpm type-check`
Expected: 通过（UiSelect/UiDialog/UiTextarea props 对齐 @/ui，参照 iter/8 配置页）
```bash
git add apps/admin/src/views/project/BreakdownDialog.vue
git commit -m "feat(iter/9:ai): BreakdownDialog 拆解面板(流式清单+勾选+批量创建)"
```

---

### Task 7: WorkItemDialog 入口 + ModelConfigs task_type 选项

**Files:**
- Modify: `apps/admin/src/components/WorkItemDialog.vue`、`apps/admin/src/views/settings/ModelConfigs.vue`

- [x] **Step 1: ModelConfigs 加 task_type 选项**

In `apps/admin/src/views/settings/ModelConfigs.vue`，把 `TASK_TYPE_OPTIONS`(约 line 21) 改为：
```ts
const TASK_TYPE_OPTIONS: SelectOption[] = [
  { label: '工作项起草 (work_item_draft)', value: 'work_item_draft' },
  { label: '需求拆解 (work_item_breakdown)', value: 'work_item_breakdown' },
]
```

- [x] **Step 2: WorkItemDialog 编辑 Story 时加「AI 拆解」入口**

In `apps/admin/src/components/WorkItemDialog.vue`：
- import 加 `import BreakdownDialog from '@/views/project/BreakdownDialog.vue'`、lucide `Sparkles`（若已引入则复用）。
- script 加 `const breakdownOpen = ref(false)`。
- template 在「附件」区或表单底部附近，加仅「编辑模式 + type=story」显示的入口（`props.editingId` 存在且 `form.type==='story'`）：
```html
<div v-if="isEdit && form.type === 'story'" class="mt-3">
  <UiButton size="sm" variant="outline" @click="breakdownOpen = true">
    <Sparkles :size="14" /> AI 拆解子任务
  </UiButton>
</div>
<BreakdownDialog
  v-if="props.editingId"
  v-model:open="breakdownOpen"
  :story-id="props.editingId"
  :story-title="form.title"
  @created="() => { breakdownOpen = false; emit('saved', loadedWi as WorkItem) }"
/>
```
> `@created` 后触发刷新（emit saved 或父组件重新加载子项列表）；具体刷新方式对齐 WorkItemDialog 现有 saved 处理。

- [x] **Step 3: 类型检查 + Commit**

Run: `cd apps/admin && pnpm type-check`
Expected: 通过
```bash
git add apps/admin/src/components/WorkItemDialog.vue apps/admin/src/views/settings/ModelConfigs.vue
git commit -m "feat(iter/9:ai): WorkItemDialog 编辑 Story 入口 + ModelConfigs 加拆解 task_type"
```

> **M2 前端完成** —— 拆解面板可用。下一步 M3 收尾。

---

## M3 收尾：整体回归 + 端到端验收

### Task 8: 整体回归 + 端到端真拆验收

**Files:** 无（验证）

- [x] **Step 1: 后端全量测试**

Run: `docker compose up -d && cd backend && cargo test -- --include-ignored`
Expected: 全 PASS——含 `breakdown_picks_active_binding`、`batch_creates_children_with_consecutive_seq`、ai 单测、iter/7/8 既有测试（连库测试均 `#[serial]`，不会并发撞库）。

- [x] **Step 2: 前端构建**

Run: `cd apps/admin && pnpm type-check && pnpm build`
Expected: vue-tsc + vite build 通过。

- [x] **Step 3: 端到端真拆验收（吸取 iter/8 教训，不可省）**

- super_admin 在「系统设置 → 模型配置」给 `task_type=work_item_breakdown` 绑一个模型（可复用 iter/8 配的 vencho qwen3-instruct provider，新增一条 model_config 绑 breakdown）。
- 起后端，进项目找/建一个有描述的 Story，编辑它 → 点「🪄 AI 拆解子任务」→ 看清单逐条流式冒出 → 勾选 → 「批量创建」→ Story 下出现新 task/bug 子项。
- 或 curl：登录拿 token → `POST /api/ai/work-item-breakdown {story_id,hint}` 看 `item`/`done` 流 → `POST /api/work-items/batch {parent_id,items}` 建子项（断言 parent_id/key 连续）。

- [x] **Step 4: clippy/fmt 收尾（如有改动）**

Run: `cd backend && cargo clippy --all-targets 2>&1 | tail -3 && cargo fmt`
有 lint/fmt 修正则：`git add -A && git commit -m "chore(iter/9:ai): clippy/fmt 收尾 + 整体回归绿"`

> **iter/9 完成** —— AI 需求拆解全链路打通（Story→JSONL 流式拆→勾选→batch 建子项）。按 git flow ff 回 dev，可择机封 v0.6.0。

---

## 实施备注（给执行者）

- **环境**：docker PG 5434(worksy/worksy) · 后端 `PORT` 由 .env(18090)，验收若 18090 被占用 `PORT=18091 cargo run` 换端口 · 登录字段 `account`(boss/boss123，boss 是 super_admin，`ensure_member`/`ensure_role_in` 对 super_admin 放行)。
- **主控亲核**：沿用 iter/7/8——subagent 汇报常抽风，每 Task 完成后主控 `git diff` 对照本计划 + 亲跑 `cargo test`/`pnpm type-check`，绿了再标完成。
- **未决依赖以现有代码为准**：`WorkItem` 前端类型导出名（`api/workItems.ts`）、WorkItemDialog 的 `loadedWi`/`emit('saved')` 刷新方式、project `status` 字段合法值——按实际代码对齐。
- **复用 iter/8**：`llm_client.stream_chat` / `select_for_breakdown`(复用 `fetch_default`) / `api/ai.ts` fetchEventSource 模式 / 配置后台 / `@/ui` 组件用法（参照 LlmProviders/ModelConfigs/WorkItemDialog）。
- **不碰**：版本号文件（停 0.1.0，以 git tag 为准）。
