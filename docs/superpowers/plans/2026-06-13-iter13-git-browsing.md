# iter/13 代码托管「门面与浏览」实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 Worksy 代码托管的"门面与浏览"层做厚——README 渲染 / clone 地址 / 身份映射 / tag 列表 / 按 ref 浏览 / blame / 文件历史 / 文件查找 / 行锚点。

**Architecture:** 后端在 `repo_browse`（纯 git2，无 DB）加只读浏览函数 + 新建 `git_identity`（DB 查询，email/id→user 批量解析）；handler 层组合两者并 enrich DTO（只增字段、向后兼容）。前端复用既有组件（RichViewer 渲染 markdown、highlight.js、UiAvatar、navigator.clipboard 模式），升级 BlobViewer/RepoFileBrowser/RefSwitcher。

**Tech Stack:** Rust + Axum + SeaORM + git2；Vue3 + @/ui + highlight.js + TipTap(RichViewer)。

**已亲核的关键事实（写代码依据）：**
- `repo_browse` 函数签名 `(disk_path: &str, r#ref: &str, ...)`，ref 解析用 `repo.revparse_single(r#ref)?.peel_to_commit()` → **已支持分支/tag/裸 sha**，所以"按 tag/commit 浏览"后端无需改解析。
- 常量：`MAX_BLOB_BYTES = 5*1024*1024`、`PER_PAGE = 30`（repo_browse.rs:10-15）。
- `CommitSummary { sha, short_sha, message, summary, author_name, author_email, committed_at, parent_count }`（含 email，供身份映射）；`CommitDetail` 同样有 author_email。
- handler 读权限辅助：`load_repo_for_read(state, repo_id, user) -> ApiResult<(disk_path, default_branch)>`（内部 `ensure_member`）（repos.rs:284-297）。
- `RefQuery { r#ref: Option<String>, page: Option<usize>, path: Option<String>, raw: Option<u8> }`（repos.rs:276-282）。
- `user::Model`：`id:i64 / username / email / display_name / avatar_url: Option<String> / deleted_at: Option<...>`。
- PR DTO（pulls.rs）：`PrListItem` / `ReviewSummaryItem{reviewer_id,state,created_at}` / `PrCommentView{id,author_id,file_path,line_number,commit_sha,body,created_at}` / `PrDetail{...author_id, reviews:Vec<ReviewSummaryItem>, overview_comments:Vec<PrCommentView>}` —— **全是 id，无 user 信息**。
- 前端 markdown 只读渲染：`components/rich/RichViewer.vue`，用法 `<RichViewer :model-value="content" />`，TipTap `Markdown.configure({ html: false })` 已防 XSS。
- 前端 blob 查看：`BlobViewer.vue` 用 highlight.js，**当前无行号**（`<pre><code v-html="highlighted">`）。
- 前端 ref 切换：`BranchSwitcher.vue`（仅 UiSelect 分支名）→ 升级 RefSwitcher。
- 剪贴板模式：`navigator.clipboard?.writeText` + textarea fallback（WorkItemDialog.vue:625-641）。
- PR "用户#id" 三处：PrDetail.vue:275-279(reviews)、:291(概览评论)、:392(行内评论)。
- 验证：后端 `cargo test --lib`（勿跑会连库的集成测试）；前端 `pnpm type-check && pnpm lint && pnpm build`。

---

## Task 1: 身份映射服务 git_identity（后端）

**Files:**
- Create: `backend/src/services/git_identity.rs`
- Modify: `backend/src/services/mod.rs`

- [ ] **Step 1: 写失败测试**（纯函数 `pick_email_key` 大小写归一）

在 `git_identity.rs` 末尾的 `#[cfg(test)]` 写：

```rust
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn email_key_is_lowercased_trimmed() {
        assert_eq!(email_key("  Bob@Example.COM "), "bob@example.com");
        assert_eq!(email_key("a@b.c"), "a@b.c");
    }
}
```

- [ ] **Step 2: 跑测试确认失败**

Run: `cd backend && cargo test --lib git_identity`
Expected: 编译失败（模块/函数未定义）。

- [ ] **Step 3: 实现 git_identity.rs**

```rust
//! Git 身份映射：把 commit 的 git author email、PR 的 user_id 批量解析成 Worksy 用户。
//! 纯查询，无写入。匹配不上返回 None，由调用方回退到 git 原始名。

use std::collections::HashMap;

use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde::Serialize;

use crate::entity::user;

/// 解析后的精简用户视图，挂进各响应 DTO。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResolvedUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

impl From<user::Model> for ResolvedUser {
    fn from(m: user::Model) -> Self {
        ResolvedUser {
            id: m.id,
            username: m.username,
            display_name: m.display_name,
            avatar_url: m.avatar_url,
        }
    }
}

/// email 归一键：去空格 + 转小写（git 提交邮箱大小写不敏感匹配）。
pub fn email_key(raw: &str) -> String {
    raw.trim().to_lowercase()
}

/// 批量按 email 解析（未软删用户）。返回 key=归一邮箱 的映射。
pub async fn resolve_by_emails(
    db: &DatabaseConnection,
    emails: &[String],
) -> Result<HashMap<String, ResolvedUser>, sea_orm::DbErr> {
    let mut keys: Vec<String> = emails.iter().map(|e| email_key(e)).collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    // users.email 存的是注册时原值；用 lower(email) 比对需 DB 函数，这里简化为拉候选再内存归一。
    // 候选集：email 原值 IN (任意大小写不可行) → 退而取全部未软删用户在内存匹配（用户量小，可接受）。
    let rows = user::Entity::find()
        .filter(user::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    let mut out = HashMap::new();
    for r in rows {
        let k = email_key(&r.email);
        if keys.binary_search(&k).is_ok() {
            out.insert(k, ResolvedUser::from(r));
        }
    }
    Ok(out)
}

/// 批量按 user_id 解析（含已软删/禁用——PR 历史里的人即便离职也要显示名字）。
pub async fn resolve_by_ids(
    db: &DatabaseConnection,
    ids: &[i64],
) -> Result<HashMap<i64, ResolvedUser>, sea_orm::DbErr> {
    let mut ids: Vec<i64> = ids.to_vec();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = user::Entity::find()
        .filter(user::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(rows.into_iter().map(|r| (r.id, ResolvedUser::from(r))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn email_key_is_lowercased_trimmed() {
        assert_eq!(email_key("  Bob@Example.COM "), "bob@example.com");
        assert_eq!(email_key("a@b.c"), "a@b.c");
    }
}
```

> 注：`resolve_by_emails` 拉全表在内存匹配是因 SeaORM 跨库 `lower()` 不便；Worksy 用户量小（单租户内网），可接受。若日后用户量大，改 raw SQL `WHERE lower(email) = ANY($1)`。

- [ ] **Step 4: mod.rs 注册**

在 `backend/src/services/mod.rs` 按字母序加 `pub mod git_identity;`。

- [ ] **Step 5: 跑测试 + check**

Run: `cd backend && cargo test --lib git_identity && cargo check`
Expected: 测试 PASS，check 退出码 0、无新 warning。

- [ ] **Step 6: 提交**

```bash
git add backend/src/services/git_identity.rs backend/src/services/mod.rs
git commit -m "feat(iter/13): git_identity 身份映射服务——email/id 批量解析成 Worksy 用户(ResolvedUser),匹配不上回退git原名;纯查询无写入"
```

---

## Task 2: commit 列表/详情 enrich author_user（后端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（CommitSummary/CommitDetail 加字段）
- Modify: `backend/src/handlers/repos.rs`（list_commits/get_commit enrich）

- [ ] **Step 1: repo_browse 结构体加 author_user 字段**

`CommitSummary`（repo_browse.rs:39-49）加字段，构造处填 None：

```rust
#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct CommitSummary {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub summary: String,
    pub author_name: String,
    pub author_email: String,
    pub committed_at: String,
    pub parent_count: usize,
    #[serde(skip_deserializing)]
    #[serde(default)]
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
}
```

`CommitDetail`（repo_browse.rs:192-203）同样加 `pub author_user: Option<...>` 字段（带同样 serde 属性）。

构造 `CommitSummary { ... }` 的所有位置（repo_browse 内 build commit summary 处）补 `author_user: None,`；构造 `CommitDetail { ... }` 处补 `author_user: None,`。

- [ ] **Step 2: cargo check 定位所有构造点**

Run: `cd backend && cargo check 2>&1 | grep -A2 "missing field"`
Expected: 列出所有缺 `author_user` 的构造位置；逐个补 `author_user: None,` 直到 check 通过。

- [ ] **Step 3: handler enrich——list_commits**

`handlers/repos.rs` 的 `list_commits`（:324-339）在拿到 `CommitPage` 后、`Json()` 前插入 enrich：

```rust
pub async fn list_commits(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitPage>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let page = q.page.unwrap_or(1);
    let mut result = tokio::task::spawn_blocking(move || {
        repo_browse::list_commits(&disk_path, &r#ref, page)
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;

    // enrich：批量解析 author_email → 用户
    let emails: Vec<String> = result.commits.iter().map(|c| c.author_email.clone()).collect();
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for c in result.commits.iter_mut() {
        c.author_user = map
            .get(&crate::services::git_identity::email_key(&c.author_email))
            .cloned();
    }
    Ok(Json(result))
}
```

> 注：以现有 `list_commits` 实际写法为准（spawn_blocking 包裹与否、错误映射风格照抄文件现状）；关键是"拿到结果后 enrich commits 再返回"。

- [ ] **Step 4: handler enrich——get_commit**

`get_commit`（:341-352）拿到 `CommitDetail` 后填 author_user：

```rust
    let map = crate::services::git_identity::resolve_by_emails(
        &state.db,
        &[detail.author_email.clone()],
    ).await?;
    detail.author_user = map
        .get(&crate::services::git_identity::email_key(&detail.author_email))
        .cloned();
    Ok(Json(detail))
```

（把 `detail` 改成 `let mut detail = ...`。）

- [ ] **Step 5: check + test**

Run: `cd backend && cargo check && cargo test --lib`
Expected: 退出码 0，现有测试全绿。

- [ ] **Step 6: 提交**

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs
git commit -m "feat(iter/13): commit 列表/详情 enrich author_user——按 git 邮箱解析提交人为 Worksy 用户(向后兼容只增字段)"
```

---

## Task 3: PR review/comment/detail enrich user（后端）

**Files:**
- Modify: `backend/src/handlers/pulls.rs`

- [ ] **Step 1: DTO 加 user 字段**

`ReviewSummaryItem`（:134-138）→ 加 `pub reviewer_user: Option<crate::services::git_identity::ResolvedUser>,`
`PrCommentView`（:141-149）→ 加 `pub author_user: Option<crate::services::git_identity::ResolvedUser>,`
`PrDetail`（:166-186）→ 加 `pub author_user: Option<crate::services::git_identity::ResolvedUser>,`（PR 作者本人）

- [ ] **Step 2: cargo check 定位构造点**

Run: `cd backend && cargo check 2>&1 | grep -A2 "missing field"`
Expected: 列出 ReviewSummaryItem/PrCommentView/PrDetail 的构造点。

- [ ] **Step 3: 构造处 enrich**

在构造 `PrDetail` 的 handler（`get_pull`）里，拿齐 reviews+comments 后批量解析 id：

```rust
    // 收集所有涉及的 user_id：PR 作者 + 各 reviewer + 各 comment author
    let mut ids: Vec<i64> = vec![pr.author_id];
    ids.extend(review_items.iter().map(|r| r.reviewer_id));
    ids.extend(overview_items.iter().map(|c| c.author_id));
    let umap = crate::services::git_identity::resolve_by_ids(&state.db, &ids).await?;

    // 填充（构造时直接取）：
    // PrDetail.author_user = umap.get(&pr.author_id).cloned()
    // 每个 ReviewSummaryItem.reviewer_user = umap.get(&reviewer_id).cloned()
    // 每个 PrCommentView.author_user = umap.get(&author_id).cloned()
```

把 ReviewSummaryItem / PrCommentView 的构造点改为在 `umap` 就绪后填 `reviewer_user` / `author_user`（构造顺序：先建 umap，或建完 items 后遍历回填）。`list_comments` handler 同理 enrich 行内/概览评论。

> 实施细节以 pulls.rs 现有构造流程为准：若 review_items/overview_items 在 umap 之前已构造，则改成构造后 `for` 回填 `reviewer_user`/`author_user`。

- [ ] **Step 4: list_comments handler enrich**

`list_comments`（返回 `Vec<PrCommentView>`）：构造后收集 author_id → `resolve_by_ids` → 回填每条 `author_user`。

- [ ] **Step 5: check + test**

Run: `cd backend && cargo check && cargo test --lib`
Expected: 退出码 0，全绿。

- [ ] **Step 6: 提交**

```bash
git add backend/src/handlers/pulls.rs
git commit -m "feat(iter/13): PR detail/review/comment enrich user——reviewer_user/author_user 解析,前端不再显示'用户#id'(只增字段)"
```

---

## Task 4: 前端身份映射展示

**Files:**
- Modify: `apps/admin/src/api/repos.ts`（CommitItem/CommitDetail 加 author_user 类型）
- Modify: `apps/admin/src/api/pulls.ts`（DTO 加 ResolvedUser 类型）
- Modify: `apps/admin/src/views/project/PrDetail.vue`（三处 用户#id）
- Modify: `apps/admin/src/views/project/CommitList.vue`、`CommitDetail.vue`

- [ ] **Step 1: api 类型补 ResolvedUser**

`api/repos.ts`：加并在 CommitItem/CommitDetail 接口里加 `author_user: ResolvedUser | null`：

```ts
export interface ResolvedUser {
  id: number
  username: string
  display_name: string
  avatar_url: string | null
}
```

`api/pulls.ts`：加同样 `ResolvedUser`（或从 repos 导入），在 `ReviewSummaryItem` 加 `reviewer_user: ResolvedUser | null`、`PrComment` 加 `author_user: ResolvedUser | null`、`PrDetail` 加 `author_user: ResolvedUser | null`。

- [ ] **Step 2: 加共享展示助手（可选）**

在各组件用内联三元即可，无需新组件：显示名取 `x.author_user?.display_name ?? x.author_name`（commit）或 `x.author_user?.display_name ?? ('用户#' + x.reviewer_id)`（PR）。

- [ ] **Step 3: PrDetail.vue 改三处**

reviews（:275-279）：

```vue
<li v-for="r in pull.reviews" :key="r.reviewer_id" class="text-sm flex items-center gap-2">
  <Check v-if="r.state === 'approved'" class="w-4 h-4 text-green-600" />
  <UiAvatar :name="r.reviewer_user?.display_name ?? ('用户' + r.reviewer_id)" :src="r.reviewer_user?.avatar_url" :size="18" />
  <span :class="r.state === 'changes_requested' ? 'text-amber-600' : 'text-gray-600'">
    {{ r.reviewer_user?.display_name ?? ('用户#' + r.reviewer_id) }}：{{ r.state }}
  </span>
</li>
```

概览评论（:291）：

```vue
<div class="text-xs text-gray-400 flex items-center gap-1">
  <UiAvatar :name="c.author_user?.display_name ?? ('用户' + c.author_id)" :src="c.author_user?.avatar_url" :size="16" />
  {{ c.author_user?.display_name ?? ('用户#' + c.author_id) }} · {{ c.created_at }}
</div>
```

行内评论（:392）：

```vue
<span class="text-gray-400">L{{ c.line_number }} {{ c.author_user?.display_name ?? ('用户#' + c.author_id) }}：</span>{{ c.body }}
```

在 `<script setup>` 顶部 import：`import { UiAvatar } from '@/ui'`（若未引入）。

- [ ] **Step 4: CommitList.vue / CommitDetail.vue 改作者展示**

把显示 `author_name` 处改为 `c.author_user?.display_name ?? c.author_name`，并在前面加 `<UiAvatar :name="c.author_user?.display_name ?? c.author_name" :src="c.author_user?.avatar_url ?? null" :size="18" />`（import UiAvatar）。

- [ ] **Step 5: 验证**

Run: `cd apps/admin && pnpm type-check`
Expected: 退出码 0。

- [ ] **Step 6: 提交**

```bash
git add apps/admin/src/api/repos.ts apps/admin/src/api/pulls.ts apps/admin/src/views/project/PrDetail.vue apps/admin/src/views/project/CommitList.vue apps/admin/src/views/project/CommitDetail.vue
git commit -m "feat(iter/13): 前端身份映射展示——PR评审/评论/作者+commit作者显示真人头像姓名,回退git原名/用户#id"
```

---

## Task 5: README 渲染（后端 + 前端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（get_readme）
- Modify: `backend/src/handlers/repos.rs`（readme handler）
- Modify: `backend/src/lib.rs`（路由）
- Modify: `apps/admin/src/api/repos.ts`（getReadme）
- Modify: `apps/admin/src/views/project/RepoDetail.vue`（渲染区）

- [ ] **Step 1: repo_browse 加 get_readme + 测试**

```rust
/// 根目录 README（大小写不敏感，优先 .md/.markdown）。无则 None。
pub fn get_readme(disk_path: &str, r#ref: &str) -> Result<Option<(String, String)>, git2::Error> {
    let repo = git2::Repository::open_bare(disk_path)?;
    let obj = match repo.revparse_single(r#ref) {
        Ok(o) => o,
        Err(_) => return Ok(None), // 空仓/ref 不存在
    };
    let commit = obj.peel_to_commit()?;
    let tree = commit.tree()?;
    // 收集根目录文件名，挑 readme 候选
    let mut candidate: Option<(String, git2::Oid)> = None;
    for entry in tree.iter() {
        let name = match entry.name() { Some(n) => n.to_string(), None => continue };
        let lower = name.to_lowercase();
        let is_readme = lower == "readme"
            || lower == "readme.md"
            || lower == "readme.markdown"
            || lower == "readme.txt";
        if is_readme && entry.kind() == Some(git2::ObjectType::Blob) {
            // 优先 .md
            let better = candidate.as_ref().map(|(n, _)| !n.to_lowercase().ends_with(".md")).unwrap_or(true);
            if better {
                candidate = Some((name, entry.id()));
            }
        }
    }
    let (path, oid) = match candidate { Some(c) => c, None => return Ok(None) };
    let blob = repo.find_blob(oid)?;
    if blob.is_binary() {
        return Ok(None);
    }
    let content = String::from_utf8_lossy(blob.content()).to_string();
    Ok(Some((path, content)))
}
```

测试（repo_browse 已有测试用临时裸仓库的话照抄其建仓 helper；若无 git-backed 测试基建，则跳过运行期测试，只靠 cargo check + 后续 curl/浏览器验证，并在提交信息注明"无 git fixture 单测，靠浏览器验证"）。

- [ ] **Step 2: handler + 路由**

`handlers/repos.rs` 加：

```rust
pub async fn get_readme(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let found = tokio::task::spawn_blocking(move || repo_browse::get_readme(&disk_path, &r#ref))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    match found {
        Some((path, content)) => Ok(Json(serde_json::json!({ "path": path, "content": content }))),
        None => Ok(Json(serde_json::json!(null))),
    }
}
```

> spawn_blocking 用法照抄文件内其它浏览 handler 的现状（若它们未用 spawn_blocking 而是直接调用，照其风格）。

`lib.rs` 在 `/repos/:id/blob` 路由附近加：

```rust
.route("/repos/:id/readme", get(handlers::repos::get_readme))
```

- [ ] **Step 3: 前端 api**

`api/repos.ts`：

```ts
export interface RepoReadme { path: string; content: string }
export async function getReadme(repoId: number, ref?: string): Promise<RepoReadme | null> {
  const { data } = await client.get<RepoReadme | null>(`/repos/${repoId}/readme`, { params: ref ? { ref } : {} })
  return data
}
```

- [ ] **Step 4: RepoDetail.vue 渲染 README**

`<script setup>` 加：

```ts
import RichViewer from '@/components/rich/RichViewer.vue'
import { getReadme } from '@/api/repos'
const readme = ref<{ path: string; content: string } | null>(null)
async function loadReadme() {
  try { readme.value = await getReadme(repoId.value, currentRef.value) } catch { readme.value = null }
}
```

在 `init()` 末尾（拿到 branches 后）调用 `await loadReadme()`；`currentRef` 改变时也重载（若有 watch 则加入，否则在切 ref 的回调里调）。

模板：在文件浏览/提交 tab 下方加 README 卡片（仅当 readme 非空且 subTab==='files'）：

```vue
<div v-if="readme && subTab === 'files'" class="mt-4 border border-[var(--color-border)] rounded-lg bg-[var(--color-surface)]">
  <div class="px-4 py-2 border-b border-[var(--color-border)] text-xs font-mono text-[var(--color-text-muted)]">
    {{ readme.path }}
  </div>
  <div class="p-5">
    <RichViewer :model-value="readme.content" />
  </div>
</div>
```

- [ ] **Step 5: 验证**

Run: `cd backend && cargo check && cd ../apps/admin && pnpm type-check`
Expected: 均退出码 0。

- [ ] **Step 6: 提交**

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs backend/src/lib.rs apps/admin/src/api/repos.ts apps/admin/src/views/project/RepoDetail.vue
git commit -m "feat(iter/13): README 渲染——GET /repos/:id/readme(大小写不敏感找根README,优先.md)+仓库页复用RichViewer渲染(html:false防XSS)"
```

---

## Task 6: clone 地址一键复制（前端）

**Files:**
- Modify: `apps/admin/src/views/project/RepoDetail.vue`

- [ ] **Step 1: 计算 clone URL + 复制函数**

`<script setup>`（已有 projectStore、repo）：

```ts
import { Copy } from 'lucide-vue-next'
const cloneUrl = computed(() => {
  const key = projectStore.current?.key
  const slug = repo.value?.slug
  if (!key || !slug) return ''
  return `${window.location.origin}/git/${key}/${slug}.git`
})
async function copyClone() {
  if (!cloneUrl.value) return
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(cloneUrl.value)
    } else {
      const ta = document.createElement('textarea')
      ta.value = cloneUrl.value
      ta.style.position = 'fixed'; ta.style.opacity = '0'
      document.body.appendChild(ta); ta.select(); document.execCommand('copy'); document.body.removeChild(ta)
    }
    toast.success('clone 地址已复制')
  } catch {
    toast.error('复制失败，请手动复制')
  }
}
```

确保 `toast`、`computed`、`projectStore` 已 import（toast 来自 `@/ui`，projectStore 已在文件中）。

- [ ] **Step 2: 模板加 clone 行**

在仓库头部下方加：

```vue
<div v-if="cloneUrl" class="flex items-center gap-2 text-sm">
  <span class="text-[var(--color-text-faint)]">HTTP</span>
  <code class="flex-1 truncate font-mono text-xs bg-[var(--color-surface-soft)] px-2 py-1 rounded border border-[var(--color-border)]">{{ cloneUrl }}</code>
  <UiButton variant="ghost" size="sm" @click="copyClone"><Copy :size="14" /> 复制</UiButton>
</div>
<p class="text-xs text-[var(--color-text-faint)]">
  用户名任意，密码用
  <RouterLink to="/settings/git-tokens" class="text-[var(--color-primary)] hover:underline">个人访问令牌</RouterLink>。
</p>
```

（`RouterLink` 已在 vue-router 全局可用；若需 import 则从 'vue-router' 引。）

- [ ] **Step 3: 验证 + 提交**

Run: `cd apps/admin && pnpm type-check`
Expected: 0。

```bash
git add apps/admin/src/views/project/RepoDetail.vue
git commit -m "feat(iter/13): clone 地址一键复制——仓库页展示 HTTP clone URL+复制按钮+PAT 提示链到令牌页"
```

---

## Task 7: tag 列表 + RefSwitcher（后端 + 前端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（list_tags）
- Modify: `backend/src/handlers/repos.rs`（tags handler）
- Modify: `backend/src/lib.rs`（路由）
- Modify: `apps/admin/src/api/repos.ts`（listTags + TagItem）
- Rename/rewrite: `apps/admin/src/views/project/BranchSwitcher.vue` → 内容升级为 RefSwitcher（分支+标签）
- Modify: `apps/admin/src/views/project/RepoDetail.vue`（传 tags）

- [ ] **Step 1: repo_browse list_tags**

```rust
#[derive(Debug, Serialize, Clone)]
pub struct TagItem {
    pub name: String,
    pub target_sha: String,
    pub short_sha: String,
    pub message: Option<String>,
    pub tagged_at: Option<String>,
}

/// 列出全部 tag（轻量 tag 与 annotated tag 均支持），按名排序。
pub fn list_tags(disk_path: &str) -> Result<Vec<TagItem>, git2::Error> {
    let repo = git2::Repository::open_bare(disk_path)?;
    let names = repo.tag_names(None)?;
    let mut out = Vec::new();
    for name in names.iter().flatten() {
        let full = format!("refs/tags/{name}");
        let obj = match repo.revparse_single(&full).or_else(|_| repo.revparse_single(name)) {
            Ok(o) => o,
            Err(_) => continue,
        };
        // annotated tag：取 tag message + 指向 commit；轻量 tag：直接 peel 到 commit
        let (message, tagged_at) = if let Some(tag) = obj.as_tag() {
            let when = tag.tagger().map(|s| s.when());
            (tag.message().map(|m| m.trim().to_string()),
             when.map(|w| crate::utils::time::from_git_time(w)))
        } else {
            (None, None)
        };
        let commit = obj.peel_to_commit()?;
        let sha = commit.id().to_string();
        out.push(TagItem {
            name: name.to_string(),
            short_sha: sha.chars().take(8).collect(),
            target_sha: sha,
            message,
            tagged_at,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}
```

> `crate::utils::time::from_git_time`：若 utils::time 无现成 git2::Time 转换，用 `repo_browse` 内已有的 commit 时间格式化方式（找 commit committed_at 是怎么从 git2::Time 转 String 的，复用同一私有 helper；若该 helper 是私有的，把 tagged_at 也走它）。**实施时以 repo_browse 现有时间格式化函数为准**，别引不存在的函数。

- [ ] **Step 2: handler + 路由**

```rust
pub async fn list_tags(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<repo_browse::TagItem>>> {
    let (disk_path, _) = load_repo_for_read(&state, repo_id, &user).await?;
    let tags = tokio::task::spawn_blocking(move || repo_browse::list_tags(&disk_path))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    Ok(Json(tags))
}
```

`lib.rs` 加 `.route("/repos/:id/tags", get(handlers::repos::list_tags))`。

- [ ] **Step 3: 前端 api**

```ts
export interface TagItem { name: string; target_sha: string; short_sha: string; message: string | null; tagged_at: string | null }
export async function listTags(repoId: number): Promise<TagItem[]> {
  const { data } = await client.get<TagItem[]>(`/repos/${repoId}/tags`)
  return data
}
```

- [ ] **Step 4: BranchSwitcher.vue 升级为 ref 切换（分支+标签）**

重写 `BranchSwitcher.vue`（保留文件名，避免改 import；组件内部支持 tags）：

```vue
<script setup lang="ts">
import { computed } from 'vue'
import { GitBranch } from 'lucide-vue-next'
import { UiSelect, type SelectOption } from '@/ui'
import type { BranchItem, TagItem } from '@/api/repos'

const props = withDefaults(
  defineProps<{ modelValue: string; branches: BranchItem[]; tags?: TagItem[] }>(),
  { tags: () => [] },
)
const emit = defineEmits<{ 'update:modelValue': [string] }>()

const options = computed<SelectOption[]>(() => {
  const b = props.branches.map((x) => ({ label: `分支: ${x.name}`, value: x.name }))
  const t = (props.tags ?? []).map((x) => ({ label: `标签: ${x.name}`, value: x.name }))
  return [...b, ...t]
})
</script>

<template>
  <div class="inline-flex items-center gap-2">
    <GitBranch :size="14" class="text-[var(--color-text-muted)]" />
    <UiSelect
      :model-value="modelValue"
      :options="options"
      class="min-w-[200px]"
      @update:model-value="(v) => emit('update:modelValue', String(v))"
    />
  </div>
</template>
```

- [ ] **Step 5: RepoDetail.vue 拉 tags 并传入**

`init()` 里加 `tags.value = await listTags(repoId.value).catch(() => [])`（声明 `const tags = ref<TagItem[]>([])`，import listTags/TagItem）；模板 `<BranchSwitcher v-model="currentRef" :branches="branches" :tags="tags" />`。切换 ref 后重载文件浏览与 README（README 已 watch/重载）。

- [ ] **Step 6: 验证 + 提交**

Run: `cd backend && cargo check && cargo test --lib && cd ../apps/admin && pnpm type-check`
Expected: 均 0。

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs backend/src/lib.rs apps/admin/src/api/repos.ts apps/admin/src/views/project/BranchSwitcher.vue apps/admin/src/views/project/RepoDetail.vue
git commit -m "feat(iter/13): tag 列表+按 ref 浏览——GET /repos/:id/tags(轻量+annotated)+BranchSwitcher 升级支持分支/标签切换(后端 revparse 本就认 tag/sha)"
```

---

## Task 8: blame 逐行追溯（后端 + 前端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（blame_file）
- Modify: `backend/src/handlers/repos.rs`（blame handler）
- Modify: `backend/src/lib.rs`（路由）
- Modify: `apps/admin/src/api/repos.ts`（getBlame）
- Modify: `apps/admin/src/views/project/BlobViewer.vue`（blame 视图）

- [ ] **Step 1: repo_browse blame_file**

```rust
#[derive(Debug, Serialize, Clone)]
pub struct BlameLine {
    pub line_no: usize,
    pub content: String,
    pub commit_sha: String,
    pub short_sha: String,
    pub author_name: String,
    pub author_email: String,
    pub committed_at: String,
}

#[derive(Debug, Serialize)]
pub struct BlameResult {
    pub path: String,
    pub r#ref: String,
    pub too_large: bool,
    pub lines: Vec<BlameLine>,
}

/// 文件逐行 blame。超过 MAX_BLOB_BYTES 或二进制返回 too_large=true、空 lines。
pub fn blame_file(disk_path: &str, r#ref: &str, path: &str) -> Result<BlameResult, git2::Error> {
    let repo = git2::Repository::open_bare(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    // 先取 blob 判大小/二进制
    let tree = commit.tree()?;
    let entry = tree.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    if blob.is_binary() || blob.size() as u64 > MAX_BLOB_BYTES {
        return Ok(BlameResult { path: path.to_string(), r#ref: r#ref.to_string(), too_large: true, lines: vec![] });
    }
    let text = String::from_utf8_lossy(blob.content()).to_string();
    let mut opts = git2::BlameOptions::new();
    opts.newest_commit(commit.id());
    let blame = repo.blame_file(std::path::Path::new(path), Some(&mut opts))?;
    let mut lines = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let lineno = i + 1;
        if let Some(hunk) = blame.get_line(lineno) {
            let sig = hunk.final_signature();
            let oid = hunk.final_commit_id();
            let sha = oid.to_string();
            // 复用 commit 时间格式化：用 hunk 的 commit 取时间
            let when = repo.find_commit(oid).ok().map(|c| c.time());
            lines.push(BlameLine {
                line_no: lineno,
                content: line.to_string(),
                short_sha: sha.chars().take(8).collect(),
                commit_sha: sha,
                author_name: sig.name().unwrap_or("").to_string(),
                author_email: sig.email().unwrap_or("").to_string(),
                committed_at: when.map(format_git_time).unwrap_or_default(),
            });
        } else {
            lines.push(BlameLine {
                line_no: lineno, content: line.to_string(),
                commit_sha: String::new(), short_sha: String::new(),
                author_name: String::new(), author_email: String::new(), committed_at: String::new(),
            });
        }
    }
    Ok(BlameResult { path: path.to_string(), r#ref: r#ref.to_string(), too_large: false, lines })
}
```

> `format_git_time`：用 repo_browse 内现有的 git2::Time → String 格式化函数名（实施时 grep 文件里 commit committed_at 是哪个函数算的，直接复用；勿造新函数）。

- [ ] **Step 2: handler + 路由**

```rust
pub async fn get_blame(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::BlameResult>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let path = q.path.ok_or(ApiError::BadRequest("缺少 path".into()))?;
    let mut result = tokio::task::spawn_blocking(move || repo_browse::blame_file(&disk_path, &r#ref, &path))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    // enrich：blame 行作者邮箱 → 用户
    let emails: Vec<String> = result.lines.iter().map(|l| l.author_email.clone()).collect();
    let _ = &emails; // 若 BlameLine 也加 author_user 字段则同 Task2 enrich；否则前端只显示 author_name
    Ok(Json(result))
}
```

> 决策：blame 行**不**加 author_user（行数可能很多，逐行解析成本高、价值低），前端显示 `author_name` 即可。删掉上面 emails 那两行（仅说明留痕，实施时不写）。

`lib.rs` 加 `.route("/repos/:id/blame", get(handlers::repos::get_blame))`。

- [ ] **Step 3: 前端 api**

```ts
export interface BlameLine { line_no: number; content: string; commit_sha: string; short_sha: string; author_name: string; committed_at: string }
export interface BlameResult { path: string; ref: string; too_large: boolean; lines: BlameLine[] }
export async function getBlame(repoId: number, params: { ref?: string; path: string }): Promise<BlameResult> {
  const { data } = await client.get<BlameResult>(`/repos/${repoId}/blame`, { params })
  return data
}
```

- [ ] **Step 4: BlobViewer.vue 加 blame 切换**

在头部工具条加「代码 / blame」切换按钮（`mode = ref<'code'|'blame'>('code')`）。blame 模式下调 `getBlame`，渲染表格：左列 short_sha + author_name（同提交连续行合并显示，用相邻行 commit_sha 比较），右列代码行。too_large 时提示。代码（mode==='code'）保持现有 highlight.js 渲染。

```ts
import { getBlame, type BlameResult } from '@/api/repos'
const mode = ref<'code' | 'blame'>('code')
const blame = ref<BlameResult | null>(null)
async function loadBlame() {
  blame.value = null
  try { blame.value = await getBlame(props.repoId, { ref: props.currentRef, path: props.path }) } catch { blame.value = null }
}
watch(mode, (m) => { if (m === 'blame' && !blame.value) loadBlame() })
watch(() => [props.repoId, props.currentRef, props.path], () => { blame.value = null; if (mode.value === 'blame') loadBlame() })
```

模板 blame 表（每行：`<div>` flex，左 sha+name 固定宽，右 `<code>` 行内容；同 sha 连续行第一行才显示 sha/name）。

- [ ] **Step 5: 验证 + 提交**

Run: `cd backend && cargo check && cargo test --lib && cd ../apps/admin && pnpm type-check`
Expected: 0。

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs backend/src/lib.rs apps/admin/src/api/repos.ts apps/admin/src/views/project/BlobViewer.vue
git commit -m "feat(iter/13): blame 逐行追溯——GET /repos/:id/blame(git2 blame,超5MB/二进制 too_large)+BlobViewer 代码/blame 切换"
```

---

## Task 9: 单文件历史（后端 + 前端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（file_history）
- Modify: `backend/src/handlers/repos.rs`（handler）
- Modify: `backend/src/lib.rs`（路由）
- Modify: `apps/admin/src/api/repos.ts`（getFileHistory）
- Modify: `apps/admin/src/views/project/BlobViewer.vue`（历史入口）

- [ ] **Step 1: repo_browse file_history**

```rust
/// 改动过指定 path 的提交（分页，结构同 CommitPage）。
pub fn file_history(disk_path: &str, r#ref: &str, path: &str, page: usize) -> Result<CommitPage, git2::Error> {
    let repo = git2::Repository::open_bare(disk_path)?;
    let head = match repo.revparse_single(r#ref) {
        Ok(o) => o.peel_to_commit()?,
        Err(_) => return Ok(CommitPage { r#ref: r#ref.to_string(), page, per_page: PER_PAGE, has_more: false, commits: vec![] }),
    };
    let mut walk = repo.revwalk()?;
    walk.push(head.id())?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    let target = std::path::Path::new(path);
    let skip = (page.saturating_sub(1)) * PER_PAGE;
    let mut matched: Vec<CommitSummary> = Vec::new();
    let mut seen = 0usize;
    for oid in walk.flatten() {
        let commit = match repo.find_commit(oid) { Ok(c) => c, Err(_) => continue };
        // 该提交是否改动了 path：与首个父对比（无父=初始提交，diff against empty）
        let changed = commit_touches_path(&repo, &commit, target)?;
        if !changed { continue; }
        if seen >= skip && matched.len() < PER_PAGE {
            matched.push(commit_to_summary(&commit)); // 复用现有 commit→CommitSummary 私有 helper
        }
        seen += 1;
        if matched.len() >= PER_PAGE && seen > skip + PER_PAGE { break; }
    }
    let has_more = seen > skip + matched.len();
    Ok(CommitPage { r#ref: r#ref.to_string(), page, per_page: PER_PAGE, has_more, commits: matched })
}

/// 提交是否改动了 path（对比首父；无父则看 path 是否存在于该提交树）。
fn commit_touches_path(repo: &git2::Repository, commit: &git2::Commit, path: &std::path::Path) -> Result<bool, git2::Error> {
    let tree = commit.tree()?;
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let mut opts = git2::DiffOptions::new();
    opts.pathspec(path);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts))?;
    Ok(diff.deltas().len() > 0)
}
```

> `commit_to_summary`：repo_browse 内现有的"git2::Commit → CommitSummary"构造逻辑大概率是内联的；实施时把它抽成私有 fn `commit_to_summary(&Commit) -> CommitSummary` 复用（list_commits 也改用它，DRY），author_user 填 None（handler enrich）。若抽取风险大，则在 file_history 内联同样的构造。

- [ ] **Step 2: handler + 路由 + enrich**

```rust
pub async fn file_history(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitPage>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let path = q.path.ok_or(ApiError::BadRequest("缺少 path".into()))?;
    let page = q.page.unwrap_or(1);
    let mut result = tokio::task::spawn_blocking(move || repo_browse::file_history(&disk_path, &r#ref, &path, page))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let emails: Vec<String> = result.commits.iter().map(|c| c.author_email.clone()).collect();
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for c in result.commits.iter_mut() {
        c.author_user = map.get(&crate::services::git_identity::email_key(&c.author_email)).cloned();
    }
    Ok(Json(result))
}
```

`lib.rs` 加 `.route("/repos/:id/file-history", get(handlers::repos::file_history))`。

- [ ] **Step 3: 前端 api**

```ts
export async function getFileHistory(repoId: number, params: { ref?: string; path: string; page?: number }): Promise<CommitPage> {
  const { data } = await client.get<CommitPage>(`/repos/${repoId}/file-history`, { params })
  return data
}
```

- [ ] **Step 4: BlobViewer.vue 加「历史」入口**

头部工具条加「历史」按钮，点开弹出/展开该文件的提交列表（调 getFileHistory，复用与 CommitList 类似的简单列表展示：short_sha + summary + author_user?.display_name ?? author_name + committed_at）。点提交可跳到 commit 详情（emit 事件或 router 到 commit 视图）。简实现：在 BlobViewer 下方展开一个历史面板。

- [ ] **Step 5: 验证 + 提交**

Run: `cd backend && cargo check && cargo test --lib && cd ../apps/admin && pnpm type-check`
Expected: 0。

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs backend/src/lib.rs apps/admin/src/api/repos.ts apps/admin/src/views/project/BlobViewer.vue
git commit -m "feat(iter/13): 单文件历史——GET /repos/:id/file-history(revwalk+pathspec过滤,分页)+BlobViewer 历史面板"
```

---

## Task 10: 仓库内文件名查找（后端 + 前端）

**Files:**
- Modify: `backend/src/services/repo_browse.rs`（list_all_files）
- Modify: `backend/src/handlers/repos.rs`（handler）
- Modify: `backend/src/lib.rs`（路由）
- Modify: `apps/admin/src/api/repos.ts`（listFiles）
- Modify: `apps/admin/src/views/project/RepoFileBrowser.vue`（查找框）

- [ ] **Step 1: repo_browse list_all_files**

```rust
pub const MAX_FILE_LIST: usize = 5000;

#[derive(Debug, Serialize)]
pub struct FileList {
    pub r#ref: String,
    pub paths: Vec<String>,
    pub truncated: bool,
}

/// 递归收集全部文件路径（封顶 MAX_FILE_LIST）。
pub fn list_all_files(disk_path: &str, r#ref: &str) -> Result<FileList, git2::Error> {
    let repo = git2::Repository::open_bare(disk_path)?;
    let commit = match repo.revparse_single(r#ref) {
        Ok(o) => o.peel_to_commit()?,
        Err(_) => return Ok(FileList { r#ref: r#ref.to_string(), paths: vec![], truncated: false }),
    };
    let tree = commit.tree()?;
    let mut paths = Vec::new();
    let mut truncated = false;
    tree.walk(git2::TreeWalkMode::PreOrder, |root, entry| {
        if entry.kind() == Some(git2::ObjectType::Blob) {
            if paths.len() >= MAX_FILE_LIST {
                truncated = true;
                return git2::TreeWalkResult::Abort;
            }
            let name = entry.name().unwrap_or("");
            paths.push(format!("{root}{name}"));
        }
        git2::TreeWalkResult::Ok
    })?;
    Ok(FileList { r#ref: r#ref.to_string(), paths, truncated })
}
```

- [ ] **Step 2: handler + 路由**

```rust
pub async fn list_files(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::FileList>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let files = tokio::task::spawn_blocking(move || repo_browse::list_all_files(&disk_path, &r#ref))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    if files.truncated {
        tracing::warn!(repo_id, "file list 超过 {} 截断", repo_browse::MAX_FILE_LIST);
    }
    Ok(Json(files))
}
```

`lib.rs` 加 `.route("/repos/:id/files", get(handlers::repos::list_files))`。

- [ ] **Step 3: 前端 api**

```ts
export interface FileList { ref: string; paths: string[]; truncated: boolean }
export async function listFiles(repoId: number, ref?: string): Promise<FileList> {
  const { data } = await client.get<FileList>(`/repos/${repoId}/files`, { params: ref ? { ref } : {} })
  return data
}
```

- [ ] **Step 4: RepoFileBrowser.vue 查找框**

顶部面包屑旁加查找输入框：聚焦时拉 `listFiles`（缓存当前 ref 的全路径），输入时前端模糊过滤（简单 `path.toLowerCase().includes(q)` 或子序列匹配），下拉显示命中路径，点击 → 直接 `selectedFile.value = path`（打开该文件，path 含目录前缀，BlobViewer 用全路径）。truncated 时提示"结果过多仅显示前 5000 个文件"。

```ts
import { listFiles } from '@/api/repos'
const allPaths = ref<string[] | null>(null)
const filesTruncated = ref(false)
const finderQuery = ref('')
async function ensureFiles() {
  if (allPaths.value) return
  try { const r = await listFiles(props.repoId, props.currentRef); allPaths.value = r.paths; filesTruncated.value = r.truncated } catch { allPaths.value = [] }
}
const finderResults = computed(() => {
  const q = finderQuery.value.trim().toLowerCase()
  if (!q || !allPaths.value) return []
  return allPaths.value.filter((p) => p.toLowerCase().includes(q)).slice(0, 50)
})
// currentRef 变了要清缓存
watch(() => [props.repoId, props.currentRef], () => { allPaths.value = null; finderQuery.value = '' })
```

模板：输入框 `@focus="ensureFiles"` `v-model="finderQuery"`，下方 finderResults 列表点击 `selectedFile = p; finderQuery = ''`。

- [ ] **Step 5: 验证 + 提交**

Run: `cd backend && cargo check && cargo test --lib && cd ../apps/admin && pnpm type-check`
Expected: 0。

```bash
git add backend/src/services/repo_browse.rs backend/src/handlers/repos.rs backend/src/lib.rs apps/admin/src/api/repos.ts apps/admin/src/views/project/RepoFileBrowser.vue
git commit -m "feat(iter/13): 仓库内文件名查找——GET /repos/:id/files(递归收路径封顶5000)+RepoFileBrowser 查找框前端模糊过滤"
```

---

## Task 11: 行号锚点 / 选区永久链接（前端）

**Files:**
- Modify: `apps/admin/src/views/project/BlobViewer.vue`

- [ ] **Step 1: 代码视图改为带行号的逐行渲染**

把现有单块 `<pre><code v-html="highlighted">` 改为逐行渲染：把高亮后的 HTML 按行拆分（highlight.js 输出可按 `\n` split，但跨行 span 会断——用 `hljs.highlight` 后对 `.value` 按行 split 会破坏多行 token；安全做法：逐行高亮或用行号叠加层）。

实施方案（稳妥）：保留整体高亮块，另起一个**绝对定位行号列** + 锚点。或更简单：渲染为表格，每行 `<tr id="L{n}">`，左 `<td>` 行号（`<a :href="'#L'+n">`），右 `<td>` 该行 HTML。逐行高亮代价：对每行单独 `hljs.highlight` 会丢失跨行上下文（多行字符串/注释），可接受的折中是**整文件高亮一次后按行 split**（多行 token 边界问题在多数源码可接受），或行号用 CSS counter 不拆 DOM。

**选定**：用 CSS `counter` 给现有 `<pre>` 加行号显示 + 用 JS 在点击行号区时算行号写 hash。具体：

```vue
<pre class="hljs ..." ref="codeEl"><code v-html="highlighted"></code></pre>
```

外层包一个带行号槽的容器，行号用一个并排的 `<div>` 渲染 `1..N` 的 `<a :id="'L'+i" :href="'#L'+i">`，与代码行高对齐（同 `leading-relaxed`/同字号）。点击行号 → `selectLine(i, e.shiftKey)`，更新 hash `#L10` 或 `#L10-L20`，并高亮选区行（给行号或背景加高亮 class）。进入时 `onMounted` 解析 `location.hash` 高亮并 `scrollIntoView`。

```ts
const lineCount = computed(() => (blob.value?.content ? blob.value.content.split('\n').length : 0))
const selStart = ref<number | null>(null)
const selEnd = ref<number | null>(null)
function applyHash() {
  const m = /^#L(\d+)(?:-L(\d+))?$/.exec(location.hash)
  if (!m) { selStart.value = null; selEnd.value = null; return }
  selStart.value = Number(m[1]); selEnd.value = m[2] ? Number(m[2]) : Number(m[1])
  const el = document.getElementById('L' + selStart.value)
  el?.scrollIntoView({ block: 'center' })
}
function selectLine(n: number, range: boolean) {
  if (range && selStart.value != null) { selEnd.value = n } else { selStart.value = n; selEnd.value = n }
  const a = Math.min(selStart.value!, selEnd.value!), b = Math.max(selStart.value!, selEnd.value!)
  location.hash = a === b ? `#L${a}` : `#L${a}-L${b}`
}
function isSelected(n: number): boolean {
  if (selStart.value == null || selEnd.value == null) return false
  return n >= Math.min(selStart.value, selEnd.value) && n <= Math.max(selStart.value, selEnd.value)
}
onMounted(applyHash)
watch(() => blob.value, () => requestAnimationFrame(applyHash))
```

行号列模板：

```vue
<div class="flex">
  <div class="select-none text-right pr-3 py-4 font-mono text-xs leading-relaxed text-[var(--color-text-faint)] border-r border-[var(--color-border)]">
    <a v-for="n in lineCount" :key="n" :id="'L'+n" :href="'#L'+n"
       class="block hover:text-[var(--color-primary)]"
       :class="isSelected(n) ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)]' : ''"
       @click.prevent="selectLine(n, $event.shiftKey)">{{ n }}</a>
  </div>
  <pre class="hljs flex-1 text-xs leading-relaxed overflow-auto p-4 m-0"><code v-html="highlighted || escapeHtml(blob?.content ?? '')"></code></pre>
</div>
```

> 关键：行号列与代码 `<pre>` 必须同 `text-xs leading-relaxed` 且代码块无额外行间距，保证行号对齐。若对齐有偏差，微调 padding（行号列 `py-4` 对齐 `<pre>` 的 `p-4`）。

- [ ] **Step 2: 验证（含构建，确认 v-html 渲染未破坏）**

Run: `cd apps/admin && pnpm type-check && pnpm build`
Expected: 0。

- [ ] **Step 3: 提交**

```bash
git add apps/admin/src/views/project/BlobViewer.vue
git commit -m "feat(iter/13): 行号锚点/选区永久链接——BlobViewer 行号列(#L10 锚点+shift选区#L10-L20+进入按hash高亮滚动)"
```

---

## Task 12: 终验

- [ ] **Step 1: 后端硬信号**

Run: `cd backend && cargo fmt && cargo check 2>&1 | grep -c warning && cargo test --lib`
Expected: 本仓库 warning 0（仅依赖 future-incompat 1 条可忽略）；测试全绿，数字亲核。

- [ ] **Step 2: 前端硬信号**

Run: `cd apps/admin && pnpm type-check && pnpm lint && pnpm build`
Expected: 三者退出码 0。

- [ ] **Step 3: 双 reviewer 审**

dispatch `rust-axum-reviewer` 审后端 diff（重点：spawn_blocking 用法/ref 解析未破坏既有浏览/enrich 不吞错/blame 与 file_history 性能封顶/时间格式化函数复用正确）；`vue-ui-reviewer` 审前端 diff（RefSwitcher/README 渲染/行号对齐/blame 表/文件查找/身份映射回退）。发现项修复后重跑 Step 1-2。

- [ ] **Step 4: 浏览器实测每个入口真能用到**（这是验收硬门槛，不是可选）

后端这些接口本就存在或新加，需**重启后端**（cargo run）让新路由生效，前端 HMR。逐项点验：
1. 打开有 README 的仓库 → 首页渲染出 README
2. 仓库页能看到 clone 地址、点复制成功
3. PR 详情/评论/commit 列表显示真人姓名头像（不再"用户#id"）
4. ref 切换器能切到 tag、按 tag 浏览代码
5. 文件视图切 blame → 每行显示提交人
6. 文件视图开「历史」→ 列出该文件的提交
7. 文件浏览器查找框输入 → 模糊命中并打开文件
8. 文件视图点行号 → URL 变 #L10、shift 点选区 #L10-L20、刷新后高亮并滚到位

- [ ] **Step 5: 汇报 + 等用户浏览器验收 → ff 回 dev**

汇报每项的实测结果（截图/描述），等用户确认后再决定 ff dev / 合 release。

## 风险与对策
- **时间格式化函数复用**：repo_browse 内 git2::Time→String 的现成 helper 名未知，list_tags/blame 必须复用它而非新造（实施时先 grep 定位）。计划里标注为 `format_git_time` 占位，落地按真实函数名。
- **ref 解析回归**：新函数都走 `revparse_single`（与现有一致），但 file_history/blame/files 是新增，不改既有 tree/blob/commits 路径，回归面小；cargo test --lib + 浏览器双保险。
- **行号对齐**：highlight.js 整块高亮 + 并排行号列，行高必须严格一致；对齐偏差靠微调 padding 解决，build 后浏览器验。
- **enrich 性能**：commit 列表每页 30 条、resolve_by_emails 拉全表内存匹配——用户量小可接受；file list 封顶 5000；blame/file-history 限文件大小/分页。
- **DTO 只增字段**：所有 enrich 字段为新增 Option，旧前端路径不受影响，向后兼容。

## Self-Review 记录
- **Spec 覆盖**：9 项功能 → Task 5(README)/6(clone)/4+2+3(身份映射)/7(tag+ref切换)/8(blame)/9(文件历史)/10(文件查找)/11(行锚点)，全覆盖。
- **类型一致**：ResolvedUser 在 git_identity 定义，前后端命名一致；CommitSummary.author_user / ReviewSummaryItem.reviewer_user / PrCommentView.author_user / PrDetail.author_user 命名前后端对齐。
- **占位**：时间格式化函数名与"commit→summary 私有 helper"是唯二需实施时 grep 落实的点，已在风险里标注；其余均给出可直接落地的代码。
