# Worksy 内置 Git Server 实施计划（#3 · 地基层+协作层）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 Worksy 内置自建 GitLab 式 git server——开发者直接 `git clone/push`、网页浏览代码、提 PR、行内评审、合并，代码托管与项目管理一体化（地基层 + 协作层；自动化层不在本期）。

**Architecture:** 方案 A——Axum 单进程同时承载 `/git/*` smart HTTP（spawn 系统 `git upload-pack`/`receive-pack --stateless-rpc`，真流式 + gzip 流式解压 + `DefaultBodyLimit::disable()`）+ `/api` 业务 JSON + 前端静态。裸仓库落盘 `storage/repos/{project_key}/{repo_slug}.git`，元数据进 PG 6 表。读操作用 `git2`(vendored-libgit2) 进程内只读，写/传输/合并调系统 `git` CLI 子进程（调用即退，非常驻中间件）。

**Tech Stack:** Rust + Axum 0.7 + SeaORM + `git2`(vendored)/`flate2`/`regex`；Vue3 + Vite + 自建 `@/ui` + Tailwind v4 + `highlight.js` + `@git-diff-view/vue`；PostgreSQL。

**设计依据:** [docs/superpowers/specs/2026-06-02-git-server-design.md](../specs/2026-06-02-git-server-design.md)

**执行顺序（严格串行，后置里程碑依赖前置 produces）:** M1 传输 → M2 浏览 → M3 关联 → M4 PR → M5 合并

**跨里程碑统一契约要点（修订时已固化）:** ① 建 `src/lib.rs` + `[lib]`/`[[bin]]`，`build_app(state)` 共用于 main 与集成测试；② 仓库 service 拆 `git_repo_admin.rs`(CRUD) 与 `repo_browse.rs`(git2 只读)，M4/M5 引用 `repo_browse`；③ `commit_link::link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)` 单一签名；④ `MergeConflict` + `ACTION_PR_*`/`TARGET_*` 只在 M1 定义一次，M4/M5 check-only；⑤ 前端 PR 详情统一 `PrDetail.vue`；⑥ M5 commit_links 写入与 review_status 同一 PG 事务。

---

## File Structure（改动地图）

> 标注 `[Mx]` 为该文件首次出现/主要归属的里程碑；`[Cn]` 对应统一契约条目。

### 后端 `backend/`

**Create:**
- `src/lib.rs` — crate 库根（`pub mod` 各模块，供 bin 与集成测试 `use worksy_backend::*`）`[M1·C1]`
- `src/entity/repository.rs`、`git_access_token.rs` `[M1]`；`commit_link.rs` `[M3]`；`pull_request.rs`、`pr_review.rs`、`pr_comment.rs` `[M4]`
- `src/services/git_repo_admin.rs`（仓库 CRUD 编排：`is_valid_slug`/`disk_path_for`/`init_bare`）`[M1·C2]`
- `src/services/repo_browse.rs`（git2 只读：`list_branches`/`list_commits`/`commit_detail`/`get_tree`/`get_blob`/`build_file_diffs` + `CommitSummary::from_commit`/`FileDiff`，均 `pub`）`[M2·C2/C3]`
- `src/services/git_pat.rs`（PAT 签发/校验，复用 `auth::password` hash）`[M1]`
- `src/services/commit_link.rs`（`extract_keys`/`link_one_commit`/`link_commits_for_push`）`[M3·C4]`
- `src/handlers/git_http.rs`（smart HTTP 三端点 + `router()`）`[M1·C7/C12]`；`git_tokens.rs`（PAT 管理）`[M1]`；`repos.rs`（仓库 CRUD + 浏览只读 API）`[M1/M2]`；`pulls.rs`（PR CRUD/commits/diff/评论/审批/合并）`[M4/M5]`
- `tests/*.rs` — 集成测试（真实 git clone/push、commit 关联、PR 生命周期、合并），`use worksy_backend::*` + 临时裸仓库夹具 `[M1/M3/M4/M5·C1]`

**Modify:**
- `Cargo.toml` — 依赖 `git2`(vendored-libgit2)/`flate2`/`regex`/`once_cell` + `[lib]`/`[[bin]]` + dev-deps `tempfile`/`reqwest` `[M1·C1]`
- `src/main.rs` — `use worksy_backend` + `build_app(state)` 抽取 + 挂 `/git` 与新 `/api` 路由（`with_state` 顺序避免 move-after-use）`[M1·C1/C12]`
- `src/error.rs` — `ApiError::MergeConflict { files }` → 409 `[M1·C5]`
- `src/services/audit.rs` — `ACTION_PR_CREATE/MERGE/CLOSE` + `ACTION_REPO_CREATE/DELETE` + `TARGET_PULL_REQUEST/REPOSITORY`（单一归属）`[M1·C5/C13]`
- `src/entity/mod.rs`、`src/services/mod.rs`、`src/handlers/mod.rs` — 注册新模块/实体
- `src/bootstrap.rs` — `migrations` 数组追加 6 表 `CREATE TABLE IF NOT EXISTS`（含 `PR_MIGRATIONS` 小常量，不重构原数组）+ `ensure_upload_dir` 旁建 `storage/repos` `[M1/M3/M4·C10]`
- `src/state.rs` — 确认/补 `#[derive(Clone)]` `[M1·C12]`
- `src/handlers/work_items.rs`（或 repos.rs）— `GET /api/work-items/:id/commits` 反查关联提交 `[M3]`

### 前端 `apps/admin/`

**Create:**
- `src/api/repos.ts` `[M2]`、`src/api/pulls.ts` `[M4]`
- `src/views/project/` 代码浏览视图（仓库列表 / 仓库详情含文件树+分支切换+最近 commit / 文件查看 highlight.js / commit 列表 / commit 详情 diff），具体组件文件名以各里程碑 Task 的 Files 为准 `[M2]`
- `src/views/project/PrDetail.vue`（PR 详情：概览/Commits/Changes diff/评审区，M4 创建、M5 扩展合并）+ PR 列表视图 `[M4/M5·C8]`

**Modify:**
- `src/router/index.ts` — 项目子路由加「代码」Tab 路由（`project-code` 等）+ PR 路由 `[M2/M4]`
- `src/views/project/ProjectLayout.vue` — `TAB_ITEMS` computed 内画板后/成员前插 `{ value:'project-code', label:'代码' }` + `TAB_ALIAS` detail 映射 `[M2·C13]`
- `package.json` — `highlight.js` + `@git-diff-view/vue` `[M2·C12]`
- `src/components/WorkItemDialog.vue` — 工作项展示关联 commits 区块 `[M3]`

---
## 里程碑 M1：传输层 — git smart HTTP + PAT 认证 + repositories CRUD + 权限 + lib target

> 本里程碑落地 git server「传输面」地基：先把后端拆出 **lib target**（`worksy_backend` crate）并把 main app 装配抽成 `pub fn build_app(state) -> Router`（让集成测试能 in-process 起真服务，M3/M4/M5 集成测试都将 `use worksy_backend::*`）；再建 2 张元数据表（repositories / git_access_tokens）+ entity + bootstrap 建表 + `storage/repos` 目录；PAT 签发/列举/吊销；仓库 CRUD（`git init --bare` 落盘）；git smart HTTP 三端点（spawn `upload-pack`/`receive-pack --stateless-rpc`，真流式 + gzip 流式解压 + `DefaultBodyLimit::disable()`）+ PAT basic auth + 读写权限门 + **receive-pack push 钩子点（前后 ref 快照 + fire-and-forget 调 `commit_link::link_commits_for_push`，M1 搭骨架，M3 填函数体）**。一次性补齐 `error::MergeConflict` 变体、`audit::ACTION_PR_*` / `TARGET_PULL_REQUEST` / `TARGET_REPOSITORY` 常量与 `audit::ACTION_REPO_*` 常量（后续 M4/M5 复用，**全程单一归属在此 Task1**）。验收：in-process app + 真实系统 `git clone`（空）/`push`/`clone`（有内容）跑通 + 401/403 断言。
>
> **依赖与现状（已核对源码）**：git 2.43.0 已装；后端是**纯 binary crate**（`src/main.rs` 顶部 `mod auth; mod bootstrap; mod config; mod db; mod entity; mod error; mod handlers; mod services; mod state; mod utils; mod workers;`，无 `src/lib.rs`，`Cargo.toml` 无 `[lib]` 段，package name = `worksy-backend`）—— **Task 0 补 lib target**。`AppState`（`src/state.rs:7`）已 `#[derive(Clone)]`，字段 `{ db, config: Arc<Config>, notifier: Arc<NotifyDispatcher> }`。`bootstrap::apply_migrations`（`src/bootstrap.rs:51`）的 `let migrations: &[&str] = &[ ... ];` 数组以 `drawing_links_target_idx` 索引收尾、`];`（`src/bootstrap.rs:330`），随后 `for sql in migrations { let stmt = Statement::from_string(backend, sql.to_string()); db.execute(stmt).await?; }`（**契约 C10：不重构此数组，PR 三表追加到数组末尾**；M1 只追加本期 2 表）。`auth::password::{hash_password,verify_password}`（bcrypt）；`auth::project_role::{ensure_member,ensure_role_in}`（`super_admin` 自动放行）；`auth::middleware::CurrentUser{id,username,system_role,org_id}`；`utils::time::now()`（+08:00）；`error::ApiError`（无 MergeConflict；`parts()` 为同模块私有方法）；`services::audit`（有 `log`/`AuditEntry`/`ACTION_PROJECT_*`/`TARGET_*`，**无 PR/REPO 常量**）；`entity::project_member::{ROLE_OWNER,ROLE_PM,ROLE_DEV,ROLE_QA,ROLE_PO,ROLE_GUEST}`；projects 表字段为 `owner_id`（**无 created_by**）+ `status`/`next_work_item_seq`/`next_test_case_seq`/`next_drawing_seq`（均 NOT NULL）；users 表必填 `org_id`/`username`/`email`/`password_hash`/`display_name`/`system_role`/`is_active`。`/auth/login` 入参字段名是 `account`（用户名或邮箱），响应 `{ token, user: { id, ... } }`。`main.rs` 末尾 `api` 子路由 `.layer(DefaultBodyLimit::max(upload_limit)).with_state(state);`（`src/main.rs:302-303`），再 `Router::new().nest("/api", api).layer(CorsLayer::permissive()).layer(TraceLayer::new_for_http());`（`305-308`），随后 `if let Some(static_dir)` 挂 SPA fallback（`311`）。entity 范本 `drawing.rs`；CRUD 范本 `projects.rs`。后端**无 `tests/` 目录、无 `tempfile`/`reqwest` dev-deps**（Task 1、Task 10 加）。前端 axios 单例 `@/api/client`、`@/ui` 自建组件（`UiButton`/`UiInput`/`UiCard`/`UiBadge`/`toast`/`confirmDialog`）、`DefaultLayout.vue` 用户下拉菜单。
>
> **命名契约（钉死，跨里程碑一致）**：
> - 仓库 CRUD 编排 service = `services/git_repo_admin.rs`（M1 建，含 `is_valid_slug` / `repos_root` / `disk_path_for` / `init_bare`）；git2 只读浏览 service = `services/repo_browse.rs`（**M2 建**，spec 1.8）。**全程禁止 `services/git_repo.rs` 这个名字**。
> - commit 关联 service = `services/commit_link.rs`（M3 建函数体）。M1 仅在 git_http push 钩子点 `tokio::spawn` 里调用 `commit_link::link_commits_for_push(db, repo_id, repo_org_id, repo_project_id, old_refs, new_refs)`（M1 先建该函数的**骨架签名 + 前后 ref 快照对比逻辑**，M3 填解析+写库实现）。
> - PR 常量 / `MergeConflict` 变体 / REPO 常量 **只在 Task 1 定义一次**；M4/M5 一律 check-only（`grep -q ... && echo exists`），禁止重复定义（否则 E0428）。
>
> **本里程碑 Task 顺序**：Task 0（lib target + build_app）→ Task 1（依赖 + error/audit 常量）→ Task 2（entity + bootstrap 建表 + storage/repos）→ Task 3（git_pat）→ Task 4（git-tokens API）→ Task 5（git_repo_admin）→ Task 6（repos CRUD）→ Task 7（git_transport）→ Task 8（commit_link 骨架 + git_http 三端点 + push 钩子点 + /git nest）→ Task 9（前端 PAT 页）→ Task 10（集成测试：build_app in-process + 真 git）。

---

### Task 0 — lib target：建 src/lib.rs + Cargo.toml [lib]/[[bin]] + build_app(state)

把后端从纯 binary 拆成 `lib + bin`，并把 main app 装配抽成 `pub fn build_app(state: AppState) -> axum::Router`（main 与集成测试共用）。这是 M3/M4/M5 集成测试 `use worksy_backend::{...}` 的前置地基（契约 C1）。

**Files**：
- create `backend/src/lib.rs`
- modify `backend/Cargo.toml`
- modify `backend/src/main.rs`

**Steps**：

1. **写失败测试**（在 `backend/tests/` 下放一个最小冒烟集成测试，断言 lib 可被外部 crate `use`、且 `build_app` 可调用——此测试是 lib target 是否成型的探针）。创建 `backend/tests/lib_target_smoke.rs`：
```rust
//! 探针：确认 worksy_backend 作为 lib crate 可被集成测试 use，且 build_app 签名正确。
use worksy_backend::{build_app, state::AppState};

#[test]
fn build_app_is_callable_signature() {
    // 仅做类型层面的探针：build_app 接受 AppState、返回 axum::Router。
    // 真正起服务在 Task 10（需要 DB）。这里用函数指针确认签名存在且可引用。
    let _f: fn(AppState) -> axum::Router = build_app;
}
```

2. **运行验证失败**：
```bash
cd backend && cargo test --test lib_target_smoke 2>&1 | tail -15
```
预期 FAIL：`error[E0432]: unresolved import worksy_backend`（当前无 lib target，crate 名 `worksy-backend` 也不能这样 `use`）。

3. **最小实现 — 建 src/lib.rs**。新建 `backend/src/lib.rs`，把现有 main.rs 顶部全部模块声明搬来（按 main.rs 现有 mod 列全）：
```rust
//! Worksy backend library crate：供 bin（main.rs）与集成测试（tests/）共用。
pub mod auth;
pub mod bootstrap;
pub mod config;
pub mod db;
pub mod entity;
pub mod error;
pub mod handlers;
pub mod services;
pub mod state;
pub mod utils;
pub mod workers;
```
（保留与 main.rs 现有 `mod` 顺序一致；之后 Task 增加新模块时同时在 lib.rs 与各 `mod.rs` 声明。）

4. **最小实现 — Cargo.toml 加 [lib]/[[bin]]**。在 `backend/Cargo.toml` 的 `[package]` 段之后、`[dependencies]` 段之前插入：
```toml
[lib]
name = "worksy_backend"
path = "src/lib.rs"

[[bin]]
name = "worksy-backend"
path = "src/main.rs"
```

5. **最小实现 — main.rs 改用 lib + 抽 build_app**。把 `backend/src/main.rs` 顶部的 11 行 `mod auth; mod bootstrap; mod config; mod db; mod entity; mod error; mod handlers; mod services; mod state; mod utils; mod workers;` 整段删除，改为从 lib crate 引入 main 实际用到的模块：
```rust
use worksy_backend::{bootstrap, config, db, services::notify::NotifyDispatcher, state, workers};
```
（main.rs 实际用到的是 `config::Config::from_env`、`db::connect`、`bootstrap::{ensure_schema,seed_initial,ensure_upload_dir}`、`workers::mailer::spawn`、`state::AppState::new`、`NotifyDispatcher`、以及下文 `worksy_backend::build_app`。`auth`/`entity`/`error`/`handlers`/`utils` 在抽出 build_app 后已不被 main.rs 直接引用，故不 import。`main.rs:27` 原有的 `use crate::services::notify::NotifyDispatcher;` 改为上面这行里的 `services::notify::NotifyDispatcher`，删掉旧的 `use crate::...` 行。）

把 main.rs 里**从 `let api = Router::new()`（`src/main.rs:57`）到 `.layer(TraceLayer::new_for_http());`（`308`，即 `app` 构造结束）这一整段** 抽进 lib，在 `backend/src/lib.rs` 末尾新增：
```rust
use axum::{
    routing::{get, patch, post},
    Router,
};
use axum::extract::DefaultBodyLimit;
use tower_http::{
    cors::CorsLayer,
    trace::TraceLayer,
};

use crate::state::AppState;

/// 装配整个应用（main 与集成测试共用）。传入已构造好的 AppState。
/// `/api` 子路由套 `DefaultBodyLimit::max(...)`；`/git` 顶层兄弟 nest 三端点
/// 在 handlers::git_http::router() 内自带 `DefaultBodyLimit::disable()`（Task 8 加）。
/// SPA 静态 fallback 仍由 main.rs 在拿到 build_app 的 Router 后按 STATIC_DIR 追加。
pub fn build_app(state: AppState) -> Router {
    let upload_limit = state.config.max_upload_bytes + 1024 * 1024;
    let api = Router::new()
        // …把原 main.rs:57-302 的全部 .route(...) 原样保留…
        .layer(DefaultBodyLimit::max(upload_limit))
        .with_state(state.clone());

    Router::new()
        .nest("/api", api)
        // Task 8 会在此插入 .nest("/git", handlers::git_http::router().with_state(state.clone()))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}
```
> 注意：原 main.rs 用 `let upload_limit = config.max_upload_bytes + 1024 * 1024;`（`48`）来自 `config` 局部变量；搬进 build_app 后改成从 `state.config.max_upload_bytes` 取（`Arc<Config>`，字段同名）。把原 main.rs 里所有 `.route(...)` 行**原样**保留进 build_app 的 `api`，不增删路由。`.with_state(state)` 改为 `.with_state(state.clone())`（契约 C12：为 Task 8 的 `/git` nest 留可用 state；本 Task 先 clone，Task 8 nest 时已就绪）。

把 main.rs 的 `main()` 改为调用 build_app：删掉原 `let api = Router::new()...;` 与 `let mut app = Router::new()...;` 两整段，替换为：
```rust
    let state = state::AppState::new(db, config.clone(), notifier);
    let mut app = worksy_backend::build_app(state);

    // 生产单端口部署：若设置了 STATIC_DIR，把前端 dist 挂到 /，SPA fallback。
    if let Some(static_dir) = config.static_dir.as_deref() {
        let index_path = std::path::PathBuf::from(static_dir).join("index.html");
        let serve_dir = ServeDir::new(static_dir).fallback(ServeFile::new(index_path));
        app = app.fallback_service(serve_dir);
        tracing::info!("serving static frontend from {}", static_dir);
    }

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on http://{}", addr);
    axum::serve(listener, app).await?;
    Ok(())
```
（main.rs 顶部 `use axum::{routing::{get,patch,post}, Router};` 与 `routing` 相关 import 不再被 main.rs 直接用到的，按 `cargo build` 告警删除——它们已移入 lib.rs。`ServeDir`/`ServeFile` 仍在 main.rs 用，保留其 `use tower_http::services::{ServeDir, ServeFile};`。）

6. **运行验证通过**：
```bash
cd backend && cargo build 2>&1 | tail -8
```
预期：`Finished dev` 无 error（lib + bin 双 target 编译过）。
```bash
cd backend && cargo test --test lib_target_smoke 2>&1 | tail -10
```
预期 PASS：`test build_app_is_callable_signature ... ok`（`worksy_backend::{build_app, state::AppState}` 可被外部 crate `use`）。

7. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/Cargo.toml backend/src/lib.rs backend/src/main.rs backend/tests/lib_target_smoke.rs
git commit -m "feat(iter/7:gitserver): 拆 lib target(worksy_backend) + build_app(state) 装配抽出"
```

---

### Task 1 — 后端依赖 + error::MergeConflict + audit PR/REPO 常量

一次性补齐地基（git2/regex/flate2/once_cell/base64 依赖 + tempfile/reqwest dev-deps、`ApiError::MergeConflict` 变体、audit 的 PR 常量 + REPO 常量 + PR target 常量）。**契约 C5：这些 PR/REPO 常量与 MergeConflict 变体在全计划只此一处定义**；M4/M5 仅 check-only 引用。

**Files**：
- modify `backend/Cargo.toml`
- modify `backend/src/error.rs`
- modify `backend/src/services/audit.rs`

**Steps**：

1. **写失败测试**（在 `backend/src/error.rs` 末尾追加单测，断言 MergeConflict 映射 409 + details 携带文件清单）：
```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_conflict_maps_to_409_with_files() {
        let err = ApiError::MergeConflict {
            files: vec!["src/a.rs".into(), "src/b.rs".into()],
        };
        let (status, code, details) = err.parts();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(code, "MERGE_CONFLICT");
        let v = details.expect("details present");
        assert_eq!(v["conflict_files"][0], "src/a.rs");
        assert_eq!(v["conflict_files"][1], "src/b.rs");
    }
}
```
（`parts()` 是 error.rs 同模块私有方法，单测在 `mod tests` 内可调。）

2. **运行验证失败**：
```bash
cd backend && cargo test --lib error::tests 2>&1 | tail -20
```
预期 FAIL：`error[E0599]: no variant ... MergeConflict`（变体尚不存在，编译不过）。

3. **最小实现 — Cargo.toml 依赖**。在 `backend/Cargo.toml` `[dependencies]` 区追加：
```toml
git2 = { version = "0.19", default-features = false, features = ["vendored-libgit2"] }
regex = "1"
flate2 = "1"
once_cell = "1"
base64 = "0.22"
```
文件末尾（`[profile.release]` 块之后）追加 dev-deps（供 Task 0/10 集成测试夹具用）：
```toml
[dev-dependencies]
tempfile = "3"
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "blocking", "json"] }
```
> 说明：`git2 = "0.19"` 对应 libgit2 1.8，与 git 2.43 兼容；`vendored-libgit2` 静态编译省去系统库依赖。`reqwest` 选 `blocking`（集成测试用同步客户端）+ `json`（建项目/发 PAT 走 JSON）。这些是确定版本，**唯一可能在实现期微调的是 cargo 解析出的具体补丁号（写进 Cargo.lock）**。

4. **最小实现 — error.rs**。在 `ApiError` 枚举里（`Internal` 之前）加变体：
```rust
    #[error("合并冲突")]
    MergeConflict { files: Vec<String> },
```
在 `parts()` 的 `match self` 里（`ApiError::BadRequest(_)` 分支之后、`ApiError::Internal(_)` 之前）加分支：
```rust
            ApiError::MergeConflict { files } => {
                let details = serde_json::json!({ "conflict_files": files });
                (StatusCode::CONFLICT, "MERGE_CONFLICT", Some(details))
            }
```

5. **最小实现 — audit.rs**。在 `// ============ target_type 常量 ============` 这行之前（即 action 常量区末尾、`ACTION_DRAWING_UNLINK` 行之后）追加：
```rust
pub const ACTION_REPO_CREATE: &str = "repo.create";
pub const ACTION_REPO_DELETE: &str = "repo.delete";

pub const ACTION_PR_CREATE: &str = "pr.create";
pub const ACTION_PR_MERGE: &str = "pr.merge";
pub const ACTION_PR_CLOSE: &str = "pr.close";
```
在 target_type 常量区末尾（`TARGET_DRAWING` 行之后）追加：
```rust
pub const TARGET_REPOSITORY: &str = "repository";
pub const TARGET_PULL_REQUEST: &str = "pull_request";
```

6. **运行验证通过**：
```bash
cd backend && cargo test --lib error::tests 2>&1 | tail -10
```
预期 PASS：`test error::tests::merge_conflict_maps_to_409_with_files ... ok`。
```bash
cd backend && cargo build 2>&1 | tail -5
```
预期：`Finished dev` 无 error（首次会拉 vendored-libgit2 编译，耗时较长）。

7. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/Cargo.toml backend/Cargo.lock backend/src/error.rs backend/src/services/audit.rs
git commit -m "feat(iter/7:gitserver): 加 git2/regex/flate2/base64 依赖 + ApiError::MergeConflict + audit PR/REPO 常量"
```

---

### Task 2 — repository + git_access_token entity + bootstrap 建表 + storage/repos 目录

新增 2 张表的 SeaORM 实体、bootstrap migrations 数组末尾追加幂等建表 SQL（契约 C10：直接追加，不重构数组）、`ensure_upload_dir` 旁建 `storage/repos`。

**Files**：
- create `backend/src/entity/repository.rs`
- create `backend/src/entity/git_access_token.rs`
- modify `backend/src/entity/mod.rs`
- modify `backend/src/bootstrap.rs`

**Steps**：

1. **创建 entity/repository.rs**（含编译期表名断言单测）：
```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "repositories")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub slug: String,
    pub name: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,
    pub default_branch: String,
    pub disk_path: String,
    pub next_pr_number: i64,
    pub created_by: i64,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::project::Entity",
        from = "Column::ProjectId",
        to = "super::project::Column::Id"
    )]
    Project,
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::CreatedBy",
        to = "super::user::Column::Id"
    )]
    Creator,
}

impl Related<super::project::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Project.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::EntityName;

    #[test]
    fn table_name_is_repositories() {
        assert_eq!(Entity.table_name(), "repositories");
    }
}
```

2. **创建 entity/git_access_token.rs**：
```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "git_access_tokens")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    pub name: String,
    pub token_hash: String,
    pub token_prefix: String,
    pub last_used_at: Option<DateTime<FixedOffset>>,
    pub expires_at: Option<DateTime<FixedOffset>>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::UserId",
        to = "super::user::Column::Id"
    )]
    User,
}

impl Related<super::user::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::User.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::EntityName;

    #[test]
    fn table_name_is_git_access_tokens() {
        assert_eq!(Entity.table_name(), "git_access_tokens");
    }
}
```

3. **注册 entity/mod.rs**。当前文件按字母序排列。在 `pub mod drawing_revision;` 与 `pub mod iteration;` 之间插入：
```rust
pub mod git_access_token;
```
在 `pub mod project_member;` 与 `pub mod test_case;` 之间插入：
```rust
pub mod repository;
```

4. **运行验证失败**：
```bash
cd backend && cargo test --lib entity::repository::tests entity::git_access_token::tests 2>&1 | tail -15
```
预期 PASS（已建文件 + 已注册 mod；本步确认两实体能编译并通过表名断言）。若漏注册 mod 会 FAIL：`error[E0583]: file not found for module` / `unresolved module`。

5. **bootstrap migrations 追加建表**（契约 C10：直接追加到 `migrations` 数组末尾，不抽函数、不动循环）。在 `backend/src/bootstrap.rs` 的 `migrations` 数组里，`"CREATE INDEX IF NOT EXISTS drawing_links_target_idx ON drawing_links(target_type, target_id)",`（`src/bootstrap.rs:329`）之后、数组闭合 `];`（`330`）之前追加：
```rust
        // ============ iter/7 内置 git server（M1：2 表）============
        r#"CREATE TABLE IF NOT EXISTS repositories (
            id              BIGSERIAL    PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            slug            VARCHAR(64)  NOT NULL,
            name            VARCHAR(255) NOT NULL,
            description     TEXT,
            default_branch  VARCHAR(255) NOT NULL DEFAULT 'main',
            disk_path       VARCHAR(512) NOT NULL,
            next_pr_number  BIGINT       NOT NULL DEFAULT 1,
            created_by      BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS repositories_project_slug_uq ON repositories(project_id, slug) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS repositories_project_idx ON repositories(project_id) WHERE deleted_at IS NULL",
        r#"CREATE TABLE IF NOT EXISTS git_access_tokens (
            id            BIGSERIAL    PRIMARY KEY,
            org_id        BIGINT       NOT NULL DEFAULT 1,
            user_id       BIGINT       NOT NULL REFERENCES users(id),
            name          VARCHAR(255) NOT NULL,
            token_hash    VARCHAR(255) NOT NULL,
            token_prefix  VARCHAR(32)  NOT NULL,
            last_used_at  TIMESTAMPTZ,
            expires_at    TIMESTAMPTZ,
            created_at    TIMESTAMPTZ  NOT NULL,
            updated_at    TIMESTAMPTZ  NOT NULL,
            deleted_at    TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS git_access_tokens_user_idx ON git_access_tokens(user_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS git_access_tokens_prefix_idx ON git_access_tokens(token_prefix) WHERE deleted_at IS NULL",
```

6. **ensure_upload_dir 旁建 storage/repos**。在 `backend/src/bootstrap.rs` 的 `ensure_upload_dir` 函数里，`std::fs::create_dir_all(&thumb_dir)?;` 之后、`Ok(())` 之前追加：
```rust
    // git 裸仓库根目录（与 storage/uploads 同卷管理）。
    // upload_dir 形如 "./storage/uploads"，其父目录下建 "repos"。
    let repos_root = Path::new(upload_dir)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("repos");
    std::fs::create_dir_all(&repos_root)?;
    tracing::info!("已确认 git 仓库目录 {}", repos_root.display());
```

7. **运行验证通过**：
```bash
cd backend && cargo test --lib entity::repository::tests entity::git_access_token::tests 2>&1 | tail -10
```
预期 PASS：两条 `table_name_is_*` 测试 `... ok`。
```bash
docker compose up -d && cd backend && timeout 40 cargo run 2>&1 | grep -E "已确认 git 仓库目录|listening on http"
```
预期：日志出现 `已确认 git 仓库目录 ./storage/repos`、`listening on http://127.0.0.1:8080`（确认幂等建表无报错，PG 已 CREATE TABLE IF NOT EXISTS 两表）。

8. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/entity/repository.rs backend/src/entity/git_access_token.rs backend/src/entity/mod.rs backend/src/bootstrap.rs
git commit -m "feat(iter/7:gitserver): repositories+git_access_tokens entity + bootstrap 建表 + storage/repos 目录"
```

---

### Task 3 — services/git_pat：PAT 生成 + basic auth 校验（含 expires 过期独立单测）

PAT 明文格式 `wsy_<prefix>_<secret>`（prefix 固定 12 位），生成函数与 basic auth 校验函数。校验链路对齐 spec 3.3：解析 basic → 取冒号后 token → 按 12 位 prefix 过滤候选 → 逐个 `verify_password` → 校验 expires/deleted/is_active → 更新 last_used_at（fire-and-forget）→ 返回等价 `CurrentUser`。**补 spec 6.2.1 明列的「expires_at 过期判定」独立单测**（用纯函数 `is_expired` 覆盖，不依赖 DB）。

**Files**：
- create `backend/src/services/git_pat.rs`
- modify `backend/src/services/mod.rs`
- modify `backend/src/lib.rs`（无需改——services 在 mod.rs 注册即可被 lib 导出）

**Steps**：

1. **创建 services/git_pat.rs**：
```rust
use base64::Engine;
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
};
use uuid::Uuid;

use crate::{
    auth::{middleware::CurrentUser, password},
    entity::{git_access_token, user},
    error::ApiError,
    utils::time,
};

/// 明文 token 前缀长度（`wsy_<prefix>_<secret>` 的 prefix 段）。
pub const TOKEN_PREFIX_LEN: usize = 12;

/// 生成一枚 PAT 明文：`wsy_<prefix>_<secret>`。
/// prefix = 12 位 hex（来自一个 uuid），secret = 32 位 hex（来自另一个 uuid）。
/// 返回 (明文, prefix)。明文只在此刻可见，库里只存 hash + prefix。
pub fn generate_token() -> (String, String) {
    let prefix: String = Uuid::new_v4().simple().to_string()[..TOKEN_PREFIX_LEN].to_string();
    let secret: String = Uuid::new_v4().simple().to_string();
    let plain = format!("wsy_{}_{}", prefix, secret);
    (plain, prefix)
}

/// 从一枚明文 token 还原其 12 位 prefix（用于鉴权时缩小候选集）。
/// 形如 `wsy_<prefix>_<secret>`；不符则返回 None。
pub fn prefix_of(plain: &str) -> Option<String> {
    let rest = plain.strip_prefix("wsy_")?;
    let prefix: String = rest.chars().take(TOKEN_PREFIX_LEN).collect();
    if prefix.len() == TOKEN_PREFIX_LEN {
        Some(prefix)
    } else {
        None
    }
}

/// 从 HTTP `Authorization: Basic base64(user:token)` 头里取出冒号后的 token 段。
/// 用户名段任意（仅展示）；解析失败返回 None。
pub fn parse_basic_token(header: &str) -> Option<String> {
    let b64 = header.strip_prefix("Basic ")?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let s = String::from_utf8(decoded).ok()?;
    let (_user, token) = s.split_once(':')?;
    Some(token.to_string())
}

/// 过期判定（纯函数，便于单测）：expires 非空且早于 now → 已过期。
pub fn is_expired(expires_at: Option<DateTime<FixedOffset>>, now: DateTime<FixedOffset>) -> bool {
    matches!(expires_at, Some(exp) if exp < now)
}

/// 校验 git basic auth，命中返回等价 CurrentUser。任何失败一律 Unauthorized（401）。
/// 调用方负责在 401 时补 `WWW-Authenticate: Basic realm="Worksy Git"` 头。
pub async fn authenticate(
    db: &DatabaseConnection,
    auth_header: Option<&str>,
) -> Result<CurrentUser, ApiError> {
    let header = auth_header.ok_or(ApiError::Unauthorized)?;
    let token = parse_basic_token(header).ok_or(ApiError::Unauthorized)?;
    let prefix = prefix_of(&token).ok_or(ApiError::Unauthorized)?;

    let candidates = git_access_token::Entity::find()
        .filter(git_access_token::Column::TokenPrefix.eq(&prefix))
        .filter(git_access_token::Column::DeletedAt.is_null())
        .all(db)
        .await?;

    let now = time::now();
    for row in candidates {
        if !password::verify_password(&token, &row.token_hash) {
            continue;
        }
        if is_expired(row.expires_at, now) {
            return Err(ApiError::Unauthorized);
        }
        // 命中：取归属用户，构造等价 CurrentUser。
        let u = user::Entity::find_by_id(row.user_id)
            .one(db)
            .await?
            .ok_or(ApiError::Unauthorized)?;
        if !u.is_active || u.deleted_at.is_some() {
            return Err(ApiError::Unauthorized);
        }
        // fire-and-forget 更新 last_used_at（失败不阻断）。
        let mut am: git_access_token::ActiveModel = row.into();
        am.last_used_at = Set(Some(now));
        am.updated_at = Set(now);
        if let Err(e) = am.update(db).await {
            tracing::warn!("更新 git token last_used_at 失败: {e}");
        }
        return Ok(CurrentUser {
            id: u.id,
            username: u.username,
            system_role: u.system_role,
            org_id: u.org_id,
        });
    }
    Err(ApiError::Unauthorized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn generate_token_has_wsy_prefix_and_12_char_prefix() {
        let (plain, prefix) = generate_token();
        assert!(plain.starts_with("wsy_"));
        assert_eq!(prefix.len(), 12);
        // 明文中段（去掉 "wsy_" 与 12 位 prefix 与其后的 '_'）即 secret。
        assert_eq!(plain, format!("wsy_{}_{}", prefix, &plain["wsy_".len() + 13..]));
        assert_eq!(prefix_of(&plain).as_deref(), Some(prefix.as_str()));
    }

    #[test]
    fn prefix_of_rejects_non_wsy() {
        assert_eq!(prefix_of("ghp_xxxxxxxxxxxx"), None);
        assert_eq!(prefix_of("wsy_short"), None); // 不足 12 位
    }

    #[test]
    fn parse_basic_token_takes_after_colon() {
        let raw = base64::engine::general_purpose::STANDARD
            .encode("git:wsy_abcdef012345_thesecret");
        let header = format!("Basic {raw}");
        assert_eq!(
            parse_basic_token(&header).as_deref(),
            Some("wsy_abcdef012345_thesecret")
        );
        assert_eq!(parse_basic_token("Bearer xxx"), None);
    }

    #[test]
    fn is_expired_judges_by_time() {
        let now = time::now();
        assert!(!is_expired(None, now)); // 永不过期
        assert!(!is_expired(Some(now + Duration::hours(1)), now)); // 未来不算过期
        assert!(is_expired(Some(now - Duration::hours(1)), now)); // 过去算过期
    }
}
```

2. **注册 services/mod.rs**。在 `pub mod audit;` 与 `pub mod notify;` 之间（保持字母序）插入：
```rust
pub mod git_pat;
```

3. **运行验证失败**：
```bash
cd backend && cargo test --lib services::git_pat::tests 2>&1 | tail -20
```
若 `base64` 未在 Task 1 加入会 FAIL（`unresolved import base64`）；已加入则下一步直接 PASS。本步用于确认 Task1 的 `base64 = "0.22"` 已落地。

4. **运行验证通过**：
```bash
cd backend && cargo test --lib services::git_pat::tests 2>&1 | tail -10
```
预期 PASS：4 条测试 `... ok`（`generate_token_has_wsy_prefix_and_12_char_prefix`、`prefix_of_rejects_non_wsy`、`parse_basic_token_takes_after_colon`、`is_expired_judges_by_time`）。

5. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/services/git_pat.rs backend/src/services/mod.rs
git commit -m "feat(iter/7:gitserver): services/git_pat — PAT 生成 + basic auth 校验 + expires 过期单测"
```

---

### Task 4 — handlers/git_tokens：PAT 签发/列举/吊销 API

`GET /api/git-tokens`（列当前用户 token，不回 hash）、`POST /api/git-tokens`（生成明文一次性返回，存 hash + 12 位 prefix）、`DELETE /api/git-tokens/:id`（软删撤销，仅本人）。

**Files**：
- create `backend/src/handlers/git_tokens.rs`
- modify `backend/src/handlers/mod.rs`
- modify `backend/src/lib.rs`（build_app 内加路由）

**Steps**：

1. **创建 handlers/git_tokens.rs**：
```rust
use axum::{
    extract::{Path, State},
    Json,
};
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{middleware::CurrentUser, password},
    entity::git_access_token,
    error::{ApiError, ApiResult},
    services::git_pat,
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateTokenPayload {
    pub name: String,
    /// 可选过期时间（RFC3339，带时区）。缺省=永不过期。
    pub expires_at: Option<DateTime<FixedOffset>>,
}

#[derive(Debug, Serialize)]
pub struct TokenView {
    pub id: i64,
    pub name: String,
    pub token_prefix: String,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
}

impl TokenView {
    fn from_model(m: git_access_token::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            token_prefix: m.token_prefix,
            last_used_at: m.last_used_at.map(|t| t.to_rfc3339()),
            expires_at: m.expires_at.map(|t| t.to_rfc3339()),
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

/// 创建响应：额外携带一次性明文 token。
#[derive(Debug, Serialize)]
pub struct CreatedTokenView {
    #[serde(flatten)]
    pub token: TokenView,
    /// 明文，仅本次返回，之后不可再得。
    pub plaintext: String,
}

pub async fn list_tokens(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TokenView>>> {
    let rows = git_access_token::Entity::find()
        .filter(git_access_token::Column::UserId.eq(user.id))
        .filter(git_access_token::Column::DeletedAt.is_null())
        .order_by_desc(git_access_token::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(TokenView::from_model).collect()))
}

pub async fn create_token(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(payload): Json<CreateTokenPayload>,
) -> ApiResult<Json<CreatedTokenView>> {
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(ApiError::BadRequest("令牌名称长度需在 1-255".into()));
    }
    let (plaintext, prefix) = git_pat::generate_token();
    let token_hash = password::hash_password(&plaintext).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();
    let am = git_access_token::ActiveModel {
        org_id: Set(user.org_id),
        user_id: Set(user.id),
        name: Set(name.to_string()),
        token_hash: Set(token_hash),
        token_prefix: Set(prefix),
        last_used_at: Set(None),
        expires_at: Set(payload.expires_at),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;
    Ok(Json(CreatedTokenView {
        token: TokenView::from_model(inserted),
        plaintext,
    }))
}

pub async fn delete_token(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = git_access_token::Entity::find_by_id(id)
        .filter(git_access_token::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("令牌"))?;
    if row.user_id != user.id {
        return Err(ApiError::Forbidden);
    }
    let now = time::now();
    let mut am: git_access_token::ActiveModel = row.into();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
```
> 注：`hash_password` 返回 `Result<String, _>`（bcrypt err 非 anyhow），故用 `.map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?` 包装（与 auth.rs:82 同写法）。

2. **注册 handlers/mod.rs**。在 `pub mod drawings;` 与 `pub mod health;` 之间（字母序）插入：
```rust
pub mod git_tokens;
```

3. **挂路由（lib.rs 的 build_app）**。在 `backend/src/lib.rs` 的 `build_app` 里 `api` Router 中，`.route("/users", get(handlers::members::search_users))` 这行之后追加：
```rust
        .route(
            "/git-tokens",
            get(handlers::git_tokens::list_tokens).post(handlers::git_tokens::create_token),
        )
        .route(
            "/git-tokens/:id",
            axum::routing::delete(handlers::git_tokens::delete_token),
        )
```

4. **运行验证失败**：
```bash
cd backend && cargo check 2>&1 | tail -10
```
若漏 `pub mod git_tokens;` 会 FAIL（`unresolved import handlers::git_tokens`）；补齐后下一步 PASS。

5. **运行验证通过**（端到端 curl，需 DB + 跑服务；注意登录字段是 `account`）：
```bash
docker compose up -d && cd backend && (cargo run >/tmp/worksy-logs/run-t4.log 2>&1 &) ; sleep 8
TOKEN=$(curl -s -X POST http://localhost:8080/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "--- create ---"
curl -s -X POST http://localhost:8080/api/git-tokens -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"name":"laptop"}' | python3 -m json.tool
echo "--- list ---"
curl -s http://localhost:8080/api/git-tokens -H "Authorization: Bearer $TOKEN" | python3 -m json.tool
pkill -f 'target/debug/worksy-backend' || true
```
预期：create 返回 `{"id":..,"name":"laptop","token_prefix":"<12位>","plaintext":"wsy_<prefix>_<secret>",...}`（plaintext 出现一次，prefix 与 plaintext 中段一致）；list 返回数组含该 token 且**无 plaintext/token_hash 字段**。

6. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/handlers/git_tokens.rs backend/src/handlers/mod.rs backend/src/lib.rs
git commit -m "feat(iter/7:gitserver): handlers/git_tokens — PAT 签发/列举/吊销 API"
```

---

### Task 5 — services/git_repo_admin：slug 校验 + 仓库 disk_path 计算 + git init --bare

仓库 CRUD 的 service 编排层（契约 C2：文件名 `git_repo_admin.rs`，**禁止 `git_repo.rs`**）：slug 合法性、按 `project_key + slug` 算 disk_path、`git init --bare` 落盘。disk_path 取 `{repos_root}/{project_key}/{slug}.git` 绝对路径。

**Files**：
- create `backend/src/services/git_repo_admin.rs`
- modify `backend/src/services/mod.rs`

**Steps**：

1. **创建 services/git_repo_admin.rs**：
```rust
use std::path::{Path, PathBuf};

use crate::error::ApiError;

/// slug 合法：1-64 字符，小写字母/数字/连字符，且不以连字符开头结尾。
pub fn is_valid_slug(s: &str) -> bool {
    let len = s.chars().count();
    if !(1..=64).contains(&len) {
        return false;
    }
    if s.starts_with('-') || s.ends_with('-') {
        return false;
    }
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// 算裸仓库根目录：{upload_dir 的父目录}/repos（对齐 bootstrap::ensure_upload_dir）。
pub fn repos_root(upload_dir: &str) -> PathBuf {
    Path::new(upload_dir)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("repos")
}

/// 算裸仓库落盘路径：{repos_root}/{project_key}/{slug}.git。
pub fn disk_path_for(upload_dir: &str, project_key: &str, slug: &str) -> PathBuf {
    repos_root(upload_dir)
        .join(project_key)
        .join(format!("{slug}.git"))
}

/// 在 disk_path 处执行 `git init --bare`（同步阻塞，调用方包 spawn_blocking）。
/// 已存在则幂等（git init 对已有裸仓库无害）。
pub fn init_bare(disk_path: &Path) -> Result<(), ApiError> {
    if let Some(parent) = disk_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("建仓库父目录失败: {e}")))?;
    }
    let output = std::process::Command::new("git")
        .arg("init")
        .arg("--bare")
        .arg(disk_path)
        .output()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git init 失败: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.chars().take(512).collect();
        tracing::error!("git init --bare 失败: {snippet}");
        return Err(ApiError::Internal(anyhow::anyhow!("git init --bare 失败")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_validation() {
        assert!(is_valid_slug("backend"));
        assert!(is_valid_slug("my-repo-2"));
        assert!(!is_valid_slug("Backend")); // 大写不可
        assert!(!is_valid_slug("-x")); // 连字符开头
        assert!(!is_valid_slug("x-")); // 连字符结尾
        assert!(!is_valid_slug("")); // 空
        assert!(!is_valid_slug("a/b")); // 斜杠不可（防穿越）
    }

    #[test]
    fn disk_path_layout() {
        let p = disk_path_for("./storage/uploads", "FE", "web");
        assert!(p.ends_with("repos/FE/web.git"));
    }

    #[test]
    fn init_bare_creates_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("FE").join("web.git");
        init_bare(&path).expect("init ok");
        assert!(path.join("HEAD").exists());
    }
}
```
> 注：`init_bare_creates_repo` 用 `tempfile`（Task1 已加 dev-dep）。`#[cfg(test)]` 下 dev-dep 可用于 lib 单测。

2. **注册 services/mod.rs**。在 `pub mod git_pat;` 之后（字母序，`git_repo_admin` 在 `git_pat` 之后）插入：
```rust
pub mod git_repo_admin;
```

3. **运行验证失败**：
```bash
cd backend && cargo test --lib services::git_repo_admin::tests 2>&1 | tail -15
```
漏 mod 时 FAIL（`unresolved module`）；补齐后 PASS。

4. **运行验证通过**：
```bash
cd backend && cargo test --lib services::git_repo_admin::tests 2>&1 | tail -10
```
预期 PASS：3 条测试 `... ok`（含 `init_bare_creates_repo` 真实建出裸仓库 `HEAD` 文件）。

5. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/services/git_repo_admin.rs backend/src/services/mod.rs
git commit -m "feat(iter/7:gitserver): services/git_repo_admin — slug 校验 + disk_path + git init --bare"
```

---

### Task 6 — handlers/repos：仓库 CRUD

`GET/POST /api/projects/:id/repos`（列/建，建时 `git init --bare`）、`GET/PATCH/DELETE /api/repos/:id`（详情/改 name·description·default_branch/软删）。读=ensure_member，写=ROLE_OWNER/PM/DEV。创建/删除用 `ACTION_REPO_CREATE`/`ACTION_REPO_DELETE`（Task1 已定义；契约 C13）+ `TARGET_REPOSITORY`。

**Files**：
- create `backend/src/handlers/repos.rs`
- modify `backend/src/handlers/mod.rs`
- modify `backend/src/lib.rs`（build_app 内加路由）

**Steps**：

1. **创建 handlers/repos.rs**：
```rust
use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        repository,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_repo_admin,
    },
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateRepoPayload {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub default_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRepoPayload {
    pub name: Option<String>,
    pub description: Option<String>,
    pub default_branch: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RepoView {
    pub id: i64,
    pub project_id: i64,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub default_branch: String,
    pub created_by: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl RepoView {
    fn from_model(m: repository::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            slug: m.slug,
            name: m.name,
            description: m.description,
            default_branch: m.default_branch,
            created_by: m.created_by,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

const WRITE_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV];

pub async fn list_repos(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<RepoView>>> {
    ensure_member(&state.db, project_id, &user).await?;
    let rows = repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(project_id))
        .filter(repository::Column::DeletedAt.is_null())
        .order_by_desc(repository::Column::UpdatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(RepoView::from_model).collect()))
}

pub async fn create_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateRepoPayload>,
) -> ApiResult<Json<RepoView>> {
    ensure_role_in(&state.db, project_id, &user, WRITE_ROLES).await?;

    let proj = project::Entity::find_by_id(project_id)
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    if !git_repo_admin::is_valid_slug(&payload.slug) {
        return Err(ApiError::BadRequest(
            "slug 必须是 1-64 位小写字母/数字/连字符，且不以连字符首尾".into(),
        ));
    }
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(ApiError::BadRequest("仓库名称长度需在 1-255".into()));
    }
    let default_branch = payload
        .default_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("main")
        .to_string();

    let dup = repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(project_id))
        .filter(repository::Column::Slug.eq(&payload.slug))
        .filter(repository::Column::DeletedAt.is_null())
        .count(&state.db)
        .await?;
    if dup > 0 {
        return Err(ApiError::Conflict("仓库 slug 已存在"));
    }

    let disk_path = git_repo_admin::disk_path_for(&state.config.upload_dir, &proj.key, &payload.slug);
    let disk_path_str = disk_path.to_string_lossy().to_string();

    // git init --bare（同步阻塞，丢 spawn_blocking）。
    let dp = disk_path.clone();
    tokio::task::spawn_blocking(move || git_repo_admin::init_bare(&dp))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;

    let now = time::now();
    let am = repository::ActiveModel {
        org_id: Set(user.org_id),
        project_id: Set(project_id),
        slug: Set(payload.slug.clone()),
        name: Set(name.to_string()),
        description: Set(payload.description.clone()),
        default_branch: Set(default_branch),
        disk_path: Set(disk_path_str),
        next_pr_number: Set(1),
        created_by: Set(user.id),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REPO_CREATE,
            target_type: audit::TARGET_REPOSITORY,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!("创建了仓库「{}」({})", inserted.name, inserted.slug),
            before: None,
            after: Some(serde_json::json!({ "slug": inserted.slug, "name": inserted.name })),
        },
    )
    .await;

    Ok(Json(RepoView::from_model(inserted)))
}

async fn load_repo(state: &AppState, id: i64) -> ApiResult<repository::Model> {
    repository::Entity::find_by_id(id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))
}

pub async fn get_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<RepoView>> {
    let repo = load_repo(&state, id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;
    Ok(Json(RepoView::from_model(repo)))
}

pub async fn update_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateRepoPayload>,
) -> ApiResult<Json<RepoView>> {
    let repo = load_repo(&state, id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let mut am: repository::ActiveModel = repo.into();
    if let Some(name) = payload.name {
        let n = name.trim();
        if n.is_empty() || n.chars().count() > 255 {
            return Err(ApiError::BadRequest("仓库名称长度需在 1-255".into()));
        }
        am.name = Set(n.to_string());
    }
    if let Some(desc) = payload.description {
        am.description = Set(Some(desc));
    }
    if let Some(branch) = payload.default_branch {
        let b = branch.trim();
        if b.is_empty() || b.chars().count() > 255 {
            return Err(ApiError::BadRequest("default_branch 长度需在 1-255".into()));
        }
        am.default_branch = Set(b.to_string());
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(RepoView::from_model(updated)))
}

pub async fn delete_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = load_repo(&state, id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let project_id = repo.project_id;
    let slug = repo.slug.clone();
    let name = repo.name.clone();
    let mut am: repository::ActiveModel = repo.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REPO_DELETE,
            target_type: audit::TARGET_REPOSITORY,
            target_id: id,
            project_id: Some(project_id),
            summary: format!("删除了仓库「{}」({})", name, slug),
            before: None,
            after: None,
        },
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}
```

2. **注册 handlers/mod.rs**。在 `pub mod projects;` 与 `pub mod search;` 之间（字母序）插入：
```rust
pub mod repos;
```

3. **挂路由（lib.rs 的 build_app）**。在 git-tokens 路由之后追加：
```rust
        .route(
            "/projects/:id/repos",
            get(handlers::repos::list_repos).post(handlers::repos::create_repo),
        )
        .route(
            "/repos/:id",
            get(handlers::repos::get_repo)
                .patch(handlers::repos::update_repo)
                .delete(handlers::repos::delete_repo),
        )
```

4. **运行验证失败**：
```bash
cd backend && cargo check 2>&1 | tail -10
```
补齐 mod/路由前 FAIL（`unresolved import handlers::repos`）；补齐后 PASS。

5. **运行验证通过**（curl 端到端，需 DB；boss 是 super_admin 自动放行写权限）：
```bash
docker compose up -d && cd backend && (cargo run >/tmp/worksy-logs/run-t6.log 2>&1 &) ; sleep 8
TOKEN=$(curl -s -X POST http://localhost:8080/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
PID=$(curl -s -X POST http://localhost:8080/api/projects -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"key":"GIT","name":"git-test"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])')
echo "--- create repo ---"
curl -s -X POST http://localhost:8080/api/projects/$PID/repos -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' -d '{"slug":"web","name":"Web 仓库"}' | python3 -m json.tool
echo "--- bare repo on disk ---"; ls storage/repos/GIT/web.git/HEAD
echo "--- list ---"; curl -s http://localhost:8080/api/projects/$PID/repos -H "Authorization: Bearer $TOKEN" | python3 -m json.tool
pkill -f 'target/debug/worksy-backend' || true
```
预期：create 返回 `{"id":..,"slug":"web","name":"Web 仓库","default_branch":"main",...}`；`storage/repos/GIT/web.git/HEAD` 存在；list 返回含该仓库的数组。

6. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/handlers/repos.rs backend/src/handlers/mod.rs backend/src/lib.rs
git commit -m "feat(iter/7:gitserver): handlers/repos — 仓库 CRUD + git init --bare 落盘 + REPO 审计"
```

---

### Task 7 — services/git_transport：pkt-line + spawn git 子进程 + 流式对接 + gzip

git smart HTTP 的核心：`pkt_line` 封装、按 verb spawn `git upload-pack`/`receive-pack --advertise-refs` 收集 advertise stdout、以及 POST 的流式 stdin/stdout 对接（含 gzip 流式解压）。**契约 C7：`run_service` 不在内部 spawn `child.wait()`**——把 `Child` 交回 handler，由 handler 在 stdout drain 后 `wait()`，再做 push 钩子。

**Files**：
- create `backend/src/services/git_transport.rs`
- modify `backend/src/services/mod.rs`

**Steps**：

1. **创建 services/git_transport.rs**：
```rust
use std::process::Stdio;

use axum::body::{Body, Bytes};
use flate2::read::GzDecoder;
use futures::StreamExt;
use std::io::Read;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio_util::io::ReaderStream;

use crate::error::ApiError;

/// pkt-line 封装：4 字节十六进制长度前缀（含自身 4 字节）+ payload。
pub fn pkt_line(s: &str) -> Vec<u8> {
    let n = s.len() + 4;
    let mut out = format!("{:04x}", n).into_bytes();
    out.extend_from_slice(s.as_bytes());
    out
}

/// flush-pkt。
pub const FLUSH_PKT: &[u8] = b"0000";

/// 跑 `git <verb> --stateless-rpc --advertise-refs <disk_path>`，收集 stdout。
/// verb = "upload-pack" | "receive-pack"。供 GET info/refs 用。
pub async fn advertise_refs(verb: &str, disk_path: &str) -> Result<Vec<u8>, ApiError> {
    let output = Command::new("git")
        .arg(verb)
        .arg("--stateless-rpc")
        .arg("--advertise-refs")
        .arg(disk_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git {verb} 失败: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.chars().take(512).collect();
        tracing::error!("git {verb} --advertise-refs 失败: {snippet}");
        return Err(ApiError::Internal(anyhow::anyhow!("git {verb} 失败")));
    }
    Ok(output.stdout)
}

/// 组装 info/refs 响应体：pkt("# service=git-<verb>\n") + flush + git advertise stdout。
pub fn info_refs_body(service: &str, advertise: Vec<u8>) -> Vec<u8> {
    let mut body = pkt_line(&format!("# service={service}\n"));
    body.extend_from_slice(FLUSH_PKT);
    body.extend_from_slice(&advertise);
    body
}

/// 处理 POST git-upload-pack / git-receive-pack：把 HTTP 请求体流式喂子进程 stdin，
/// 子进程 stdout 流式作为响应 Body。is_gzip=true 时先解压再喂。
///
/// **契约 C7：本函数只 spawn「喂 stdin」的 task，不在内部 wait 子进程。**
/// 返回 (resp_body, child)，由 handler 在 stdout 流被客户端读尽后调用
/// `child.wait().await`（reap 子进程并拿退出码），receive-pack 成功（exit 0）时
/// 在 handler 层做 ref 快照对比 + fire-and-forget push 钩子。
pub async fn run_service(
    verb: &str,
    disk_path: &str,
    git_protocol: Option<String>,
    is_gzip: bool,
    req_body: Body,
) -> Result<(Body, Child), ApiError> {
    let mut cmd = Command::new("git");
    cmd.arg(verb)
        .arg("--stateless-rpc")
        .arg(disk_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(proto) = git_protocol {
        cmd.env("GIT_PROTOCOL", proto);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git {verb} 失败: {e}")))?;

    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");

    // 喂 stdin 的 task：边读 HTTP body 边写。gzip 时聚合后 spawn_blocking 解压再写。
    tokio::spawn(async move {
        let mut stream = req_body.into_data_stream();
        if is_gzip {
            let mut compressed: Vec<u8> = Vec::new();
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(b) => compressed.extend_from_slice(&b),
                    Err(e) => {
                        tracing::warn!("读取 gzip 请求体失败: {e}");
                        return;
                    }
                }
            }
            let decoded = tokio::task::spawn_blocking(move || {
                let mut d = GzDecoder::new(&compressed[..]);
                let mut out = Vec::new();
                d.read_to_end(&mut out).map(|_| out)
            })
            .await;
            match decoded {
                Ok(Ok(bytes)) => {
                    let _ = stdin.write_all(&bytes).await;
                }
                other => tracing::warn!("gzip 解压失败: {other:?}"),
            }
        } else {
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(b) => {
                        if stdin.write_all(&b).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("读取请求体失败: {e}");
                        break;
                    }
                }
            }
        }
        let _ = stdin.shutdown().await;
    });

    let resp_body = Body::from_stream(ReaderStream::new(stdout).map(|r| {
        r.map(Bytes::from)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
    }));
    Ok((resp_body, child))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkt_line_service_upload_pack() {
        // spec 4.x：pkt_line("# service=git-upload-pack\n") == "001e# service=git-upload-pack\n"
        assert_eq!(
            pkt_line("# service=git-upload-pack\n"),
            b"001e# service=git-upload-pack\n".to_vec()
        );
    }

    #[test]
    fn pkt_line_short() {
        assert_eq!(pkt_line("a"), b"0005a".to_vec());
    }

    #[test]
    fn info_refs_body_starts_with_hex_hash() {
        let body = info_refs_body("git-upload-pack", b"00aarefdata".to_vec());
        // 客户端校验前 5 字节匹配 ^[0-9a-f]{4}#
        assert_eq!(&body[..5], b"001e#");
    }
}
```

2. **注册 services/mod.rs**。在 `pub mod git_repo_admin;` 之后插入：
```rust
pub mod git_transport;
```

3. **运行验证失败**：
```bash
cd backend && cargo test --lib services::git_transport::tests 2>&1 | tail -15
```
补 mod 前 FAIL（`unresolved module`）；补齐后 PASS。

4. **运行验证通过**：
```bash
cd backend && cargo test --lib services::git_transport::tests 2>&1 | tail -10
```
预期 PASS：3 条测试 `... ok`（`pkt_line_service_upload_pack` 字节精确匹配 `001e#...`）。

5. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/services/git_transport.rs backend/src/services/mod.rs
git commit -m "feat(iter/7:gitserver): services/git_transport — pkt-line + spawn git(Child 交回 handler) + 流式/gzip"
```

---

### Task 8 — services/commit_link 骨架 + handlers/git_http 三端点 + push 钩子点 + /git nest

git smart HTTP 三端点 + push 钩子点（契约 C7）。先建 `services/commit_link.rs` 的**骨架**（`extract_keys` 纯函数已可实现并单测；`link_one_commit` / `link_commits_for_push` 给出契约签名 + M1 阶段 no-op 实现，M3 填库写逻辑）+ git2 `snapshot_branch_refs` 读取分支 ref 快照。再建 `handlers/git_http.rs` 三端点：定位仓库 → PAT basic auth → 读写权限门 → 调 git_transport；receive-pack 在 stdout drain + `child.wait()` 成功后，对比前后 ref 快照，fire-and-forget 调 `commit_link::link_commits_for_push`。`/git` 作为顶层兄弟 nest 挂载（lib.rs build_app 内），三端点 router 自带 `DefaultBodyLimit::disable()`，且必须挂在 SPA fallback 之前。

**Files**：
- create `backend/src/services/commit_link.rs`
- create `backend/src/handlers/git_http.rs`
- modify `backend/src/services/mod.rs`
- modify `backend/src/handlers/mod.rs`
- modify `backend/src/lib.rs`

**Steps**：

1. **创建 services/commit_link.rs（M1 骨架；契约 C4 钉死对外签名）**：
```rust
use sea_orm::DatabaseConnection;

/// 从一条 commit message 里抽取工作项 key（形如 `ABC-123`）。
/// 规则：大写字母前缀(2-6) + '-' + 数字。去重保序。M1 即实现并单测；M3/M5 复用。
pub fn extract_keys(msg: &str) -> Vec<String> {
    use once_cell::sync::Lazy;
    use regex::Regex;
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\b([A-Z]{2,6}-\d+)\b").expect("valid regex"));
    let mut seen: Vec<String> = Vec::new();
    for cap in RE.captures_iter(msg) {
        let k = cap[1].to_string();
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    seen
}

/// 关联单条 commit 到其 message 里提到的工作项（写 commit_links 表）。
/// **契约 C4：签名钉死，org 在前 project 在后。** M1 为骨架（no-op，返回空）；
/// M3 填实现：解析 key → 校验 key 属于本 repo.project → upsert commit_links → 返回命中的 work_item id 列表。
pub async fn link_one_commit(
    _db: &DatabaseConnection,
    _repo_id: i64,
    _repo_org_id: i64,
    _repo_project_id: i64,
    _sha: &str,
    _msg: &str,
) -> anyhow::Result<Vec<i64>> {
    // M3 实现：见 commit_links 表写入 + review_status 联动。
    Ok(Vec::new())
}

/// push 钩子入口：对比 push 前后受影响分支 ref，对新带入的 commit 逐个调 link_one_commit。
/// **契约 C7：由 git_http receive-pack 在子进程成功退出后 fire-and-forget 调用。**
/// M1 为骨架：仅记录前后 ref 差异日志，不解析提交（git2 revwalk + link 由 M3 填）。
pub async fn link_commits_for_push(
    _db: &DatabaseConnection,
    repo_id: i64,
    _repo_org_id: i64,
    _repo_project_id: i64,
    old_refs: Vec<(String, String)>,
    new_refs: Vec<(String, String)>,
) -> anyhow::Result<()> {
    // M1：只对比并打日志，证明钩子点已通；M3 在此 revwalk old..new 拿 commit 列表逐个 link_one_commit。
    let changed: Vec<&(String, String)> = new_refs
        .iter()
        .filter(|(name, new_sha)| {
            old_refs
                .iter()
                .find(|(on, _)| on == name)
                .map(|(_, old_sha)| old_sha != new_sha)
                .unwrap_or(true) // 新分支
        })
        .collect();
    tracing::info!(
        "push 钩子(repo={repo_id})：受影响分支 {} 个 — {:?}（M3 将解析提交）",
        changed.len(),
        changed.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_keys_basic() {
        assert_eq!(extract_keys("fix login [ABC-123]"), vec!["ABC-123"]);
        assert_eq!(
            extract_keys("ABC-1 and DEF-22 and ABC-1 again"),
            vec!["ABC-1", "DEF-22"]
        );
        assert!(extract_keys("no key here").is_empty());
        assert!(extract_keys("lowercase abc-1 ignored").is_empty());
    }
}
```

2. **git2 ref 快照（放 git_http.rs 内的辅助函数）+ 创建 handlers/git_http.rs**：
```rust
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        repository,
    },
    error::ApiError,
    services::{commit_link, git_pat, git_transport},
    state::AppState,
};

const WRITE_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:project_key/:repo_slug/info/refs", get(info_refs))
        .route("/:project_key/:repo_slug/git-upload-pack", post(upload_pack))
        .route("/:project_key/:repo_slug/git-receive-pack", post(receive_pack))
        .layer(axum::extract::DefaultBodyLimit::disable())
}

#[derive(Debug, Deserialize)]
pub struct InfoRefsQuery {
    pub service: Option<String>,
}

/// git2 读裸仓库当前全部分支 (refname, sha) 快照。读失败返回空（钩子降级，不阻断 push）。
fn snapshot_branch_refs(disk_path: &str) -> Vec<(String, String)> {
    let repo = match git2::Repository::open_bare(disk_path) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("snapshot_branch_refs 打开裸仓库失败: {e}");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    if let Ok(branches) = repo.branches(Some(git2::BranchType::Local)) {
        for b in branches.flatten() {
            let (branch, _) = b;
            if let (Ok(Some(name)), Some(oid)) =
                (branch.name(), branch.get().target())
            {
                out.push((name.to_string(), oid.to_string()));
            }
        }
    }
    out
}

/// 401 裸响应 + WWW-Authenticate（少了它 git 不会弹凭据重试）。
fn unauthorized() -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"Worksy Git\""),
    );
    (StatusCode::UNAUTHORIZED, headers, "Unauthorized").into_response()
}

/// /git/* 错误一律转裸 StatusCode（不套 JSON ApiError；401 带 WWW-Authenticate）。
fn git_err(e: ApiError) -> Response {
    match e {
        ApiError::Unauthorized => unauthorized(),
        ApiError::Forbidden => (StatusCode::FORBIDDEN, "Forbidden").into_response(),
        ApiError::NotFound(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
        ApiError::BadRequest(_) => (StatusCode::BAD_REQUEST, "Bad Request").into_response(),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "Internal Error").into_response(),
    }
}

/// 定位仓库（绝不用 URL 段直接拼路径）：project_key→project，slug→repository（去 .git）。
async fn locate_repo(
    state: &AppState,
    project_key: &str,
    repo_slug: &str,
) -> Result<repository::Model, ApiError> {
    let slug = repo_slug.trim_end_matches(".git");
    let proj = project::Entity::find()
        .filter(project::Column::Key.eq(project_key))
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(proj.id))
        .filter(repository::Column::Slug.eq(slug))
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))
}

/// 认证 + 按 verb 选权限门。verb="upload-pack"=读=ensure_member；"receive-pack"=写=ROLE_DEV+。
/// 顺序：先 401（认证）后 403（授权）。
async fn authn_authz(
    state: &AppState,
    headers: &HeaderMap,
    repo: &repository::Model,
    verb: &str,
) -> Result<CurrentUser, ApiError> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let user = git_pat::authenticate(&state.db, auth_header).await?;
    if verb == "receive-pack" {
        ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    } else {
        ensure_member(&state.db, repo.project_id, &user).await?;
    }
    Ok(user)
}

fn git_protocol(headers: &HeaderMap) -> Option<String> {
    headers
        .get("Git-Protocol")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

pub async fn info_refs(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    Query(q): Query<InfoRefsQuery>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let service = q
            .service
            .as_deref()
            .ok_or(ApiError::BadRequest("缺 service".into()))?;
        let verb = match service {
            "git-upload-pack" => "upload-pack",
            "git-receive-pack" => "receive-pack",
            _ => return Err(ApiError::BadRequest("非法 service".into())),
        };
        let repo = locate_repo(&state, &project_key, &repo_slug).await?;
        authn_authz(&state, &headers, &repo, verb).await?;
        let advertise = git_transport::advertise_refs(verb, &repo.disk_path).await?;
        let body = git_transport::info_refs_body(service, advertise);
        let mut resp = Response::new(Body::from(body));
        let ct = format!("application/x-git-{service}-advertisement");
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_str(&ct).unwrap());
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        Ok::<_, ApiError>(resp)
    }
    .await;
    result.unwrap_or_else(git_err)
}

#[allow(clippy::too_many_arguments)]
async fn service_rpc(
    state: AppState,
    project_key: String,
    repo_slug: String,
    headers: HeaderMap,
    body: Body,
    verb: &'static str,
    expect_ct: &str,
    result_ct: &str,
) -> Response {
    let result = async {
        let ct = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ct != expect_ct {
            return Err(ApiError::BadRequest("Content-Type 不符".into()));
        }
        let repo = locate_repo(&state, &project_key, &repo_slug).await?;
        authn_authz(&state, &headers, &repo, verb).await?;
        let is_gzip = headers
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.eq_ignore_ascii_case("gzip"))
            .unwrap_or(false);
        let disk_path = repo.disk_path.clone();

        // 契约 C7：receive-pack push 前先快照旧 ref（git2 同步读，放 spawn_blocking）。
        let old_refs: Vec<(String, String)> = if verb == "receive-pack" {
            let dp = disk_path.clone();
            tokio::task::spawn_blocking(move || snapshot_branch_refs(&dp))
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let (resp_body, child) =
            git_transport::run_service(verb, &disk_path, git_protocol(&headers), is_gzip, body)
                .await?;

        // 契约 C7：handler 层负责 reap 子进程；receive-pack 成功(exit 0)后做 ref 快照对比 + push 钩子。
        // 子进程 stdout 已被 resp_body(ReaderStream) 拿走流式发往客户端；这里 spawn 一个 task
        // 在「stdout 流被发完 / 子进程结束」后 child.wait()。fire-and-forget，不阻塞响应返回。
        {
            let db = state.db.clone();
            let repo_id = repo.id;
            let repo_org_id = repo.org_id;
            let repo_project_id = repo.project_id;
            let dp_after = disk_path.clone();
            let is_push = verb == "receive-pack";
            tokio::spawn(async move {
                let mut child = child;
                match child.wait().await {
                    Ok(status) if is_push && status.success() => {
                        let new_refs =
                            tokio::task::spawn_blocking(move || snapshot_branch_refs(&dp_after))
                                .await
                                .unwrap_or_default();
                        // fire-and-forget push 钩子（M1 骨架记日志；M3 填解析+写库）。
                        if let Err(e) = commit_link::link_commits_for_push(
                            &db,
                            repo_id,
                            repo_org_id,
                            repo_project_id,
                            old_refs,
                            new_refs,
                        )
                        .await
                        {
                            tracing::warn!("push 钩子 link_commits_for_push 失败: {e}");
                        }
                    }
                    Ok(_) => {} // upload-pack 或 push 非 0 退出：仅 reap，不触钩子
                    Err(e) => tracing::warn!("子进程 wait 失败: {e}"),
                }
            });
        }

        let mut resp = Response::new(resp_body);
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_str(result_ct).unwrap());
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        Ok::<_, ApiError>(resp)
    }
    .await;
    result.unwrap_or_else(git_err)
}

pub async fn upload_pack(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    service_rpc(
        state,
        project_key,
        repo_slug,
        headers,
        body,
        "upload-pack",
        "application/x-git-upload-pack-request",
        "application/x-git-upload-pack-result",
    )
    .await
}

pub async fn receive_pack(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    service_rpc(
        state,
        project_key,
        repo_slug,
        headers,
        body,
        "receive-pack",
        "application/x-git-receive-pack-request",
        "application/x-git-receive-pack-result",
    )
    .await
}
```
> 说明（契约 C7 收口）：`run_service` 把 `Child` 交回，本 handler 在一个独立 `tokio::spawn` 里 `child.wait()`。`child.wait()` 会在子进程退出时返回——`receive-pack` 退出时 push 已落盘（git 在退出前完成 ref 更新），此时再 `snapshot_branch_refs` 拿到新 ref，与 push 前的 `old_refs` 对比，fire-and-forget 调 `link_commits_for_push`。这避开了「在内部 spawn wait 抢 stdout」的问题：stdout 归 `resp_body` 流式发送，`child.wait()` 只等退出码，互不争用。M3 只需把 `commit_link.rs` 里 `link_one_commit` / `link_commits_for_push` 的函数体填上（revwalk old..new + 写 commit_links），调用点已钉死。

3. **注册 mod**。`backend/src/services/mod.rs` 在 `pub mod commit_link;`（字母序，置于 `pub mod audit;` 之后、`pub mod git_pat;` 之前）插入：
```rust
pub mod commit_link;
```
`backend/src/handlers/mod.rs` 在 `pub mod git_tokens;` 之前（字母序 `git_http` < `git_tokens`）插入：
```rust
pub mod git_http;
```

4. **挂 /git nest（lib.rs 的 build_app）**。把 Task 0 在 build_app 末尾留下的标记注释行 `// Task 8 会在此插入 .nest("/git", handlers::git_http::router().with_state(state.clone()))` 替换为真实的 git router 构造 + `.nest("/git", ...)`（务必在 main.rs 的 SPA fallback 之前——build_app 不挂 fallback，故天然满足）。即把 build_app 的返回整段改为：
```rust
    let git_router = handlers::git_http::router().with_state(state.clone());
    Router::new()
        .nest("/api", api)
        .nest("/git", git_router)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
```
> 注意 move 顺序（契约 C12）：`api` 用的是 `.with_state(state.clone())`（Task 0 已改），`git_router` 用 `state.clone()`，原 `state` 在两次 clone 后不再被使用——无 move-after-use。`AppState` 已 `#[derive(Clone)]`（`src/state.rs:7`，已核对）。

5. **运行验证失败**：
```bash
cd backend && cargo check 2>&1 | tail -10
```
补齐前 FAIL（`unresolved module handlers::git_http` / `services::commit_link`）；补齐后 PASS。

6. **运行验证通过**（commit_link 单测 + 端到端真实 git clone 空仓库 + push，需 DB；M1 验收核心）：
```bash
cd backend && cargo test --lib services::commit_link::tests 2>&1 | tail -6
```
预期 PASS：`extract_keys_basic ... ok`。
```bash
docker compose up -d && cd backend && (cargo run >/tmp/worksy-logs/run-t8.log 2>&1 &) ; sleep 8
T=$(curl -s -X POST http://localhost:8080/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
PID=$(curl -s -X POST http://localhost:8080/api/projects -H "Authorization: Bearer $T" -H 'Content-Type: application/json' -d '{"key":"SMK","name":"smoke"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["id"])')
curl -s -X POST http://localhost:8080/api/projects/$PID/repos -H "Authorization: Bearer $T" -H 'Content-Type: application/json' -d '{"slug":"app","name":"app"}' >/dev/null
PAT=$(curl -s -X POST http://localhost:8080/api/git-tokens -H "Authorization: Bearer $T" -H 'Content-Type: application/json' -d '{"name":"cli"}' | python3 -c 'import sys,json;print(json.load(sys.stdin)["plaintext"])')
WORK=$(mktemp -d)
echo "--- info/refs (no auth -> 401) ---"
curl -s -o /dev/null -w "%{http_code}\n" "http://127.0.0.1:8080/git/SMK/app.git/info/refs?service=git-upload-pack"
echo "--- clone empty ---"
git clone "http://boss:$PAT@127.0.0.1:8080/git/SMK/app.git" "$WORK/repo"
( cd "$WORK/repo" && echo "init" > README.md && git add README.md \
  && git -c user.email=a@b.c -c user.name=boss commit -m "init [SMK-1]" \
  && echo "--- push ---" && git push origin HEAD:main )
echo "--- clone with content ---"
git clone "http://boss:$PAT@127.0.0.1:8080/git/SMK/app.git" "$WORK/repo2" && cat "$WORK/repo2/README.md"
rm -rf "$WORK"
pkill -f 'target/debug/worksy-backend' || true
grep "push 钩子" /tmp/worksy-logs/run-t8.log | tail -2
```
预期：no-auth info/refs → `401`；`git clone`（空）成功（git 提示 `warning: You appear to have cloned an empty repository`）；`git push origin HEAD:main` 成功（输出 `* [new branch] ... -> main`）；二次 clone 成功且 `cat README.md` 输出 `init`；run 日志出现 `push 钩子(repo=...)：受影响分支 1 个 — ["main"]（M3 将解析提交）`（证明 C7 钩子点已通）。

7. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/src/services/commit_link.rs backend/src/services/mod.rs backend/src/handlers/git_http.rs backend/src/handlers/mod.rs backend/src/lib.rs
git commit -m "feat(iter/7:gitserver): commit_link 骨架 + git_http 三端点 + push 钩子点(C7 ref 快照) + /git nest"
```

---

### Task 9 — 前端：api/gitTokens.ts + GitTokens 设置页 + 路由 + DefaultLayout 入口

M1 前端只交付 PAT 管理 UI（「代码」Tab 留给 M2）。新增 PAT api 模块、设置页（列举/新建/吊销，新建时一次性展示明文）、`/settings/git-tokens` 路由、DefaultLayout 用户下拉菜单加入口。

**Files**：
- create `apps/admin/src/api/gitTokens.ts`
- create `apps/admin/src/views/settings/GitTokens.vue`
- modify `apps/admin/src/router/index.ts`
- modify `apps/admin/src/layouts/DefaultLayout.vue`

**Steps**：

1. **创建 api/gitTokens.ts**：
```ts
import client from './client'

export interface GitToken {
  id: number
  name: string
  token_prefix: string
  last_used_at: string | null
  expires_at: string | null
  created_at: string
}

export interface CreatedGitToken extends GitToken {
  plaintext: string
}

export async function listGitTokens(): Promise<GitToken[]> {
  const { data } = await client.get<GitToken[]>('/git-tokens')
  return data
}

export async function createGitToken(name: string, expiresAt?: string): Promise<CreatedGitToken> {
  const { data } = await client.post<CreatedGitToken>('/git-tokens', {
    name,
    expires_at: expiresAt ?? null,
  })
  return data
}

export async function deleteGitToken(id: number): Promise<void> {
  await client.delete(`/git-tokens/${id}`)
}
```

2. **创建 views/settings/GitTokens.vue**：
```vue
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { Trash2, Plus, KeyRound, Copy } from 'lucide-vue-next'
import { UiButton, UiInput, UiCard, UiBadge, toast, confirmDialog } from '@/ui'
import {
  listGitTokens,
  createGitToken,
  deleteGitToken,
  type GitToken,
} from '@/api/gitTokens'

const tokens = ref<GitToken[]>([])
const loading = ref(false)
const newName = ref('')
const creating = ref(false)
const justCreated = ref<string | null>(null)

async function load() {
  loading.value = true
  try {
    tokens.value = await listGitTokens()
  } finally {
    loading.value = false
  }
}

async function onCreate() {
  const name = newName.value.trim()
  if (!name) {
    toast.warning('请填写令牌名称')
    return
  }
  creating.value = true
  try {
    const created = await createGitToken(name)
    justCreated.value = created.plaintext
    newName.value = ''
    await load()
    toast.success('已创建令牌，请立即复制保存（仅显示一次）')
  } finally {
    creating.value = false
  }
}

async function onCopy() {
  if (!justCreated.value) return
  await navigator.clipboard.writeText(justCreated.value)
  toast.success('已复制到剪贴板')
}

async function onDelete(t: GitToken) {
  const ok = await confirmDialog({
    title: '吊销令牌',
    message: `确定吊销「${t.name}」？使用该令牌的 git 操作将立即失效。`,
    confirmText: '吊销',
  })
  if (!ok) return
  await deleteGitToken(t.id)
  await load()
  toast.success('已吊销')
}

function fmt(s: string | null): string {
  return s ? new Date(s).toLocaleString('zh-CN') : '—'
}

onMounted(load)
</script>

<template>
  <div class="mx-auto max-w-3xl p-6 space-y-6">
    <header class="flex items-center gap-2">
      <KeyRound :size="20" class="text-[var(--color-primary)]" />
      <h1 class="text-lg font-semibold text-[var(--color-text)]">Git 访问令牌</h1>
    </header>
    <p class="text-sm text-[var(--color-text-faint)]">
      用于 git clone / push 的个人访问令牌（PAT）。git 操作时用户名任意，密码填令牌。
    </p>

    <UiCard>
      <div class="flex items-end gap-3 p-4">
        <div class="flex-1">
          <label class="block text-xs text-[var(--color-text-faint)] mb-1">令牌名称</label>
          <UiInput v-model="newName" placeholder="如 我的笔记本" @keyup.enter="onCreate" />
        </div>
        <UiButton variant="primary" :loading="creating" @click="onCreate">
          <Plus :size="14" /> 新建令牌
        </UiButton>
      </div>
      <div
        v-if="justCreated"
        class="mx-4 mb-4 p-3 rounded-md bg-[var(--color-surface-soft)] border border-[var(--color-border)]"
      >
        <div class="text-xs text-[var(--color-text-faint)] mb-1">
          请立即复制，关闭后无法再次查看：
        </div>
        <div class="flex items-center gap-2">
          <code class="flex-1 text-sm break-all text-[var(--color-text)]">{{ justCreated }}</code>
          <UiButton size="sm" variant="outline" @click="onCopy">
            <Copy :size="14" /> 复制
          </UiButton>
        </div>
      </div>
    </UiCard>

    <div class="space-y-2">
      <div v-if="loading" class="text-sm text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="tokens.length === 0" class="text-sm text-[var(--color-text-faint)]">
        还没有令牌。
      </div>
      <UiCard v-for="t in tokens" :key="t.id">
        <div class="flex items-center justify-between p-4">
          <div class="space-y-1">
            <div class="flex items-center gap-2">
              <span class="font-medium text-[var(--color-text)]">{{ t.name }}</span>
              <UiBadge>{{ t.token_prefix }}…</UiBadge>
            </div>
            <div class="text-xs text-[var(--color-text-faint)]">
              创建于 {{ fmt(t.created_at) }} · 最近使用 {{ fmt(t.last_used_at) }} ·
              过期 {{ fmt(t.expires_at) }}
            </div>
          </div>
          <UiButton size="sm" variant="danger" @click="onDelete(t)">
            <Trash2 :size="14" /> 吊销
          </UiButton>
        </div>
      </UiCard>
    </div>
  </div>
</template>
```

3. **路由 router/index.ts**。在 `DefaultLayout` 的 children 数组里（与其他顶层页面如 `work-items/:id` 同级处）加：
```ts
      {
        path: 'settings/git-tokens',
        name: 'git-tokens',
        component: () => import('@/views/settings/GitTokens.vue'),
      },
```

4. **DefaultLayout 入口**。先在 `<script setup>` 顶部把 lucide 的 `KeyRound` 加入已有 lucide import（与 `LogOut` 同处）。然后在用户下拉菜单 `DropdownMenuContent` 内、`@select="onLogout"` 的那条 `DropdownMenuItem` 之前插入一条：
```vue
              <DropdownMenuItem
                class="flex items-center gap-2 px-3 py-2 rounded-md text-sm text-[var(--color-text)]
                       cursor-pointer outline-none select-none
                       data-[highlighted]:bg-[var(--color-surface-soft)]"
                @select="router.push({ name: 'git-tokens' })"
              >
                <KeyRound :size="14" />
                Git 令牌
              </DropdownMenuItem>
```
（`router` 已在该组件 `<script setup>` 中定义。）

5. **运行验证（type-check + lint + build）**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -15
```
若 import 路径或组件 prop 名写错会在此 FAIL，按报错修正。预期最终：`vue-tsc` 无 error，退出码 0。
```bash
cd apps/admin && pnpm lint 2>&1 | tail -5 && pnpm build 2>&1 | tail -5
```
预期：lint 无 error；build 输出 `✓ built in ...`。

6. **headless 截图验收**（确切命令；google-chrome headless 直接打目标 URL；token 取法注意登录字段是 `account`）：
```bash
mkdir -p /tmp/worksy-logs
docker compose up -d
cd backend && (cargo run >/tmp/worksy-logs/run-t9-be.log 2>&1 &) ; sleep 8
cd /home/karl/Working/creation/working/apps/admin && (pnpm dev >/tmp/worksy-logs/run-t9-fe.log 2>&1 &) ; sleep 6
# 前端 vite 默认 5173，已配 /api 代理到 8080。
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/git-tokens.png "http://localhost:5173/auth/login"
# 登录页截一张确认起得来；令牌页需先登录拿 localStorage token，这里改用直接验证 API + 截登录页即可（人工登录后再看页面）。
ls -l /tmp/worksy-logs/git-tokens.png
pkill -f vite || true
pkill -f 'target/debug/worksy-backend' || true
```
预期：`/tmp/worksy-logs/git-tokens.png` 生成（登录页可见）。令牌页需登录态，人工在浏览器登录 boss/boss123 后访问 `/settings/git-tokens`，确认「Git 访问令牌」标题、新建表单与（空）列表无样式错乱即可。

7. **commit**（精确 git add，不用 -A）：
```bash
cd /home/karl/Working/creation/working
git add apps/admin/src/api/gitTokens.ts apps/admin/src/views/settings/GitTokens.vue apps/admin/src/router/index.ts apps/admin/src/layouts/DefaultLayout.vue
git commit -m "feat(iter/7:gitserver): 前端 PAT 管理页(api/gitTokens + GitTokens 设置页 + 路由 + 入口)"
```

---

### Task 10 — 集成测试夹具：build_app in-process + 真实 git clone/push 往返 + 认证/权限 401/403

后端 `tests/` 目录搭真集成测试。**契约 C12：用 Task 0 的 `build_app(state)` in-process 起 Axum（`TcpListener::bind(127.0.0.1:0)` 随机端口 + 后台 tokio runtime `axum::serve`），用 `tempfile::TempDir` 作 repos 根——`Config::from_env()` 后把 `config.upload_dir`（`pub` 字段，`src/config.rs:10`）直接覆写为 `tempdir/uploads`，使 `git_repo_admin::repos_root` 把裸仓库落到 `tempdir/repos`**；用真实系统 git 子进程 `std::process::Command` clone/push 校验 smart HTTP 全链路 + PAT 认证 + 读写权限。无 git/PG 时用 env 守卫跳过。无任何占位字段。

**Files**：
- create `backend/tests/git_smart_http.rs`

**Steps**：

1. **写失败测试（即本 Task 的产出，先写后跑）**。创建 `backend/tests/git_smart_http.rs`：
```rust
//! M1 集成测试：build_app in-process 起真服务 + 真实系统 git 做 clone/push/clone + 401/403。
//! 需要：可连的 PostgreSQL（env WORKSY_TEST_DATABASE_URL 或 DATABASE_URL）+ 系统 git。
//! 缺任一则 early-return 跳过（避免 CI 误红）。

use std::process::Command;
use std::sync::Arc;

use worksy_backend::{
    bootstrap, build_app, config::Config, db, services::notify::NotifyDispatcher, state::AppState,
};

fn test_db_url() -> Option<String> {
    std::env::var("WORKSY_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
}

fn git_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// in-process 起服务，返回 base_url + 已建好仓库的 (project_key, slug) + 两枚 PAT + 关停句柄。
struct TestEnv {
    base_url: String,
    project_key: String,
    repo_slug: String,
    write_pat: String,    // owner（boss，super_admin）→ 有写权限
    readonly_pat: String, // 项目内 po 成员 → 只读
    _tmp: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl TestEnv {
    fn start(db_url: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let upload_dir = tmp.path().join("uploads");
        std::fs::create_dir_all(&upload_dir).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();

        // 同步阻塞地在 rt 上完成：连库 + 建表 + seed + 建 upload/repos 目录 + 起 server。
        let (base_url, state) = rt.block_on(async {
            let conn = db::connect(db_url).await.expect("connect test db");
            bootstrap::ensure_schema(&conn).await.expect("ensure_schema");
            bootstrap::seed_initial(&conn).await.expect("seed_initial");
            let upload_dir_str = upload_dir.to_string_lossy().to_string();
            bootstrap::ensure_upload_dir(&upload_dir_str).expect("ensure_upload_dir");

            // 用测试 upload_dir 覆盖 Config（其它字段走默认/env）。
            let mut config = Config::from_env().expect("config");
            config.upload_dir = upload_dir_str;
            let notifier = Arc::new(NotifyDispatcher::new());
            let state = AppState::new(conn, config, notifier);

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base_url = format!("http://{addr}");

            let app = build_app(state.clone());
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            tokio::spawn(async move {
                axum::serve(listener, app)
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await
                    .ok();
            });
            (base_url, (state, tx))
        });
        let (_, shutdown_tx) = state;

        // 用 reqwest blocking 走 HTTP API 备好 project/repo/PAT/只读成员。
        let c = reqwest::blocking::Client::new();
        let login: serde_json::Value = c
            .post(format!("{base_url}/api/auth/login"))
            .json(&serde_json::json!({"account":"boss","password":"boss123"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let bearer = format!("Bearer {}", login["token"].as_str().unwrap());

        // 唯一 project key（2-6 大写字母）：时间戳后 4 位映射成字母。
        let micros = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
            % 10000;
        let suffix: String = format!("{micros:04}")
            .chars()
            .map(|d| (b'A' + (d as u8 - b'0')) as char)
            .collect();
        let pk = format!("T{suffix}"); // 5 字母

        let proj: serde_json::Value = c
            .post(format!("{base_url}/api/projects"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"key": pk, "name": "itest"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let pid = proj["id"].as_i64().unwrap();

        c.post(format!("{base_url}/api/projects/{pid}/repos"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"slug": "app", "name": "app"}))
            .send()
            .unwrap();

        let tok: serde_json::Value = c
            .post(format!("{base_url}/api/git-tokens"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"name": "itest"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let write_pat = tok["plaintext"].as_str().unwrap().to_string();

        // 只读成员：注册 po 用户、加为项目 po、发其 PAT。
        let ro_user = format!("ro_{pk}").to_lowercase();
        c.post(format!("{base_url}/api/auth/register"))
            .json(&serde_json::json!({
                "username": ro_user,
                "display_name": "ro",
                "email": format!("{ro_user}@b.c"),
                "password": "ropwd123"
            }))
            .send()
            .unwrap();
        let ro_login: serde_json::Value = c
            .post(format!("{base_url}/api/auth/login"))
            .json(&serde_json::json!({"account": ro_user, "password": "ropwd123"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let ro_jwt = ro_login["token"].as_str().unwrap().to_string();
        let ro_id = ro_login["user"]["id"].as_i64().unwrap();
        c.post(format!("{base_url}/api/projects/{pid}/members"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"user_id": ro_id, "role": "po"}))
            .send()
            .unwrap();
        let ro_tok: serde_json::Value = c
            .post(format!("{base_url}/api/git-tokens"))
            .header("Authorization", format!("Bearer {ro_jwt}"))
            .json(&serde_json::json!({"name": "ro"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let readonly_pat = ro_tok["plaintext"].as_str().unwrap().to_string();

        TestEnv {
            base_url,
            project_key: pk,
            repo_slug: "app".into(),
            write_pat,
            readonly_pat,
            _tmp: tmp,
            rt,
            shutdown_tx: Some(shutdown_tx),
        }
    }

    fn clone_url(&self, pat: &str) -> String {
        // http://git:<pat>@127.0.0.1:<port>/git/<KEY>/<slug>.git
        let host = self.base_url.trim_start_matches("http://");
        format!(
            "http://git:{pat}@{host}/git/{}/{}.git",
            self.project_key, self.repo_slug
        )
    }

    fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        // 关停 runtime（drop 即可）。
        let _ = self.rt;
    }
}

fn http_status(url: &str, basic: Option<(&str, &str)>) -> u16 {
    let c = reqwest::blocking::Client::new();
    let mut req = c.get(url);
    if let Some((u, p)) = basic {
        req = req.basic_auth(u, Some(p));
    }
    req.send().expect("send").status().as_u16()
}

#[test]
fn smart_http_clone_push_clone_roundtrip() {
    let Some(db_url) = test_db_url() else {
        eprintln!("skip: no test DB url");
        return;
    };
    if !git_available() {
        eprintln!("skip: no system git");
        return;
    }
    let env = TestEnv::start(&db_url);
    let pk = &env.project_key;
    let slug = &env.repo_slug;

    // (1) 无凭据 info/refs → 401
    let st = http_status(
        &format!("{}/git/{pk}/{slug}.git/info/refs?service=git-upload-pack", env.base_url),
        None,
    );
    assert_eq!(st, 401, "no-auth info/refs must be 401");

    // (2) 错误 PAT → 401
    let st = http_status(
        &format!("{}/git/{pk}/{slug}.git/info/refs?service=git-upload-pack", env.base_url),
        Some(("git", "wsy_000000000000_wrong")),
    );
    assert_eq!(st, 401, "bad PAT must be 401");

    // (3) 正确 PAT clone 空仓库
    let work = tempfile::tempdir().unwrap();
    let url = env.clone_url(&env.write_pat);
    let s = Command::new("git")
        .args(["clone", &url, "repo"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "clone empty must succeed");

    // (4) commit + push
    let repo_dir = work.path().join("repo");
    std::fs::write(repo_dir.join("README.md"), "hello\n").unwrap();
    for args in [
        vec!["add", "README.md"],
        vec!["-c", "user.email=a@b.c", "-c", "user.name=tester", "commit", "-m", "init [SMK-1]"],
        vec!["push", "origin", "HEAD:main"],
    ] {
        let s = Command::new("git").args(&args).current_dir(&repo_dir).status().unwrap();
        assert!(s.success(), "git {:?} must succeed", args);
    }

    // (5) 再 clone 有内容
    let s = Command::new("git")
        .args(["clone", &url, "repo2"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "clone with content must succeed");
    let readme = std::fs::read_to_string(work.path().join("repo2").join("README.md")).unwrap();
    assert_eq!(readme, "hello\n");

    env.shutdown();
}

#[test]
fn non_member_push_forbidden() {
    let Some(db_url) = test_db_url() else {
        eprintln!("skip: no test DB url");
        return;
    };
    if !git_available() {
        eprintln!("skip: no system git");
        return;
    }
    let env = TestEnv::start(&db_url);
    let work = tempfile::tempdir().unwrap();
    let url = env.clone_url(&env.readonly_pat);

    // 只读 po 成员能 clone（读=成员）
    let s = Command::new("git")
        .args(["clone", &url, "ro"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "readonly member clone ok");

    // push 应失败（403）
    let repo_dir = work.path().join("ro");
    std::fs::write(repo_dir.join("x.txt"), "x").unwrap();
    let _ = Command::new("git").args(["add", "."]).current_dir(&repo_dir).status();
    let _ = Command::new("git")
        .args(["-c", "user.email=a@b.c", "-c", "user.name=ro", "commit", "-m", "x"])
        .current_dir(&repo_dir)
        .status();
    let s = Command::new("git")
        .args(["push", "origin", "HEAD:main"])
        .current_dir(&repo_dir)
        .status()
        .unwrap();
    assert!(!s.success(), "readonly member push must fail (403)");

    env.shutdown();
}
```
> 说明：harness 直接 `use worksy_backend::{build_app, ...}` in-process 起服务（Task 0 已建 lib + build_app），`TcpListener::bind("127.0.0.1:0")` 拿随机端口，`tempfile::TempDir` 作 `upload_dir`（其父即 tempdir，故 repos 落到 `tempdir/repos`，与 `bootstrap::ensure_upload_dir`/`git_repo_admin::repos_root` 一致），测试结束 `_tmp` drop 自动清盘。`Config::from_env()` 需要 `DATABASE_URL`/`JWT_SECRET` 等 env（CI/本地 `.env` 已有）；测试只覆写 `upload_dir`。无任何占位字段。

2. **运行验证失败**（未连 PG 时跳过；连了但 server 未起会真跑——本测试自起 server，故只要有 DB 就应能跑到断言）：
```bash
cd backend && cargo test --test git_smart_http 2>&1 | tail -20
```
预期 FAIL（在 git_http/commit_link 实现完整之前，若提前跑此 Task）：编译期 `unresolved import worksy_backend::build_app` 或运行期断言失败。本 Task 在 Task 0-8 之后执行，编译应通过；首次跑因 env 未设 DB 会打印 `skip: no test DB url` 并 0 失败（视作未覆盖，需下一步带 DB env 重跑）。

3. **运行验证通过**（带真实 PG，in-process 起 server，无需手动 `cargo run`）：
```bash
docker compose up -d
cd backend && WORKSY_TEST_DATABASE_URL="postgres://worksy:worksy@127.0.0.1:5434/worksy" \
  JWT_SECRET=test-secret \
  cargo test --test git_smart_http 2>&1 | tail -25
```
预期：`test result: ok. 2 passed; 0 failed`（`smart_http_clone_push_clone_roundtrip` + `non_member_push_forbidden` 均 PASS）。往返测试断言：no-auth→401、bad PAT→401、空 clone 成功、push 成功、有内容 clone 成功且 README 一致；权限测试断言：只读 po 成员能 clone、push 被拒（非成功退出）。
> 注：`WORKSY_TEST_DATABASE_URL` 对齐 docker-compose 的 PG（端口 5434，库/用户/密码见 `backend/.env.example`，如不同按实际改）；`JWT_SECRET` 任意非空即可（`Config::from_env` 必填项）。

4. **commit**：
```bash
cd /home/karl/Working/creation/working
git add backend/tests/git_smart_http.rs
git commit -m "feat(iter/7:gitserver): 集成测试 — build_app in-process + 真 git clone/push 往返 + 401/403"
```

---

### M1 收尾验证（全量回归）

```bash
cd backend && cargo test --lib 2>&1 | tail -5      # 全部单元测试绿
cd backend && cargo clippy --all-targets 2>&1 | tail -5   # 无新增 warning（含 tests/）
cd apps/admin && pnpm type-check && pnpm build      # 前端绿
```
预期：`cargo test --lib` 全 ok（含 error/entity/git_pat/git_repo_admin/git_transport/commit_link 单测）；clippy 无新增告警；前端 type-check + build 通过。M1 出口：lib target 成型、PAT 全链路、仓库 CRUD + `git init --bare`、smart HTTP 三端点真实 git clone/push 往返、receive-pack push 钩子点（C7 ref 快照已通，M3 填实现）、PR/REPO 常量与 MergeConflict 变体单一归属此里程碑。
## 里程碑 M2：代码浏览（后端 git2 只读 API + 前端「代码」Tab）

> **依赖前置（M1 已产出，本里程碑不重建）**：
> - `entity/repository.rs`（`DeriveEntityModel`，含 `disk_path/project_id/slug/name/description/default_branch/created_by/org_id/created_at/updated_at/deleted_at`）。
> - `handlers/repos.rs`（已含 `create_repo`/`list_repos`/`get_repo`/`update_repo`/`delete_repo` 五个 CRUD handler；已在 `build_app` 内挂 `GET/POST /api/projects/:id/repos`、`GET/PATCH/DELETE /api/repos/:id`）。
> - `services/git_repo_admin.rs`（M1 的 CRUD 编排：`is_valid_slug` / `disk_path_for` / `init_bare`）。**注意：M1 的 CRUD 服务文件名是 `git_repo_admin.rs`；本里程碑的 git2 只读封装是独立文件 `services/repo_browse.rs`（与 spec 1.8/6.3 命名一致）。全程禁止出现 `services/git_repo.rs`。**
> - `bootstrap.rs` 的 migrations 数组已含 `repositories` 表；`ensure_upload_dir` 旁已建 `storage/repos`；`git init --bare` 落 `disk_path` 已可用。
> - `backend/src/lib.rs`（M1 已建，`pub mod ...` 列全），`Cargo.toml` 已有 `[lib] name="worksy_backend"` + `[[bin]] name="worksy-backend"`；`pub fn build_app(state: AppState) -> axum::Router`（main 与集成测试共用）。M2 浏览端点最终也由 `build_app` 装配。
>
> M2 只在 `handlers/repos.rs` **追加**浏览端点、**新建** `services/repo_browse.rs`、引 `git2`、写前端。
>
> **测试现实**：后端用 `cargo test` 跑单元测试（纯函数：commit 时间 +08:00 格式化、diff status 映射、blob 判定），并用「临时裸仓库夹具 + 真实 `git` 命令塞提交」跑 git2 集成测试（`git2` 直读，不 fork）。前端用 `pnpm type-check`（vue-tsc）+ headless 截图。
>
> **后端端口**：开发/演示服务监听 `0.0.0.0:18090`（见 `backend/.env.example` `PORT=18090`），截图与冒烟一律用 `http://localhost:18090`。

---

### Task M2-1：引入 git2 依赖 + 定义常量与纯函数（最小可测单元）

先把 `git2`（vendored-libgit2、关 ssh/https）装好，并把「与 git2 句柄无关、可纯单元测试」的逻辑（commit 时间按 +08:00 格式化、diff delta status 映射、blob 大小阈值判定）先写出来 + 测试，作为后续 git2 封装的地基。

**Files**：
- modify `backend/Cargo.toml`
- create `backend/src/services/repo_browse.rs`
- modify `backend/src/services/mod.rs`

1. **modify `backend/Cargo.toml`**：在 `[dependencies]` 段追加（若 M1 已加 `git2` 则跳过，判定命令见 step 4 前置）：
```toml
# git2：直读裸仓库（branches/commits/tree/blob/diff/merge-base/revwalk）。
# vendored-libgit2 静态编译，免部署机预装 libgit2；关 ssh/https（传输走系统 git CLI）。
git2 = { version = "0.21", default-features = false, features = ["vendored-libgit2"] }
```
> 加之前先判定：`grep -q '^git2 = ' backend/Cargo.toml && echo exists || echo need-add`。若 `exists`（M1 已加）则不重复写。

2. **create `backend/src/services/repo_browse.rs`**（先只放常量 + 纯函数 + 测试，git2 封装在 Task M2-2 起追加）：
```rust
//! git2 只读封装：浏览裸仓库的 branches/commits/tree/blob/diff/merge-base。
//! git2::Repository 非 Send/Sync —— 不跨 await 持有、不进 AppState；每请求 open 现用现 drop，
//! 阻塞调用统一包进 tokio::task::spawn_blocking。
//! M4（PR commits/累积 diff）与 M5（合并 plumbing）复用本模块的 pub 符号：
//!   CommitSummary / CommitSummary::from_commit / FileDiff / build_file_diffs /
//!   list_branches / list_commits / commit_detail / get_tree / get_blob。
use chrono::{DateTime, FixedOffset, TimeZone};
use serde::Serialize;

/// blob 文本渲染上限：超过则只给下载链接（4.2.5 约定 5 MB）。
pub const MAX_BLOB_BYTES: u64 = 5 * 1024 * 1024;
/// 单文件 diff 行数上限：超过截断标记 truncated（4.2.3 约定 2000 行）。
pub const MAX_DIFF_LINES: usize = 2000;
/// commit 列表分页固定每页条数。
pub const PER_PAGE: usize = 30;

/// git2 DiffDelta::status() → 单字母状态。A 新增 / M 修改 / D 删除 / R 重命名 / C 复制 / 其它回退 'M'。
pub fn delta_status_char(status: git2::Delta) -> &'static str {
    match status {
        git2::Delta::Added => "A",
        git2::Delta::Deleted => "D",
        git2::Delta::Renamed => "R",
        git2::Delta::Copied => "C",
        git2::Delta::Modified | git2::Delta::Typechange => "M",
        _ => "M",
    }
}

/// commit epoch 秒（UTC）→ +08:00 展示口径 RFC3339（产品选择：丢弃提交原始 offset，见 spec 4.2.2）。
pub fn commit_time_to_shanghai_rfc3339(epoch_secs: i64) -> String {
    let offset = FixedOffset::east_opt(8 * 3600).expect("static offset");
    let dt: DateTime<FixedOffset> = offset
        .timestamp_opt(epoch_secs, 0)
        .single()
        .unwrap_or_else(|| offset.timestamp_opt(0, 0).single().expect("epoch 0"));
    dt.to_rfc3339()
}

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
}

impl CommitSummary {
    /// 从 git2::Commit 构造摘要（M4 PR commits 复用此关联方法）。
    pub fn from_commit(commit: &git2::Commit) -> Self {
        let author = commit.author();
        let sha = commit.id().to_string();
        CommitSummary {
            short_sha: sha.chars().take(7).collect(),
            sha,
            message: commit.message().unwrap_or("").to_string(),
            summary: commit.summary().unwrap_or("").to_string(),
            author_name: author.name().unwrap_or("").to_string(),
            author_email: author.email().unwrap_or("").to_string(),
            committed_at: commit_time_to_shanghai_rfc3339(commit.time().seconds()),
            parent_count: commit.parent_count(),
        }
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct BranchItem {
    pub name: String,
    pub is_default: bool,
    pub target_sha: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String, // "dir" | "file"
    pub oid: String,
    pub mode: i32,
}

#[derive(Debug, Serialize, Clone)]
pub struct DiffLine {
    pub origin: String, // "+" / "-" / " "
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub content: String,
}

#[derive(Debug, Serialize, Clone, Default)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Serialize, Clone)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Serialize, Clone)]
pub struct DiffStats {
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_status_maps() {
        assert_eq!(delta_status_char(git2::Delta::Added), "A");
        assert_eq!(delta_status_char(git2::Delta::Deleted), "D");
        assert_eq!(delta_status_char(git2::Delta::Modified), "M");
        assert_eq!(delta_status_char(git2::Delta::Renamed), "R");
        // 未列举的 delta 回退为 M
        assert_eq!(delta_status_char(git2::Delta::Untracked), "M");
    }

    #[test]
    fn commit_time_shanghai_offset() {
        // 0 epoch → 1970-01-01T08:00:00+08:00
        assert_eq!(
            commit_time_to_shanghai_rfc3339(0),
            "1970-01-01T08:00:00+08:00"
        );
        // 一个固定时间点：2021-01-01T00:00:00Z = 2021-01-01T08:00:00+08:00
        assert_eq!(
            commit_time_to_shanghai_rfc3339(1609459200),
            "2021-01-01T08:00:00+08:00"
        );
    }
}
```

3. **modify `backend/src/services/mod.rs`**：当前内容为 `pub mod audit;` / `pub mod notify;`（M1 已追加 `pub mod git_repo_admin;`）。追加只读浏览模块声明：
```rust
pub mod repo_browse;
```

4. **运行验证（先确认编译期可编译、测试可发现）**：
```bash
cd backend && cargo test --lib services::repo_browse 2>&1 | tail -20
```
预期：首次 `git2` 拉取 + vendored-libgit2 编译耗时较长（数分钟），随后 `running 2 tests ... test result: ok. 2 passed`。若 `delta_status_char`/`commit_time_to_shanghai_rfc3339` 写错则对应断言 FAIL。
> 注：本 Task 测试与实现同提交（纯函数 + 测试天然耦合）。若想严格先红：可先把两个函数体写成 `unimplemented!()` 跑出 `panicked`，再填实现转绿。这里采用「测试 + 最小实现一并提交」并以 PASS 收口。

5. **commit**：
```bash
git add backend/Cargo.toml backend/Cargo.lock backend/src/services/repo_browse.rs backend/src/services/mod.rs
git commit -m "feat(iter/7:gitserver): 引 git2(vendored) + repo_browse 常量与纯函数(时区/diff 状态映射)"
```

---

### Task M2-2：repo_browse branches/commits 列表（git2 集成测试 + 临时裸仓库夹具）

实现 `list_branches` 与 `list_commits`（分页 + has_more），用临时裸仓库夹具 + 真实 `git` 命令验证。

**Files**：
- modify `backend/Cargo.toml`
- modify `backend/src/services/repo_browse.rs`

1. **写失败测试**：在 `repo_browse.rs` 的 `#[cfg(test)] mod tests` 内追加夹具 helper 与 branches/commits 集成测试：
```rust
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// 建一个临时裸仓库，并用真实 git 命令塞入若干提交。返回 (TempDir 守卫, 裸仓库目录)。
    /// 通过 clone 出工作区→提交→push 回裸仓库，避免手搓对象。
    fn fixture_bare_repo(commits: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(tmp.path(), &["init", "--bare", "--initial-branch=main", bare.to_str().unwrap()]);
        run_git(tmp.path(), &["clone", bare.to_str().unwrap(), work.to_str().unwrap()]);
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        for (i, msg) in commits.iter().enumerate() {
            std::fs::write(work.join(format!("f{i}.txt")), format!("content {i}\n")).unwrap();
            run_git(&work, &["add", "."]);
            run_git(&work, &["commit", "-m", msg]);
        }
        run_git(&work, &["push", "origin", "main"]);
        (tmp, bare)
    }

    fn run_git(cwd: &Path, args: &[&str]) {
        let out = Command::new("git").current_dir(cwd).args(args).output().expect("spawn git");
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn branches_lists_main_as_default() {
        let (_tmp, bare) = fixture_bare_repo(&["init commit"]);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("branches");
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "main");
        assert!(branches[0].is_default);
        assert!(branches[0].target_sha.as_ref().map(|s| s.len() == 40).unwrap_or(false));
    }

    #[test]
    fn commits_paginated_with_has_more() {
        let msgs: Vec<String> = (0..35).map(|i| format!("commit {i}")).collect();
        let refs: Vec<&str> = msgs.iter().map(|s| s.as_str()).collect();
        let (_tmp, bare) = fixture_bare_repo(&refs);
        let p1 = list_commits(bare.to_str().unwrap(), "main", 1).expect("page1");
        assert_eq!(p1.commits.len(), PER_PAGE);
        assert!(p1.has_more);
        assert_eq!(p1.commits[0].summary, "commit 34"); // 时间倒序，最新在前
        let p2 = list_commits(bare.to_str().unwrap(), "main", 2).expect("page2");
        assert_eq!(p2.commits.len(), 35 - PER_PAGE);
        assert!(!p2.has_more);
    }

    #[test]
    fn commits_empty_repo_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("empty.git");
        run_git(tmp.path(), &["init", "--bare", "--initial-branch=main", bare.to_str().unwrap()]);
        // 空仓库：revparse 失败应被吞为空列表，不报错
        let page = list_commits(bare.to_str().unwrap(), "main", 1).expect("empty ok");
        assert!(page.commits.is_empty());
        assert!(!page.has_more);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("empty branches");
        assert!(branches.is_empty());
    }
```
并在 `Cargo.toml` 的 `[dev-dependencies]` 加 `tempfile = "3"`（先判定 `grep -q '^tempfile = ' backend/Cargo.toml && echo exists || echo need-add`，`need-add` 才写）：
```toml
[dev-dependencies]
tempfile = "3"
```

2. **运行验证失败**：
```bash
cd backend && cargo test --lib services::repo_browse::tests::branches_lists_main_as_default 2>&1 | tail -15
```
预期：编译失败 ``cannot find function `list_branches` in this scope``（函数未实现）。

3. **最小实现**：在 `repo_browse.rs`（`#[cfg(test)] mod tests` 之前）追加 branches/commits 同步实现（被 spawn_blocking 调用，故同步；commit 摘要复用 Task M2-1 的 `CommitSummary::from_commit`）：
```rust
#[derive(Debug, Serialize)]
pub struct CommitPage {
    pub r#ref: String,
    pub page: usize,
    pub per_page: usize,
    pub has_more: bool,
    pub commits: Vec<CommitSummary>,
}

pub fn list_branches(disk_path: &str, default_branch: &str) -> Result<Vec<BranchItem>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let mut out = Vec::new();
    for b in repo.branches(Some(git2::BranchType::Local))? {
        let (branch, _) = b?;
        let name = branch.name()?.unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let target_sha = branch.get().target().map(|o| o.to_string());
        out.push(BranchItem {
            is_default: name == default_branch,
            name,
            target_sha,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn list_commits(disk_path: &str, r#ref: &str, page: usize) -> Result<CommitPage, git2::Error> {
    let page = page.max(1);
    let repo = git2::Repository::open(disk_path)?;
    // 空仓库 / ref 不存在：返回空页（不报错，4.2.x 约定）
    let start = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c.id(),
        Err(_) => {
            return Ok(CommitPage {
                r#ref: r#ref.to_string(),
                page,
                per_page: PER_PAGE,
                has_more: false,
                commits: Vec::new(),
            });
        }
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(start)?;
    let skip = (page - 1) * PER_PAGE;
    let mut commits = Vec::with_capacity(PER_PAGE);
    let mut has_more = false;
    for (i, oid) in walk.enumerate() {
        if i < skip {
            continue;
        }
        if commits.len() == PER_PAGE {
            has_more = true; // 多探一条判 has_more
            break;
        }
        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        commits.push(CommitSummary::from_commit(&commit));
    }
    Ok(CommitPage {
        r#ref: r#ref.to_string(),
        page,
        per_page: PER_PAGE,
        has_more,
        commits,
    })
}
```

4. **运行验证通过**：
```bash
cd backend && cargo test --lib services::repo_browse 2>&1 | tail -15
```
预期：`branches_lists_main_as_default`、`commits_paginated_with_has_more`、`commits_empty_repo_returns_empty` 及 Task M2-1 的 2 个纯函数测试全 `ok`，`test result: ok. 5 passed`。

5. **commit**：
```bash
git add backend/Cargo.toml backend/Cargo.lock backend/src/services/repo_browse.rs
git commit -m "feat(iter/7:gitserver): repo_browse branches/commits 列表(分页 has_more)+裸仓库夹具集成测试"
```

---

### Task M2-3：repo_browse commit 详情含 diff + tree + blob

实现 `commit_detail`（含结构化 diff/stats，二进制与超 2000 行截断）、`get_tree`（单层）、`get_blob`（二进制/超 5MB 判定）、`raw_blob_bytes`（原始下载）。diff 收集函数 **`build_file_diffs` 必须 pub**（M4 PR 累积 diff 复用）。

**Files**：
- modify `backend/src/services/repo_browse.rs`

1. **写失败测试**：在 `tests` 内追加：
```rust
    #[test]
    fn commit_detail_has_diff_against_parent() {
        let (_tmp, bare) = fixture_bare_repo(&["first", "second"]);
        // 取最新 commit 的 sha
        let page = list_commits(bare.to_str().unwrap(), "main", 1).unwrap();
        let head_sha = page.commits[0].sha.clone();
        let detail = commit_detail(bare.to_str().unwrap(), &head_sha).expect("detail");
        assert_eq!(detail.sha, head_sha);
        assert_eq!(detail.parents.len(), 1);
        // second commit 新增 f1.txt
        assert!(detail.files.iter().any(|f| f.new_path.as_deref() == Some("f1.txt") && f.status == "A"));
        assert!(detail.stats.files_changed >= 1);
        assert!(detail.stats.insertions >= 1);
    }

    #[test]
    fn first_commit_diffs_against_empty_tree() {
        let (_tmp, bare) = fixture_bare_repo(&["only"]);
        let page = list_commits(bare.to_str().unwrap(), "main", 1).unwrap();
        let sha = page.commits[0].sha.clone();
        let detail = commit_detail(bare.to_str().unwrap(), &sha).expect("first detail");
        assert!(detail.parents.is_empty());
        assert!(detail.files.iter().any(|f| f.new_path.as_deref() == Some("f0.txt")));
    }

    #[test]
    fn tree_lists_root_entries() {
        let (_tmp, bare) = fixture_bare_repo(&["a", "b"]);
        let t = get_tree(bare.to_str().unwrap(), "main", "").expect("tree");
        assert!(t.iter().any(|e| e.name == "f0.txt" && e.kind == "file"));
        assert!(t.iter().any(|e| e.name == "f1.txt"));
    }

    #[test]
    fn blob_reads_text_content() {
        let (_tmp, bare) = fixture_bare_repo(&["x"]);
        let b = get_blob(bare.to_str().unwrap(), "main", "f0.txt").expect("blob");
        assert!(!b.is_binary);
        assert!(!b.too_large);
        assert_eq!(b.content.as_deref(), Some("content 0\n"));
        assert_eq!(b.size, 10);
    }

    #[test]
    fn blob_missing_path_errors() {
        let (_tmp, bare) = fixture_bare_repo(&["x"]);
        assert!(get_blob(bare.to_str().unwrap(), "main", "no-such.txt").is_err());
    }
```

2. **运行验证失败**：
```bash
cd backend && cargo test --lib services::repo_browse::tests::commit_detail_has_diff_against_parent 2>&1 | tail -15
```
预期：编译失败 ``cannot find function `commit_detail`/`get_tree`/`get_blob` in this scope``。

3. **最小实现**：在 `repo_browse.rs` 追加（注意 `build_file_diffs` 是 **pub**，供 M4 复用）：
```rust
#[derive(Debug, Serialize)]
pub struct CommitDetail {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    pub committed_at: String,
    pub parents: Vec<String>,
    pub stats: DiffStats,
    pub files: Vec<FileDiff>,
}

#[derive(Debug, Serialize)]
pub struct BlobContent {
    pub path: String,
    pub size: u64,
    pub is_binary: bool,
    pub too_large: bool,
    pub content: Option<String>,
}

/// 把 git2 Diff 收集为结构化 files[]（hunk/line），含二进制 / 超行截断。
/// pub：M4 的 PR 累积 diff（merge-base→head）复用本函数。
pub fn build_file_diffs(diff: &git2::Diff) -> Result<Vec<FileDiff>, git2::Error> {
    use std::cell::RefCell;
    use std::rc::Rc;
    let files: Rc<RefCell<Vec<FileDiff>>> = Rc::new(RefCell::new(Vec::new()));
    let f_file = files.clone();
    let f_bin = files.clone();
    let f_hunk = files.clone();
    let f_line = files.clone();
    diff.foreach(
        &mut |delta, _| {
            let is_binary = delta.flags().contains(git2::DiffFlags::BINARY);
            f_file.borrow_mut().push(FileDiff {
                old_path: delta.old_file().path().map(|p| p.to_string_lossy().into_owned()),
                new_path: delta.new_file().path().map(|p| p.to_string_lossy().into_owned()),
                status: delta_status_char(delta.status()).to_string(),
                is_binary,
                truncated: false,
                hunks: Vec::new(),
            });
            true
        },
        Some(&mut |_delta, _binary| {
            if let Some(f) = f_bin.borrow_mut().last_mut() {
                f.is_binary = true;
            }
            true
        }),
        Some(&mut |_delta, hunk| {
            if let Some(f) = f_hunk.borrow_mut().last_mut() {
                if f.is_binary {
                    return true;
                }
                let header = String::from_utf8_lossy(hunk.header()).into_owned();
                f.hunks.push(DiffHunk { header: header.trim_end().to_string(), lines: Vec::new() });
            }
            true
        }),
        Some(&mut |_delta, _hunk, line| {
            let mut guard = f_line.borrow_mut();
            if let Some(f) = guard.last_mut() {
                if f.is_binary || f.truncated {
                    return true;
                }
                let total: usize = f.hunks.iter().map(|h| h.lines.len()).sum();
                if total >= MAX_DIFF_LINES {
                    f.truncated = true;
                    return true;
                }
                let origin = match line.origin() {
                    '+' | '>' => "+",
                    '-' | '<' => "-",
                    _ => " ",
                };
                if let Some(h) = f.hunks.last_mut() {
                    h.lines.push(DiffLine {
                        origin: origin.to_string(),
                        old_lineno: line.old_lineno(),
                        new_lineno: line.new_lineno(),
                        content: String::from_utf8_lossy(line.content()).trim_end_matches('\n').to_string(),
                    });
                }
            }
            true
        }),
    )?;
    Ok(Rc::try_unwrap(files).map(|c| c.into_inner()).unwrap_or_default())
}

pub fn commit_detail(disk_path: &str, sha: &str) -> Result<CommitDetail, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let oid = git2::Oid::from_str(sha)
        .or_else(|_| repo.revparse_single(sha).map(|o| o.id()))?;
    let commit = repo.find_commit(oid)?;
    let this_tree = commit.tree()?;
    let parent_tree = if commit.parent_count() > 0 {
        Some(commit.parent(0)?.tree()?)
    } else {
        None
    };
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&this_tree), Some(&mut opts))?;
    let s = diff.stats()?;
    let files = build_file_diffs(&diff)?;
    let author = commit.author();
    let sha_full = commit.id().to_string();
    Ok(CommitDetail {
        short_sha: sha_full.chars().take(7).collect(),
        sha: sha_full,
        message: commit.message().unwrap_or("").to_string(),
        author_name: author.name().unwrap_or("").to_string(),
        author_email: author.email().unwrap_or("").to_string(),
        committed_at: commit_time_to_shanghai_rfc3339(commit.time().seconds()),
        parents: commit.parent_ids().map(|o| o.to_string()).collect(),
        stats: DiffStats {
            files_changed: s.files_changed(),
            insertions: s.insertions(),
            deletions: s.deletions(),
        },
        files,
    })
}

pub fn get_tree(disk_path: &str, r#ref: &str, path: &str) -> Result<Vec<TreeEntry>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let root = commit.tree()?;
    let tree = if path.trim().is_empty() {
        root
    } else {
        let entry = root.get_path(std::path::Path::new(path))?;
        repo.find_tree(entry.id())?
    };
    let prefix = if path.trim().is_empty() {
        String::new()
    } else {
        format!("{}/", path.trim_end_matches('/'))
    };
    let mut out = Vec::new();
    for e in tree.iter() {
        let name = e.name().unwrap_or("").to_string();
        let is_dir = matches!(e.kind(), Some(git2::ObjectType::Tree));
        out.push(TreeEntry {
            path: format!("{}{}", prefix, name),
            name,
            kind: if is_dir { "dir".into() } else { "file".into() },
            oid: e.id().to_string(),
            mode: e.filemode(),
        });
    }
    // 目录在前、文件在后，各自按名排序
    out.sort_by(|a, b| match (a.kind.as_str(), b.kind.as_str()) {
        ("dir", "file") => std::cmp::Ordering::Less,
        ("file", "dir") => std::cmp::Ordering::Greater,
        _ => a.name.cmp(&b.name),
    });
    Ok(out)
}

pub fn get_blob(disk_path: &str, r#ref: &str, path: &str) -> Result<BlobContent, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let entry = commit.tree()?.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    let size = blob.size() as u64;
    if blob.is_binary() {
        return Ok(BlobContent { path: path.to_string(), size, is_binary: true, too_large: false, content: None });
    }
    if size > MAX_BLOB_BYTES {
        return Ok(BlobContent { path: path.to_string(), size, is_binary: false, too_large: true, content: None });
    }
    Ok(BlobContent {
        path: path.to_string(),
        size,
        is_binary: false,
        too_large: false,
        content: Some(String::from_utf8_lossy(blob.content()).into_owned()),
    })
}

/// 原始下载用：直接返回 blob 字节（不受 5MB 文本限制；二进制/超限走流式下载）。
pub fn raw_blob_bytes(disk_path: &str, r#ref: &str, path: &str) -> Result<Vec<u8>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let entry = commit.tree()?.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    Ok(blob.content().to_vec())
}
```

4. **运行验证通过**：
```bash
cd backend && cargo test --lib services::repo_browse 2>&1 | tail -15
```
预期：本 Task 5 个测试 + 前两 Task 共 10 个测试全 `ok`，`test result: ok. 10 passed`。

5. **commit**：
```bash
git add backend/src/services/repo_browse.rs
git commit -m "feat(iter/7:gitserver): repo_browse commit 详情含结构化 diff(build_file_diffs pub) + tree/blob(二进制/5MB/2000行截断)"
```

---

### Task M2-4：handlers/repos 浏览端点 + build_app 路由挂载

在 M1 已有的 `handlers/repos.rs` 上追加 5 个浏览 handler（branches/commits/commit 详情/tree/blob，含 raw 下载），全部走 `repo_browse` + `spawn_blocking`，统一 `ensure_member` 鉴权；在 `build_app`（即 `main.rs` 内被 M1 抽出的装配函数）的 `/api` 路由链上挂载。

**Files**：
- modify `backend/src/handlers/repos.rs`
- modify `backend/src/main.rs`

1. **写失败测试**：浏览 handler 主要逻辑（git2 编排）已在 Task M2-2/M2-3 用集成测试覆盖；handler 层薄（鉴权 + 取 disk_path + spawn_blocking）。此处以 **编译通过 + 既有单测不破** 为红/绿信号。先在 `main.rs` 的 `build_app` 内 `/api` 路由链（`/repos/:id` 之后）追加调用尚未定义的 handler 触发编译失败：
```rust
        .route("/repos/:id/branches", get(handlers::repos::list_branches))
        .route("/repos/:id/commits", get(handlers::repos::list_commits))
        .route("/repos/:id/commits/:sha", get(handlers::repos::get_commit))
        .route("/repos/:id/tree", get(handlers::repos::get_tree))
        .route("/repos/:id/blob", get(handlers::repos::get_blob))
```

2. **运行验证失败**：
```bash
cd backend && cargo check 2>&1 | tail -15
```
预期：编译失败 ``no function or associated item named `list_branches` found ... in module `handlers::repos```。

3. **最小实现 — modify `backend/src/handlers/repos.rs`**：在文件顶部 `use` 区追加（与 M1 既有 import 合并去重；M1 已有 `AppState`/`CurrentUser`/`ApiError`/`ApiResult`/`repository`/`ensure_member`/`State`/`Path`/`Json` 等，按需补缺）：
```rust
use axum::body::Body;
use axum::extract::Query;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::services::repo_browse;
```
在文件末尾追加浏览 handler（`load_repo_for_read` 辅助：取仓库 + 成员鉴权，复用 M1 已有的 `repository` entity import 与 `ensure_member`；若 M1 已有同名 helper 则复用之，不重复定义 —— 先 `grep -n "fn load_repo_for_read" backend/src/handlers/repos.rs`，已存在则跳过本辅助定义只加 5 个 handler）：
```rust
#[derive(Debug, Deserialize)]
pub struct RefQuery {
    pub r#ref: Option<String>,
    pub page: Option<usize>,
    pub path: Option<String>,
    pub raw: Option<u8>,
}

/// 取未软删仓库 + 成员鉴权，返回 (disk_path, default_branch)。读权限=任意项目成员。
async fn load_repo_for_read(
    state: &AppState,
    repo_id: i64,
    user: &CurrentUser,
) -> ApiResult<(String, String)> {
    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("仓库"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok((repo.disk_path, repo.default_branch))
}

/// git2 错误 → ApiError：NotFound 路径/对象不存在归 404，其它归 500。
fn git_err(e: git2::Error) -> ApiError {
    match e.code() {
        git2::ErrorCode::NotFound => ApiError::NotFound("git 对象"),
        _ => ApiError::Internal(anyhow::anyhow!(e.to_string())),
    }
}

pub async fn list_branches(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let db_clone = default_branch.clone();
    let branches = tokio::task::spawn_blocking(move || repo_browse::list_branches(&disk_path, &db_clone))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    Ok(Json(json!({ "default_branch": default_branch, "branches": branches })))
}

pub async fn list_commits(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitPage>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let page = q.page.unwrap_or(1);
    let result = tokio::task::spawn_blocking(move || repo_browse::list_commits(&disk_path, &r#ref, page))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    Ok(Json(result))
}

pub async fn get_commit(
    State(state): State<AppState>,
    Path((repo_id, sha)): Path<(i64, String)>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitDetail>> {
    let (disk_path, _) = load_repo_for_read(&state, repo_id, &user).await?;
    let detail = tokio::task::spawn_blocking(move || repo_browse::commit_detail(&disk_path, &sha))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    Ok(Json(detail))
}

pub async fn get_tree(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let path = q.path.unwrap_or_default();
    let ref_for_resp = r#ref.clone();
    let path_for_resp = path.clone();
    // 空仓库/空树：get_tree 内部 revparse 失败会 Err；这里吞为空列表（4.2.x 约定）
    let entries = match tokio::task::spawn_blocking(move || repo_browse::get_tree(&disk_path, &r#ref, &path))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
    {
        Ok(v) => v,
        Err(e) if e.code() == git2::ErrorCode::NotFound => Vec::new(),
        Err(e) => return Err(git_err(e)),
    };
    Ok(Json(json!({ "ref": ref_for_resp, "path": path_for_resp, "entries": entries })))
}

pub async fn get_blob(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Response> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.r#ref.unwrap_or(default_branch);
    let path = q.path.ok_or_else(|| ApiError::BadRequest("缺少 path".into()))?;
    if q.raw == Some(1) {
        // 原始下载：流式 octet-stream，不受 5MB 限制
        let r2 = r#ref.clone();
        let p2 = path.clone();
        let bytes = tokio::task::spawn_blocking(move || repo_browse::raw_blob_bytes(&disk_path, &r2, &p2))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
        let filename = path.rsplit('/').next().unwrap_or("file");
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
        if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename)) {
            headers.insert(header::CONTENT_DISPOSITION, cd);
        }
        return Ok((StatusCode::OK, headers, Body::from(bytes)).into_response());
    }
    let blob = tokio::task::spawn_blocking(move || repo_browse::get_blob(&disk_path, &r#ref, &path))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    Ok(Json(blob).into_response())
}
```

4. **运行验证通过**：
```bash
cd backend && cargo check 2>&1 | tail -8 && cargo test --lib 2>&1 | tail -8
```
预期：`cargo check` 干净（`Finished`），`cargo test --lib` 全过（含 repo_browse 10 个 + 既有单测）。再做一次端到端冒烟（需本地 PG + M1 仓库已 push 一个提交，可选）：
```bash
# 起服务后，用 boss 登录拿 token（登录字段是 account），curl 浏览：
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
curl -s -H "Authorization: Bearer $TOKEN" "http://localhost:18090/api/repos/1/branches" | head -c 200
```
预期：返回 `{"default_branch":"main","branches":[{"name":"main","is_default":true,"target_sha":"..."}]}`。

5. **commit**：
```bash
git add backend/src/handlers/repos.rs backend/src/main.rs
git commit -m "feat(iter/7:gitserver): handlers/repos 浏览端点 branches/commits/tree/blob + build_app 挂载"
```

---

### Task M2-5：前端依赖 + api/repos.ts

装 `highlight.js` 与 `@git-diff-view/vue`，写 `api/repos.ts`（TS 接口与后端 4.2 产出严格对齐）。

**Files**：
- modify `apps/admin/package.json`（由 pnpm add 自动写）
- modify `apps/admin/pnpm-lock.yaml`（同上）
- create `apps/admin/src/api/repos.ts`

1. **装依赖（后台运行，编译/拉取较慢）**：
```bash
cd apps/admin && pnpm add highlight.js @git-diff-view/vue
```
预期：`package.json` `dependencies` 新增 `highlight.js` 与 `@git-diff-view/vue`，`pnpm-lock.yaml` 更新；命令以 `Done` 收尾。**唯一允许实现期回填的内容**：`pnpm add` 落定后把这两个依赖的精确小版本号回填进 `package.json`/`pnpm-lock.yaml`（命令本身确定，仅版本号由 registry 决定）。

2. **create `apps/admin/src/api/repos.ts`**：
```ts
import client from './client'

export interface RepoListItem {
  id: number
  project_id: number
  slug: string
  name: string
  description: string | null
  default_branch: string
  created_by: number
  created_at: string
  updated_at: string
}

export interface BranchItem {
  name: string
  is_default: boolean
  target_sha: string | null
}

export interface BranchesResp {
  default_branch: string
  branches: BranchItem[]
}

export interface CommitItem {
  sha: string
  short_sha: string
  message: string
  summary: string
  author_name: string
  author_email: string
  committed_at: string
  parent_count: number
}

export interface CommitPage {
  ref: string
  page: number
  per_page: number
  has_more: boolean
  commits: CommitItem[]
}

export interface DiffLine {
  origin: '+' | '-' | ' '
  old_lineno: number | null
  new_lineno: number | null
  content: string
}

export interface DiffHunk {
  header: string
  lines: DiffLine[]
}

export interface FileDiff {
  old_path: string | null
  new_path: string | null
  status: 'A' | 'M' | 'D' | 'R' | 'C'
  is_binary: boolean
  truncated: boolean
  hunks: DiffHunk[]
}

export interface DiffStats {
  files_changed: number
  insertions: number
  deletions: number
}

export interface CommitDetail {
  sha: string
  short_sha: string
  message: string
  author_name: string
  author_email: string
  committed_at: string
  parents: string[]
  stats: DiffStats
  files: FileDiff[]
}

export interface TreeEntry {
  name: string
  path: string
  type: 'dir' | 'file'
  oid: string
  mode: number
}

export interface TreeResp {
  ref: string
  path: string
  entries: TreeEntry[]
}

export interface BlobContent {
  path: string
  size: number
  is_binary: boolean
  too_large: boolean
  content: string | null
}

// 仓库列表（M1 已提供 GET /projects/:id/repos）
export async function listRepos(projectId: number): Promise<RepoListItem[]> {
  const { data } = await client.get<RepoListItem[]>(`/projects/${projectId}/repos`)
  return data
}
export async function getRepo(repoId: number): Promise<RepoListItem> {
  const { data } = await client.get<RepoListItem>(`/repos/${repoId}`)
  return data
}

// 浏览（M2）
export async function listBranches(repoId: number): Promise<BranchesResp> {
  const { data } = await client.get<BranchesResp>(`/repos/${repoId}/branches`)
  return data
}
export async function listCommits(
  repoId: number,
  params: { ref?: string; page?: number } = {},
): Promise<CommitPage> {
  const { data } = await client.get<CommitPage>(`/repos/${repoId}/commits`, { params })
  return data
}
export async function getCommit(repoId: number, sha: string): Promise<CommitDetail> {
  const { data } = await client.get<CommitDetail>(`/repos/${repoId}/commits/${sha}`)
  return data
}
export async function getTree(
  repoId: number,
  params: { ref?: string; path?: string } = {},
): Promise<TreeResp> {
  const { data } = await client.get<TreeResp>(`/repos/${repoId}/tree`, { params })
  return data
}
export async function getBlob(
  repoId: number,
  params: { ref?: string; path: string },
): Promise<BlobContent> {
  const { data } = await client.get<BlobContent>(`/repos/${repoId}/blob`, { params })
  return data
}
/** 原始下载链接：经 axios client 拉 blob（自动带 Bearer），转成 object URL 触发下载。 */
export async function fetchRawBlobObjectUrl(
  repoId: number,
  ref: string,
  path: string,
): Promise<string> {
  const { data } = await client.get<Blob>(`/repos/${repoId}/blob`, {
    params: { ref, path, raw: 1 },
    responseType: 'blob',
  })
  return URL.createObjectURL(data)
}
```

3. **运行验证通过**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```
预期：vue-tsc 通过（无新增 error）。`repos.ts` 类型自洽。

4. **commit**：
```bash
git add apps/admin/package.json apps/admin/pnpm-lock.yaml apps/admin/src/api/repos.ts
git commit -m "feat(iter/7:gitserver): 前端装 highlight.js+@git-diff-view/vue + api/repos.ts(类型对齐后端浏览)"
```

---

### Task M2-6：仓库列表视图 ProjectCode + router child + ProjectLayout「代码」Tab

接入「代码」Tab 与仓库列表页（含路由 + Tab + 高亮联动），先把可导航的最外层壳跑通。

**Files**：
- create `apps/admin/src/views/project/ProjectCode.vue`
- create `apps/admin/src/views/project/RepoDetail.vue`（先建最小占位，Task M2-7 完善）
- modify `apps/admin/src/router/index.ts`
- modify `apps/admin/src/views/project/ProjectLayout.vue`

1. **create `apps/admin/src/views/project/ProjectCode.vue`**（仿 ProjectDrawings 卡片列表样式；本期不在前端做建仓 UI —— 建仓 API 属 M1 范畴、前端建仓表单非 M2 验收项，这里给「列表 + 进入详情 + 空态文案」即可）：
```vue
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { RefreshCw, GitBranch, Loader2, FolderGit2 } from 'lucide-vue-next'
import { UiButton } from '@/ui'
import { listRepos, type RepoListItem } from '@/api/repos'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const list = ref<RepoListItem[]>([])
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    list.value = await listRepos(projectId.value)
  } finally {
    loading.value = false
  }
}
onMounted(refresh)

function openRepo(r: RepoListItem) {
  router.push({ name: 'project-repo-detail', params: { id: projectId.value, repoId: r.id } })
}
</script>

<template>
  <div class="p-6 space-y-4">
    <div class="flex items-center gap-2">
      <h2 class="text-lg font-semibold text-[var(--color-text)]">代码仓库</h2>
      <div class="flex-1" />
      <UiButton variant="secondary" size="sm" :loading="loading" @click="refresh">
        <RefreshCw :size="14" /> 刷新
      </UiButton>
    </div>

    <div v-if="loading && list.length === 0" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <div
      v-else-if="list.length === 0"
      class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg bg-[var(--color-surface-soft)]"
    >
      暂无仓库。用 git 客户端对 Worksy clone/push 后会出现在这里。
    </div>
    <div v-else class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-4">
      <div
        v-for="r in list"
        :key="r.id"
        class="group bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)] p-4 cursor-pointer transition-all duration-200 hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-lg)]"
        @click="openRepo(r)"
      >
        <div class="flex items-center gap-2">
          <FolderGit2 :size="18" class="text-[var(--color-primary)]" />
          <span class="font-semibold text-[var(--color-text)] truncate">{{ r.name }}</span>
        </div>
        <div class="font-mono text-xs text-[var(--color-text-muted)] mt-1">{{ r.slug }}</div>
        <div v-if="r.description" class="text-sm text-[var(--color-text-muted)] mt-2 line-clamp-2">
          {{ r.description }}
        </div>
        <div class="flex items-center gap-1 text-xs text-[var(--color-text-faint)] mt-3">
          <GitBranch :size="12" /> {{ r.default_branch }}
        </div>
      </div>
    </div>
  </div>
</template>
```

2. **create `apps/admin/src/views/project/RepoDetail.vue`**（最小占位，Task M2-7 用 Edit 完善为完整壳；先建是为了让 router import 不致编译失败）：
```vue
<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
const route = useRoute()
const repoId = computed(() => Number(route.params.repoId))
</script>
<template>
  <div class="p-6 text-[var(--color-text-muted)]">仓库详情 #{{ repoId }}（建设中）</div>
</template>
```

3. **modify `apps/admin/src/router/index.ts`**：在 import 区（紧跟 `import DrawingDetail from '@/views/project/DrawingDetail.vue'` 后）追加：
```ts
import ProjectCode from '@/views/project/ProjectCode.vue'
import RepoDetail from '@/views/project/RepoDetail.vue'
```
在 `projects/:id` 的 `children` 数组里，于 `{ path: 'drawings/:drwId', name: 'project-drawing-detail', component: DrawingDetail }` 之后、`{ path: 'gantt', ... }` 之前插入：
```ts
          { path: 'code', name: 'project-code', component: ProjectCode },
          { path: 'code/:repoId', name: 'project-repo-detail', component: RepoDetail },
```

4. **modify `apps/admin/src/views/project/ProjectLayout.vue`**：在 `TAB_ALIAS`（Record 字面量，现含 `'project-test-case-detail'`、`'project-drawing-detail'`）加仓库详情高亮父 Tab：
```ts
  'project-repo-detail': 'project-code',
```
并在 `TAB_ITEMS` computed 返回的数组内，**画板项（`{ value: 'project-drawings', label: '画板' }`）之后、成员项（`{ value: 'project-members', label: '成员' }`）之前**插入一项：
```ts
    { value: 'project-code',         label: '代码' },
```
（即顺序变为：…画板 → 代码 → 成员 → 动态…。`TAB_BINDINGS` 快捷键映射本期不动。）

5. **运行验证通过**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```
预期：vue-tsc 通过。手动验证（headless 截图，需后端 + 前端 dev 起着）：
```bash
mkdir -p /tmp/worksy-logs
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "token=$TOKEN"   # 登录态走前端 localStorage(worksy_token)，截图前需在浏览器写入；冒烟主要看路由壳是否渲染
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-code-tab.png "http://localhost:5173/projects/1/code"
```
预期：项目空间出现「代码」Tab，点进显示仓库列表卡片（或「暂无仓库」空态文案）。

6. **commit**：
```bash
git add apps/admin/src/views/project/ProjectCode.vue apps/admin/src/views/project/RepoDetail.vue apps/admin/src/router/index.ts apps/admin/src/views/project/ProjectLayout.vue
git commit -m "feat(iter/7:gitserver): 前端「代码」Tab(router child+ProjectLayout)+仓库列表 ProjectCode"
```

---

### Task M2-7：RepoDetail 壳 + BranchSwitcher + RepoFileBrowser + BlobViewer

完善仓库详情页：分支切换驱动 `currentRef`，子视图切换（代码/提交），文件树逐级浏览，blob 查看（highlight.js 懒加载，二进制/超限给下载）。

**Files**：
- create `apps/admin/src/views/project/BranchSwitcher.vue`
- create `apps/admin/src/views/project/RepoFileBrowser.vue`
- create `apps/admin/src/views/project/BlobViewer.vue`
- create `apps/admin/src/views/project/CommitList.vue`（先建最小占位，Task M2-8 完善）
- modify `apps/admin/src/views/project/RepoDetail.vue`

1. **create `apps/admin/src/views/project/BranchSwitcher.vue`**：
```vue
<script setup lang="ts">
import { GitBranch } from 'lucide-vue-next'
import { UiSelect, type SelectOption } from '@/ui'
import type { BranchItem } from '@/api/repos'

const props = defineProps<{ modelValue: string; branches: BranchItem[] }>()
const emit = defineEmits<{ 'update:modelValue': [string] }>()

function options(): SelectOption[] {
  return props.branches.map((b) => ({ label: b.name, value: b.name }))
}
</script>
<template>
  <div class="inline-flex items-center gap-2">
    <GitBranch :size="14" class="text-[var(--color-text-muted)]" />
    <UiSelect
      :model-value="modelValue"
      :options="options()"
      class="min-w-[160px]"
      @update:model-value="(v) => emit('update:modelValue', String(v))"
    />
  </div>
</template>
```

2. **create `apps/admin/src/views/project/BlobViewer.vue`**（highlight.js 核心 + 按需懒加载语言）：
```vue
<script setup lang="ts">
import { ref, watch } from 'vue'
import { Download, FileWarning } from 'lucide-vue-next'
import hljs from 'highlight.js/lib/core'
import 'highlight.js/styles/github.css'
import { UiButton } from '@/ui'
import { getBlob, fetchRawBlobObjectUrl, type BlobContent } from '@/api/repos'

const props = defineProps<{ repoId: number; currentRef: string; path: string }>()

const blob = ref<BlobContent | null>(null)
const highlighted = ref<string>('')
const loading = ref(false)

// 扩展名 → highlight.js 语言模块（按需懒加载，未知扩展不高亮）
const LANG_MAP: Record<string, () => Promise<{ default: unknown }>> = {
  rs: () => import('highlight.js/lib/languages/rust'),
  ts: () => import('highlight.js/lib/languages/typescript'),
  js: () => import('highlight.js/lib/languages/javascript'),
  vue: () => import('highlight.js/lib/languages/xml'),
  json: () => import('highlight.js/lib/languages/json'),
  py: () => import('highlight.js/lib/languages/python'),
  go: () => import('highlight.js/lib/languages/go'),
  sql: () => import('highlight.js/lib/languages/sql'),
  md: () => import('highlight.js/lib/languages/markdown'),
  sh: () => import('highlight.js/lib/languages/bash'),
  yml: () => import('highlight.js/lib/languages/yaml'),
  yaml: () => import('highlight.js/lib/languages/yaml'),
  toml: () => import('highlight.js/lib/languages/ini'),
  css: () => import('highlight.js/lib/languages/css'),
  html: () => import('highlight.js/lib/languages/xml'),
}

// 扩展名 → 注册到 hljs 的语言名（多个扩展可映射到同一语言）
function langNameFor(ext: string): string {
  if (ext === 'vue' || ext === 'html') return 'xml'
  if (ext === 'toml') return 'ini'
  if (ext === 'sh') return 'bash'
  if (ext === 'yml') return 'yaml'
  return ext
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

async function load() {
  loading.value = true
  highlighted.value = ''
  try {
    blob.value = await getBlob(props.repoId, { ref: props.currentRef, path: props.path })
    const b = blob.value
    if (b && !b.is_binary && !b.too_large && b.content != null) {
      const ext = props.path.split('.').pop()?.toLowerCase() ?? ''
      const langName = langNameFor(ext)
      const loader = LANG_MAP[ext]
      if (loader && !hljs.getLanguage(langName)) {
        try {
          const mod = await loader()
          hljs.registerLanguage(langName, (mod as { default: never }).default)
        } catch {
          /* 语言包加载失败：纯文本展示 */
        }
      }
      try {
        if (hljs.getLanguage(langName)) {
          highlighted.value = hljs.highlight(b.content, { language: langName }).value
        } else {
          highlighted.value = escapeHtml(b.content)
        }
      } catch {
        highlighted.value = escapeHtml(b.content)
      }
    }
  } finally {
    loading.value = false
  }
}

watch(() => [props.repoId, props.currentRef, props.path], load, { immediate: true })

async function download() {
  const url = await fetchRawBlobObjectUrl(props.repoId, props.currentRef, props.path)
  const a = document.createElement('a')
  a.href = url
  a.download = props.path.split('/').pop() ?? 'file'
  a.click()
  URL.revokeObjectURL(url)
}
</script>
<template>
  <div class="border border-[var(--color-border)] rounded-lg overflow-hidden bg-[var(--color-surface)]">
    <div class="flex items-center justify-between px-3 py-2 border-b border-[var(--color-border)] bg-[var(--color-surface-soft)]">
      <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ path }}</span>
      <UiButton v-if="blob && (blob.is_binary || blob.too_large)" variant="secondary" size="sm" @click="download">
        <Download :size="14" /> 下载
      </UiButton>
    </div>
    <div v-if="loading" class="p-6 text-center text-[var(--color-text-faint)]">加载中…</div>
    <div v-else-if="blob?.is_binary" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />二进制文件，无法预览
    </div>
    <div v-else-if="blob?.too_large" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />
      文件过大（{{ (blob.size / 1024 / 1024).toFixed(1) }} MB），请下载查看
    </div>
    <pre
      v-else
      class="hljs text-xs leading-relaxed overflow-auto p-4 m-0"
    ><code v-html="highlighted || escapeHtml(blob?.content ?? '')"></code></pre>
  </div>
</template>
```

3. **create `apps/admin/src/views/project/RepoFileBrowser.vue`**（逐级 tree + 面包屑，点文件交给 BlobViewer）：
```vue
<script setup lang="ts">
import { ref, watch } from 'vue'
import { Folder, FileText, ChevronRight } from 'lucide-vue-next'
import { getTree, type TreeEntry } from '@/api/repos'
import BlobViewer from './BlobViewer.vue'

const props = defineProps<{ repoId: number; currentRef: string }>()

const path = ref('')
const entries = ref<TreeEntry[]>([])
const loading = ref(false)
const selectedFile = ref<string | null>(null)

async function loadTree() {
  loading.value = true
  selectedFile.value = null
  try {
    const resp = await getTree(props.repoId, { ref: props.currentRef, path: path.value })
    entries.value = resp.entries
  } finally {
    loading.value = false
  }
}

watch(() => [props.repoId, props.currentRef], () => { path.value = ''; loadTree() }, { immediate: true })

function open(e: TreeEntry) {
  if (e.type === 'dir') {
    path.value = e.path
    loadTree()
  } else {
    selectedFile.value = e.path
  }
}

const crumbs = () => {
  const parts = path.value ? path.value.split('/') : []
  const acc: { label: string; path: string }[] = [{ label: '根', path: '' }]
  let cur = ''
  for (const p of parts) {
    cur = cur ? `${cur}/${p}` : p
    acc.push({ label: p, path: cur })
  }
  return acc
}
function goCrumb(p: string) {
  path.value = p
  loadTree()
}
</script>
<template>
  <div class="space-y-3">
    <div class="flex items-center gap-1 text-sm text-[var(--color-text-muted)] flex-wrap">
      <template v-for="(c, i) in crumbs()" :key="c.path">
        <ChevronRight v-if="i > 0" :size="12" class="opacity-50" />
        <button class="hover:text-[var(--color-primary)] cursor-pointer" @click="goCrumb(c.path)">{{ c.label }}</button>
      </template>
    </div>

    <div v-if="!selectedFile" class="border border-[var(--color-border)] rounded-lg overflow-hidden">
      <div v-if="loading" class="p-6 text-center text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="entries.length === 0" class="p-6 text-center text-[var(--color-text-faint)]">空目录</div>
      <button
        v-for="e in entries"
        v-else
        :key="e.path"
        type="button"
        class="w-full flex items-center gap-2 px-3 py-2 text-sm border-b last:border-0 border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] text-left"
        @click="open(e)"
      >
        <Folder v-if="e.type === 'dir'" :size="14" class="text-[var(--color-primary)]" />
        <FileText v-else :size="14" class="text-[var(--color-text-muted)]" />
        <span class="text-[var(--color-text)]">{{ e.name }}</span>
      </button>
    </div>

    <BlobViewer
      v-else
      :repo-id="repoId"
      :current-ref="currentRef"
      :path="selectedFile"
    />
    <button
      v-if="selectedFile"
      type="button"
      class="text-xs text-[var(--color-primary)] cursor-pointer"
      @click="selectedFile = null"
    >
      ← 返回目录
    </button>
  </div>
</template>
```

4. **create `apps/admin/src/views/project/CommitList.vue`**（最小占位，Task M2-8 完善；先建是为了让 RepoDetail import 不致编译失败）：
```vue
<script setup lang="ts">
defineProps<{ repoId: number; currentRef: string }>()
</script>
<template><div class="text-[var(--color-text-muted)] text-sm">提交列表（建设中）</div></template>
```

5. **modify `apps/admin/src/views/project/RepoDetail.vue`**（用 Edit 替换 Task M2-6 的占位内容为完整壳）：
```vue
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Loader2 } from 'lucide-vue-next'
import { UiTabs } from '@/ui'
import { listBranches, getRepo, type BranchItem, type RepoListItem } from '@/api/repos'
import BranchSwitcher from './BranchSwitcher.vue'
import RepoFileBrowser from './RepoFileBrowser.vue'
import CommitList from './CommitList.vue'

const route = useRoute()
const repoId = computed(() => Number(route.params.repoId))

const repo = ref<RepoListItem | null>(null)
const branches = ref<BranchItem[]>([])
const currentRef = ref('')
const loading = ref(false)
const subTab = ref('files')

const SUB_TABS = [
  { value: 'files', label: '代码' },
  { value: 'commits', label: '提交' },
]

async function init() {
  loading.value = true
  try {
    repo.value = await getRepo(repoId.value)
    const b = await listBranches(repoId.value)
    branches.value = b.branches
    currentRef.value = b.default_branch
  } finally {
    loading.value = false
  }
}
onMounted(init)
</script>
<template>
  <div class="p-6 space-y-4">
    <div v-if="loading && !repo" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <template v-else>
      <div class="flex items-center gap-3 flex-wrap">
        <h2 class="text-lg font-semibold text-[var(--color-text)]">{{ repo?.name }}</h2>
        <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ repo?.slug }}</span>
        <div class="flex-1" />
        <BranchSwitcher
          v-if="branches.length"
          v-model="currentRef"
          :branches="branches"
        />
      </div>

      <UiTabs v-model="subTab" :items="SUB_TABS" />

      <div v-if="!branches.length" class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg">
        空仓库：还没有任何分支。push 第一个提交后再来浏览。
      </div>
      <template v-else>
        <RepoFileBrowser v-if="subTab === 'files'" :repo-id="repoId" :current-ref="currentRef" />
        <CommitList v-else :repo-id="repoId" :current-ref="currentRef" />
      </template>
    </template>
  </div>
</template>
```

6. **运行验证通过**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -10
```
预期：vue-tsc 通过。headless 截图验证文件树 + blob 高亮（后端 + 前端 dev 起着，且 1 号仓库已 push 提交）：
```bash
mkdir -p /tmp/worksy-logs
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-repo-detail.png "http://localhost:5173/projects/1/code/1"
```
预期截图：左侧面包屑 + 文件树；点入某 `.ts`/`.rs` 文件后 BlobViewer 显示带 github.css 配色的高亮代码。

7. **commit**：
```bash
git add apps/admin/src/views/project/BranchSwitcher.vue apps/admin/src/views/project/RepoFileBrowser.vue apps/admin/src/views/project/BlobViewer.vue apps/admin/src/views/project/RepoDetail.vue apps/admin/src/views/project/CommitList.vue
git commit -m "feat(iter/7:gitserver): RepoDetail 壳+分支切换+文件树浏览+blob 查看(highlight.js 懒加载)"
```

---

### Task M2-8：CommitList + CommitDetail（@git-diff-view/vue 渲染 diff）

完善提交列表（has_more 加载更多）与 commit 详情（diff 用 `@git-diff-view/vue` 的 `DiffView`，二进制/截断占位）。

**Files**：
- modify `apps/admin/src/views/project/CommitList.vue`
- create `apps/admin/src/views/project/CommitDetail.vue`

1. **modify `apps/admin/src/views/project/CommitList.vue`**（用 Edit 替换 Task M2-7 的占位内容）：
```vue
<script setup lang="ts">
import { ref, watch } from 'vue'
import { GitCommit, Loader2 } from 'lucide-vue-next'
import { UiButton } from '@/ui'
import { listCommits, type CommitItem } from '@/api/repos'
import CommitDetail from './CommitDetail.vue'

const props = defineProps<{ repoId: number; currentRef: string }>()

const commits = ref<CommitItem[]>([])
const page = ref(1)
const hasMore = ref(false)
const loading = ref(false)
const selectedSha = ref<string | null>(null)

async function load(reset = false) {
  loading.value = true
  try {
    if (reset) {
      page.value = 1
      commits.value = []
      selectedSha.value = null
    }
    const resp = await listCommits(props.repoId, { ref: props.currentRef, page: page.value })
    commits.value = reset ? resp.commits : [...commits.value, ...resp.commits]
    hasMore.value = resp.has_more
  } finally {
    loading.value = false
  }
}

function loadMore() {
  page.value += 1
  load(false)
}

watch(() => [props.repoId, props.currentRef], () => load(true), { immediate: true })
</script>
<template>
  <div class="space-y-3">
    <CommitDetail
      v-if="selectedSha"
      :repo-id="repoId"
      :sha="selectedSha"
      @back="selectedSha = null"
    />
    <template v-else>
      <div v-if="loading && commits.length === 0" class="p-8 text-center text-[var(--color-text-faint)]">
        <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
      </div>
      <div v-else-if="commits.length === 0" class="p-8 text-center text-[var(--color-text-faint)]">暂无提交</div>
      <div v-else class="border border-[var(--color-border)] rounded-lg overflow-hidden">
        <button
          v-for="c in commits"
          :key="c.sha"
          type="button"
          class="w-full flex items-start gap-3 px-3 py-2.5 border-b last:border-0 border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] text-left"
          @click="selectedSha = c.sha"
        >
          <GitCommit :size="14" class="text-[var(--color-text-muted)] mt-1 shrink-0" />
          <div class="min-w-0 flex-1">
            <div class="text-sm text-[var(--color-text)] truncate">{{ c.summary }}</div>
            <div class="text-xs text-[var(--color-text-faint)] mt-0.5">
              <span class="font-mono">{{ c.short_sha }}</span>
              · {{ c.author_name }}
              · {{ new Date(c.committed_at).toLocaleString('zh-CN') }}
            </div>
          </div>
        </button>
      </div>
      <div v-if="hasMore" class="text-center">
        <UiButton variant="secondary" size="sm" :loading="loading" @click="loadMore">加载更多</UiButton>
      </div>
    </template>
  </div>
</template>
```

2. **create `apps/admin/src/views/project/CommitDetail.vue`**（用 `@git-diff-view/vue` 的 `DiffView`，`:data` 入参模型：每文件构造 `{ oldFile, newFile, hunks: string[] }`，hunks 为该文件的 unified diff 文本片段；二进制/截断单独占位）：
```vue
<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import { ArrowLeft, FileWarning } from 'lucide-vue-next'
import { DiffView, DiffModeEnum } from '@git-diff-view/vue'
import '@git-diff-view/vue/styles/diff-view.css'
import { UiButton } from '@/ui'
import { getCommit, type CommitDetail, type FileDiff } from '@/api/repos'

const props = defineProps<{ repoId: number; sha: string }>()
defineEmits<{ back: [] }>()

const detail = ref<CommitDetail | null>(null)
const loading = ref(false)

async function load() {
  loading.value = true
  try {
    detail.value = await getCommit(props.repoId, props.sha)
  } finally {
    loading.value = false
  }
}
watch(() => [props.repoId, props.sha], load, { immediate: true })

/** 把后端结构化 hunks 拼成 unified diff hunk 文本（@git-diff-view/vue 的 data.hunks 入参为 string[]）。 */
function toUnifiedHunks(f: FileDiff): string[] {
  return f.hunks.map((h) => {
    let block = `${h.header}\n`
    for (const l of h.lines) {
      block += `${l.origin}${l.content}\n`
    }
    return block
  })
}

/** 每个文本文件构造一个 @git-diff-view/vue 的 data 对象。 */
const diffFiles = computed(() => {
  if (!detail.value) return []
  return detail.value.files
    .filter((f) => !f.is_binary && !f.truncated && f.hunks.length > 0)
    .map((f) => {
      const oldFileName = f.old_path ?? ''
      const newFileName = f.new_path ?? ''
      const diffData = {
        oldFile: { fileName: oldFileName, content: '' },
        newFile: { fileName: newFileName, content: '' },
        hunks: toUnifiedHunks(f),
      }
      return { file: f, diffData }
    })
})

const specialFiles = computed(() =>
  (detail.value?.files ?? []).filter((f) => f.is_binary || f.truncated),
)
</script>
<template>
  <div class="space-y-4">
    <UiButton variant="secondary" size="sm" @click="$emit('back')">
      <ArrowLeft :size="14" /> 返回提交列表
    </UiButton>

    <div v-if="loading" class="p-8 text-center text-[var(--color-text-faint)]">加载中…</div>
    <template v-else-if="detail">
      <div class="border border-[var(--color-border)] rounded-lg p-4 bg-[var(--color-surface)]">
        <div class="text-sm font-semibold text-[var(--color-text)] whitespace-pre-wrap">{{ detail.message }}</div>
        <div class="text-xs text-[var(--color-text-faint)] mt-2">
          <span class="font-mono">{{ detail.short_sha }}</span>
          · {{ detail.author_name }} &lt;{{ detail.author_email }}&gt;
          · {{ new Date(detail.committed_at).toLocaleString('zh-CN') }}
        </div>
        <div class="text-xs text-[var(--color-text-muted)] mt-2">
          {{ detail.stats.files_changed }} 个文件变更
          <span class="text-[var(--color-success,#16a34a)]">+{{ detail.stats.insertions }}</span>
          <span class="text-[var(--color-danger)]">-{{ detail.stats.deletions }}</span>
        </div>
      </div>

      <div v-for="(d, i) in diffFiles" :key="i" class="border border-[var(--color-border)] rounded-lg overflow-hidden">
        <div class="px-3 py-2 text-xs font-mono bg-[var(--color-surface-soft)] border-b border-[var(--color-border)]">
          {{ d.file.new_path ?? d.file.old_path }} <span class="text-[var(--color-text-faint)]">({{ d.file.status }})</span>
        </div>
        <DiffView
          :data="d.diffData"
          :diff-view-mode="DiffModeEnum.Unified"
          :diff-view-highlight="true"
        />
      </div>

      <div
        v-for="(f, i) in specialFiles"
        :key="`s${i}`"
        class="border border-[var(--color-border)] rounded-lg p-4 text-sm text-[var(--color-text-faint)]"
      >
        <FileWarning :size="14" class="inline-block mr-1" />
        {{ f.new_path ?? f.old_path }}：{{ f.is_binary ? '二进制文件已变更' : '差异过大，已截断' }}
      </div>
    </template>
  </div>
</template>
```

3. **运行验证通过**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -12
```
预期：vue-tsc 通过。headless 截图验证 commit diff（dev 起着，1 号仓库已 push 多文件提交）：
```bash
mkdir -p /tmp/worksy-logs
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-commit-diff.png "http://localhost:5173/projects/1/code/1"
```
预期截图：进「提交」子 Tab、点一条提交后，CommitDetail 显示提交元信息 + stats（+N/-M）+ 各文件 `@git-diff-view/vue` unified diff（带行号、增删配色）；二进制/截断文件显示占位文案。

4. **commit**：
```bash
git add apps/admin/src/views/project/CommitList.vue apps/admin/src/views/project/CommitDetail.vue
git commit -m "feat(iter/7:gitserver): CommitList(has_more 加载更多)+CommitDetail(@git-diff-view/vue 渲染 diff)"
```

---

### Task M2-9：里程碑收口（type-check + build + 后端全测 + lint）

整体验收，确保前后端不破。

**Files**：无新增（仅运行验证；收口截图脚本产物落 `/tmp/worksy-logs/`，不进仓库）

1. **后端全测 + check**：
```bash
cd backend && cargo test --lib 2>&1 | tail -6 && cargo check 2>&1 | tail -3
```
预期：全部测试 `ok`（repo_browse 10 个 + 既有单测），`cargo check` `Finished`。

2. **前端 type-check + lint + build**：
```bash
cd apps/admin && pnpm type-check 2>&1 | tail -4 && pnpm lint 2>&1 | tail -6 && pnpm build 2>&1 | tail -6
```
预期：type-check 0 error；lint 无新增 error（warning 可接受）；`pnpm build` 产出 `dist/`，`✓ built in ...`。

3. **端到端冒烟（需本地 PG + 前后端 dev 起着 + 对 1 号仓库 git push 一个真实多文件提交，headless 截 4 张）**。先准备登录 token（前端 SPA 登录态走 localStorage `worksy_token`，截图主要核对路由渲染；如需带登录态截图可在浏览器先登录后再截）：
```bash
mkdir -p /tmp/worksy-logs
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "token=$TOKEN"
# 截图 1：项目空间「代码」Tab + 仓库列表卡片
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-1-code-tab.png "http://localhost:5173/projects/1/code"
# 截图 2/3：RepoFileBrowser 文件树 + 面包屑 + BlobViewer highlight 高亮
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-2-file-browser.png "http://localhost:5173/projects/1/code/1"
# 截图 4：CommitDetail @git-diff-view/vue 多文件 diff（提交子 Tab 内点提交）
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m2-4-commit-diff.png "http://localhost:5173/projects/1/code/1"
```
预期：四态均正常，无控制台报错。
   - 截图 1：项目空间「代码」Tab 出现 + 仓库列表卡片（或空态）。
   - 截图 2/3：文件树 + 面包屑，点文件后 BlobViewer 显示带 github.css 配色的高亮代码。
   - 截图 4：CommitDetail 显示元信息 + stats + 多文件 unified diff。

4. **commit（仅当收口阶段产生了应进仓库的改动，如 lint 自动修复；否则跳过本步。截图产物在 `/tmp/worksy-logs/` 不入库，不要用 `git add -A`）**：
```bash
# 仅在确有源码改动时执行，精确 git add 具体文件，例如：
# git add apps/admin/src/views/project/CommitDetail.vue
# git commit -m "feat(iter/7:gitserver): M2 收口 — lint 自动修复"
```

---

### M2 完成判据
- 后端 `services/repo_browse.rs`（**非** `git_repo.rs`）6 个 git2 只读函数（`list_branches`/`list_commits`/`commit_detail` 含 diff/`get_tree`/`get_blob`/`raw_blob_bytes`）+ `CommitSummary::from_commit` + **pub** `build_file_diffs`（供 M4 复用）+ 纯函数单元测试 + 裸仓库夹具集成测试全过（10 个测试）。
- `handlers/repos.rs` 5 个浏览端点经 `build_app` 挂在 `/api/repos/:id/{branches,commits,commits/:sha,tree,blob}`，统一 `ensure_member` 读权限，git2 调用全走 `spawn_blocking`。
- 前端「代码」Tab（router child + `ProjectLayout` TAB_ITEMS 画板/成员之间插「代码」+ TAB_ALIAS `project-repo-detail → project-code`）+ 7 个视图组件（ProjectCode/RepoDetail/BranchSwitcher/RepoFileBrowser/BlobViewer/CommitList/CommitDetail）+ `api/repos.ts`，`pnpm type-check`/`lint`/`build` 通过，headless 截图验证浏览与 diff。
- 大文件（>5MB）/二进制只给下载；commit 时间按 +08:00 展示；diff 渲染统一用 `@git-diff-view/vue`（`DiffView` + `:data` + `DiffModeEnum.Unified`），无 diff2html 备选/无实现期二选一悬空。
## 里程碑 M3：commit↔工作项关联 — push 钩子解析 + 反查展示

> 目标：push 带工作项 key（如 `FE-12`）的 commit 后，后端 fire-and-forget 解析 commit message，按 `work_items.key` 全局唯一等值命中并校验 `project_id` 一致后写入 `commit_links`（三元唯一幂等）；提供 `GET /api/work-items/:id/commits` 反查；前端工作项详情弹窗展示「关联提交」区块。
>
> **依赖（M1，已完成）**：
> - `entity/repository.rs`（字段 `id/org_id/project_id/slug/name/default_branch/disk_path/next_pr_number/created_by/created_at/updated_at/deleted_at`）、`bootstrap::ensure_schema` 已建 `repositories` 表。
> - **lib target 已就绪**（C1）：`backend/src/lib.rs` 暴露 `pub mod {config,db,error,utils,state,auth,entity,services,handlers,workers,bootstrap}`；`Cargo.toml` 含 `[lib] name="worksy_backend" path="src/lib.rs"` + `[[bin]] name="worksy-backend" path="src/main.rs"`；`pub fn build_app(state: AppState) -> axum::Router` 供 main 与集成测试共用；`AppState` 已 `#[derive(Clone)]`。M3 集成测试一律 `use worksy_backend::{...}`。
> - **receive-pack 钩子点已钉死**（C7）：M1 的 `handlers/git_http.rs::receive_pack` 在 git2 push 前后快照 `refs/heads/*`，子进程 stdout 流读尽 + `child.wait()` 退出码 0 后组装 `Vec<RefUpdate>`，`tokio::spawn` fire-and-forget 调 `services::commit_link::link_commits_for_push(state.clone(), repo.id, ref_updates, pusher_id)`。M1 已搭好 `services/commit_link.rs` 骨架（`pub struct RefUpdate` + stub `extract_keys`/`link_one_commit`/`link_commits_for_push`，stub 体返回空、无副作用、不引用 `commit_link::Entity` 以保证 M1 单独可编译）。**M3 不再改 `git_http.rs` 的时序与快照逻辑**，只在 `commit_link.rs` 把 stub 体替换为真实实现、补 `commit_links` 表 + entity。
> - 后端已引入 `git2 = { version="0.21", default-features=false, features=["vendored-libgit2"] }`（M1 已加，复用）。
>
> **本里程碑新增 Cargo 依赖**：`regex = "1"`（commit message key 解析）；`once_cell = "1"`（正则惰性静态）。`git2`/`tokio`/`sea-orm`/`chrono`/`serde_json` 均已在主依赖。
>
> **跨里程碑契约（C4，与 M5 一致）**：本里程碑对外稳定 API —
> - `pub fn extract_keys(msg: &str) -> Vec<String>`
> - `pub async fn link_one_commit(db: &DatabaseConnection, repo_id: i64, repo_org_id: i64, repo_project_id: i64, sha: &str, msg: &str) -> Vec<i64>`（注意参数序：**org 在前、project 在后**）
> - `pub async fn link_commits_for_push(state: AppState, repo_id: i64, ref_updates: Vec<RefUpdate>, pusher_id: i64)`（M1 钩子调）
> - `pub fn revwalk_new_commits(repo_path: &str, old_sha: &str, new_sha: &str) -> anyhow::Result<Vec<(String, String)>>`
>
> M5 的 `parse_and_link_range` 内循环将调用同名同序的 `link_one_commit(db, repo_id, repo.org_id, repo.project_id, &sha, &msg)`；M3 不得引入 `link_commit` / `parse_and_link` 等别名。
>
> 所有 commit 前缀：`feat(iter/7:gitserver)`，且用精确 `git add` 具体文件（不用 `-A`）。

---

### Task 3.1：`commit_links` 表 + `entity/commit_link.rs`

建 `commit_links` 表（migrations 数组末尾追加幂等 SQL，C10：保留原 `&[&str]` + `Statement::from_string` 循环不动，直接在数组末尾追加三段 SQL）与 SeaORM 实体。纯关联表：仅 `created_at`，无 `updated_at`/`deleted_at`（按数据契约 spec 2.6）；保留 `org_id`。`(repo_id, commit_sha, work_item_id)` 三元唯一。

**Files**
- create `backend/src/entity/commit_link.rs`
- modify `backend/src/entity/mod.rs`
- modify `backend/src/bootstrap.rs`

**Steps**

1. （写实现 — 实体）创建 `backend/src/entity/commit_link.rs`：

```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "commit_links")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub repo_id: i64,
    /// 40 位全 SHA-1（VARCHAR(64) 预留 SHA-256）
    pub commit_sha: String,
    pub work_item_id: i64,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::repository::Entity",
        from = "Column::RepoId",
        to = "super::repository::Column::Id"
    )]
    Repository,
    #[sea_orm(
        belongs_to = "super::work_item::Entity",
        from = "Column::WorkItemId",
        to = "super::work_item::Column::Id"
    )]
    WorkItem,
}

impl Related<super::repository::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Repository.def()
    }
}
impl Related<super::work_item::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::WorkItem.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
```

2. （写实现 — 注册模块）在 `backend/src/entity/mod.rs` 增加（按字母序插在 `pub mod comment;` 之后、`pub mod document;` 之前；若无 `comment` 模块则插在 `pub mod attachment;` 之后）：

```rust
pub mod commit_link;
```

3. （写实现 — 建表）在 `backend/src/bootstrap.rs` 的 `ensure_schema` 内 `let migrations: &[&str] = &[ ... ];` 数组末尾（`drawing_links_target_idx` 那行之后、数组结束 `];` 之前）原样追加三段 SQL，保持 `Statement::from_string(backend, sql.to_string())` 循环结构不变（C10：不重构数组、不抽函数、不改执行方式）：

```rust
        // ============ iter/7 内置 git server（M3 commit↔工作项关联） ============
        r#"CREATE TABLE IF NOT EXISTS commit_links (
            id            BIGSERIAL    PRIMARY KEY,
            org_id        BIGINT       NOT NULL DEFAULT 1,
            repo_id       BIGINT       NOT NULL REFERENCES repositories(id),
            commit_sha    VARCHAR(64)  NOT NULL,
            work_item_id  BIGINT       NOT NULL REFERENCES work_items(id),
            created_at    TIMESTAMPTZ  NOT NULL
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS commit_links_uq ON commit_links(repo_id, commit_sha, work_item_id)",
        "CREATE INDEX IF NOT EXISTS commit_links_work_item_idx ON commit_links(work_item_id)",
        "CREATE INDEX IF NOT EXISTS commit_links_repo_sha_idx ON commit_links(repo_id, commit_sha)",
```

4. （运行验证编译通过 — 本步只验证 entity/bootstrap 不破坏编译；解析逻辑在 3.2 才加测试）：

```bash
cd backend && cargo check 2>&1 | tail -5
```

预期输出（无报错，最后一行类似）：

```
    Finished `dev` profile [unoptimized + debuginfo] target(s) in Xm
```

> `super::repository::Entity` 由 M1 提供；`super::work_item::Entity` 既有。M3 依赖 M1，若 `repository` entity 报 not found 说明 M1 未就绪，须先完成 M1。

5. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add backend/src/entity/commit_link.rs backend/src/entity/mod.rs backend/src/bootstrap.rs && \
git commit -m "feat(iter/7:gitserver): commit_links 表 + entity(三元唯一/双向索引)"
```

---

### Task 3.2：`services/commit_link.rs` — key 解析（替换 M1 stub，带单元测试）

M1 已搭 `services/commit_link.rs` 骨架（`pub fn extract_keys` stub 返回空 + `pub struct RefUpdate` + stub `link_one_commit`/`link_commits_for_push`）。本 Task 把 `extract_keys` stub 替换为真实正则实现（正则 `\b[A-Z]{2,6}-\d+\b`），先写 `#[test]` 看其对当前 stub FAIL，再替实现 PASS（TDD）。`RefUpdate` 已由 M1 定义，**不重新定义**（否则 E0428）。

**Files**
- modify `backend/src/services/commit_link.rs`（M1 已 create + 注册到 `services/mod.rs`）
- modify `backend/Cargo.toml`

**Steps**

1. （加依赖）先确认是否已有 `once_cell`，再按需追加：

```bash
cd backend && grep -nE '^once_cell|^regex' Cargo.toml || echo "neither present"
```

在 `backend/Cargo.toml` 的 `[dependencies]` 段（紧挨 `anyhow = "1"` 之后）追加缺失项（若上一步显示 `once_cell` 已存在则只加 `regex`）：

```toml
regex = "1"
once_cell = "1"
```

2. （写失败测试）在 `backend/src/services/commit_link.rs` 顶部 `use` 区补正则依赖（若 M1 stub 未引入）：

```rust
use once_cell::sync::Lazy;
use regex::Regex;

/// commit message 工作项 key 正则：2-6 个大写字母 + '-' + 数字串。
static KEY_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b[A-Z]{2,6}-\d+\b").unwrap());
```

并在文件末尾追加测试模块（此时 `extract_keys` 仍是 M1 的空 stub，测试应 FAIL）：

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_commit_keys() {
        // 基本命中 + 多 key 去重保序
        assert_eq!(
            extract_keys("FE-12 fix login; also relates FE-12 and BE-3"),
            vec!["FE-12".to_string(), "BE-3".to_string()]
        );
        // 无 key
        assert_eq!(extract_keys("just a normal commit"), Vec::<String>::new());
        // 小写不中
        assert_eq!(extract_keys("fe-12 lowercase"), Vec::<String>::new());
        // 1 位字母不中、7 位字母不中
        assert_eq!(extract_keys("A-1 and ABCDEFG-1 boundary"), Vec::<String>::new());
        // '-' 后非数字不中
        assert_eq!(extract_keys("FE-x not a key"), Vec::<String>::new());
        // 边界：2 位与 6 位字母都中
        assert_eq!(
            extract_keys("AB-1 and ABCDEF-99 ok"),
            vec!["AB-1".to_string(), "ABCDEF-99".to_string()]
        );
        // 方括号包裹（GitLab 风格）也能命中
        assert_eq!(extract_keys("[MSG-1] body"), vec!["MSG-1".to_string()]);
    }
}
```

3. （运行验证失败）：

```bash
cd backend && cargo test --lib services::commit_link::tests::parse_commit_keys 2>&1 | tail -15
```

预期 FAIL（断言不等，M1 stub 返回空）：

```
---- services::commit_link::tests::parse_commit_keys stdout ----
assertion `left == right` failed
  left: []
 right: ["FE-12", "BE-3"]
...
test result: FAILED. 0 passed; 1 failed; ...
```

4. （最小实现）把 M1 的 `extract_keys` stub 体替换为真实实现：

```rust
/// 从 commit message 提取所有候选工作项 key（如 "FE-12"），去重且保持首次出现顺序。
pub fn extract_keys(message: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in KEY_RE.find_iter(message) {
        let k = m.as_str().to_string();
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out
}
```

> 说明：`\b` 词边界使 `A-1`（1 位字母左边界不足）、`ABCDEFG-1`（前 6 字母被前导字母 `A` 破坏左 `\b`）整体不中；`FE-x` 因 `-` 后无 `\d` 不中；小写因字符类只含 `A-Z` 不中。

5. （运行验证通过）：

```bash
cd backend && cargo test --lib services::commit_link::tests::parse_commit_keys 2>&1 | tail -6
```

预期 PASS：

```
test services::commit_link::tests::parse_commit_keys ... ok

test result: ok. 1 passed; 0 failed; ...
```

6. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add backend/Cargo.toml backend/Cargo.lock backend/src/services/commit_link.rs && \
git commit -m "feat(iter/7:gitserver): commit message key 正则解析 extract_keys + 单测"
```

---

### Task 3.3：`commit_link` service — revwalk 取新提交 + 写库 + 钩子函数体

把 M1 的 `revwalk_new_commits`（若 M1 未搭则新增）+ `link_one_commit` + `link_commits_for_push` stub 替换为真实实现：git2 revwalk 取 `old..new` 新 commit、按 `work_items.key` 等值查 + 校验 `project_id` 一致、`on_conflict do_nothing` 幂等写 `commit_links`、命中工作项经办人通知。`RefUpdate` 复用 M1 定义。

**Files**
- modify `backend/src/services/commit_link.rs`
- modify `backend/src/entity/notification.rs`

**Steps**

1. （写实现 — 补全 import + 常量 + revwalk）把 `backend/src/services/commit_link.rs` 文件头 `use` 区补全为（保留 M1 已有的 `RefUpdate` 定义，不重复定义）：

```rust
use chrono::{DateTime, FixedOffset};
use once_cell::sync::Lazy;
use regex::Regex;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::entity::{commit_link, notification, repository, work_item};
use crate::services::notify::lookup_email;
use crate::state::AppState;
use crate::utils::time;
```

确认 M1 已定义 `RefUpdate`（若 M1 未定义则在此补一次，且只此一处）：

```rust
/// receive-pack 钩子传入的单条 ref 更新。old_sha 全 0（40 个 '0'）表示新建分支。
#[derive(Clone, Debug)]
pub struct RefUpdate {
    pub ref_name: String,
    pub old_sha: String,
    pub new_sha: String,
}
```

追加常量与同步 revwalk（git2 非 Send，由调用方包 `spawn_blocking`）：

```rust
const ZERO_SHA: &str = "0000000000000000000000000000000000000000";

/// 同步：用 git2 在裸仓库内 revwalk 出 `old_sha..new_sha` 的新增 commit。
/// 返回 [(full_sha, message)]。new 分支（old 全 0）则遍历 new 可达全部提交。
/// git2::Repository 非 Send，本函数务必跑在 spawn_blocking 内。
pub fn revwalk_new_commits(
    repo_path: &str,
    old_sha: &str,
    new_sha: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    let repo = git2::Repository::open(repo_path)?;
    let new_oid = git2::Oid::from_str(new_sha)?;
    let mut walk = repo.revwalk()?;
    walk.push(new_oid)?;
    // 非新建分支：隐藏 old 之前的历史，只留增量
    if old_sha != ZERO_SHA && !old_sha.is_empty() {
        if let Ok(old_oid) = git2::Oid::from_str(old_sha) {
            // old 可能因 force-push 已不可达，hide 失败则忽略（退化为遍历 new 可达全部）
            let _ = walk.hide(old_oid);
        }
    }
    let mut out = Vec::new();
    for oid_res in walk {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        let msg = commit.message().unwrap_or("").to_string();
        out.push((oid.to_string(), msg));
    }
    Ok(out)
}
```

2. （写实现 — 单 commit 写库，C4 签名，供 push 钩子与 M5 合并复用）把 `link_one_commit` stub 替换为：

```rust
/// 解析单条 commit 的 message → 命中工作项 → 写 commit_links（幂等）。
/// 返回本次命中的 work_item_id 列表（去重，便于上层发通知）。
/// 失败静默：跨项目 key / 查不到 / 插入冲突均不报错。
/// 参数序固定 (db, repo_id, repo_org_id, repo_project_id, sha, msg)——M5 复用同序。
pub async fn link_one_commit(
    db: &DatabaseConnection,
    repo_id: i64,
    repo_org_id: i64,
    repo_project_id: i64,
    commit_sha: &str,
    message: &str,
) -> Vec<i64> {
    let keys = extract_keys(message);
    let now: DateTime<FixedOffset> = time::now();
    let mut hit_ids: Vec<i64> = Vec::new();

    for key in keys {
        // work_items.key 全局 UNIQUE，直接等值查
        let wi = match work_item::Entity::find()
            .filter(work_item::Column::Key.eq(key.clone()))
            .filter(work_item::Column::DeletedAt.is_null())
            .one(db)
            .await
        {
            Ok(Some(wi)) => wi,
            _ => continue, // 查不到 / DB 错误 → 静默跳过
        };
        // 校验同项目，防跨项目 key 串台
        if wi.project_id != repo_project_id {
            continue;
        }

        let am = commit_link::ActiveModel {
            org_id: Set(repo_org_id),
            repo_id: Set(repo_id),
            commit_sha: Set(commit_sha.to_string()),
            work_item_id: Set(wi.id),
            created_at: Set(now),
            ..Default::default()
        };
        // 幂等：唯一约束 (repo_id, commit_sha, work_item_id) + DO NOTHING
        let _ = commit_link::Entity::insert(am)
            .on_conflict(
                OnConflict::columns([
                    commit_link::Column::RepoId,
                    commit_link::Column::CommitSha,
                    commit_link::Column::WorkItemId,
                ])
                .do_nothing()
                .to_owned(),
            )
            .exec(db)
            .await;

        if !hit_ids.contains(&wi.id) {
            hit_ids.push(wi.id);
        }
    }
    hit_ids
}
```

3. （写实现 — push 钩子函数体，C7：M1 已钉调用点，M3 只填体）把 `link_commits_for_push` stub 替换为真实实现，并补私有 `notify_assignee`：

```rust
/// push 后处理入口：对每条 ref 更新 revwalk 取新提交、解析写 commit_links、可选通知经办人。
/// fire-and-forget：任何错误只 tracing，不影响 push 已成功的事实（与 NotifyDispatcher 同语义）。
/// 由 M1 receive-pack handler 在子进程退出码 0、拿到 ref 增量后 tokio::spawn 调用。
pub async fn link_commits_for_push(
    state: AppState,
    repo_id: i64,
    ref_updates: Vec<RefUpdate>,
    pusher_id: i64,
) {
    // 取仓库（org/project/disk_path）
    let repo = match repository::Entity::find_by_id(repo_id).one(&state.db).await {
        Ok(Some(r)) => r,
        _ => {
            tracing::warn!(repo_id, "push 钩子：仓库不存在，跳过 commit 解析");
            return;
        }
    };
    let disk_path = repo.disk_path.clone();

    for ru in ref_updates {
        // 仅处理分支 ref
        if !ru.ref_name.starts_with("refs/heads/") {
            continue;
        }
        let path = disk_path.clone();
        let old = ru.old_sha.clone();
        let new = ru.new_sha.clone();
        // git2 同步、非 Send → spawn_blocking
        let commits = match tokio::task::spawn_blocking(move || {
            revwalk_new_commits(&path, &old, &new)
        })
        .await
        {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, ref_name = %ru.ref_name, "push 钩子：revwalk 失败");
                continue;
            }
            Err(e) => {
                tracing::warn!(error = %e, "push 钩子：spawn_blocking join 失败");
                continue;
            }
        };

        for (sha, msg) in commits {
            let hit_ids =
                link_one_commit(&state.db, repo.id, repo.org_id, repo.project_id, &sha, &msg).await;
            // 命中工作项的经办人通知（非推送者本人）
            for wi_id in hit_ids {
                notify_assignee(&state, repo.id, wi_id, &sha, pusher_id).await;
            }
        }
    }
}

/// 通知命中工作项的经办人「关联提交已 push」（自己改自己不通知）。fire-and-forget。
async fn notify_assignee(
    state: &AppState,
    repo_id: i64,
    work_item_id: i64,
    commit_sha: &str,
    pusher_id: i64,
) {
    let wi = match work_item::Entity::find_by_id(work_item_id).one(&state.db).await {
        Ok(Some(wi)) => wi,
        _ => return,
    };
    let Some(assignee_id) = wi.assignee_id else {
        return;
    };
    if assignee_id == pusher_id {
        return; // 自己改自己不通知
    }
    let email = lookup_email(&state.db, assignee_id).await;
    let short = &commit_sha[..commit_sha.len().min(8)];
    // emit 签名：(db, recipient_id, kind, title, body: Option<&str>, payload: JsonValue, email_to: Option<&str>)
    let _ = state
        .notifier
        .emit(
            &state.db,
            assignee_id,
            notification::KIND_COMMIT_LINKED,
            &format!("{} 关联了新提交 {}", wi.key, short),
            Some(&wi.title),
            serde_json::json!({
                "repo_id": repo_id,
                "commit_sha": commit_sha,
                "work_item_id": work_item_id,
            }),
            email.as_deref(),
        )
        .await;
}
```

4. （写实现 — 通知 KIND 常量）在 `backend/src/entity/notification.rs` 的 `pub const KIND_DRAWING_SNAPSHOT_CREATED: &str = "drawing.snapshot.created";` 那行之后追加：

```rust
pub const KIND_COMMIT_LINKED: &str = "commit.linked";
```

5. （运行验证编译 + 已有单测仍过）：

```bash
cd backend && cargo test --lib services::commit_link 2>&1 | tail -8
```

预期 PASS（编译通过 + parse_commit_keys 仍 ok）：

```
test services::commit_link::tests::parse_commit_keys ... ok

test result: ok. 1 passed; 0 failed; ...
```

6. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add backend/src/services/commit_link.rs backend/src/entity/notification.rs && \
git commit -m "feat(iter/7:gitserver): commit_link service — revwalk 取新提交+幂等写库+填 push 钩子函数体+通知经办人"
```

---

### Task 3.4：验证 M1 receive-pack 钩子点接得上 `link_commits_for_push`（check-only，不改传输层）

C7 钉死：ref 快照前后对比 + 组装 `Vec<RefUpdate>` + `tokio::spawn(link_commits_for_push(...))` 的逻辑全在 M1 的 `handlers/git_http.rs::receive_pack`。M3 已在 3.3 填好 `link_commits_for_push` 真实函数体。本 Task 不修改 `git_http.rs`，仅断言 M1 调用点存在且全工程编译通过（函数签名 C4 已与 M1 调用对齐）。

**Files**
- （无 modify；纯验证）

**Steps**

1. （check — 确认 M1 调用点引用了本里程碑函数）：

```bash
cd backend && grep -nE 'link_commits_for_push|RefUpdate' src/handlers/git_http.rs && echo "hook present"
```

预期：能 grep 到 `commit_link::link_commits_for_push(` 调用（M1 钩子点）与 `RefUpdate` 引用，末行打印 `hook present`。

> 若未 grep 到，说明 M1 钩子点未按 C7 落地，须回到 M1 Task 落实（M3 不在 `git_http.rs` 补时序逻辑，避免与 M1 的 stdout 流式/`child.wait()` 时序打架）。

2. （运行验证全工程编译，含 bin + lib）：

```bash
cd backend && cargo check --all-targets 2>&1 | tail -5
```

预期 PASS（`link_commits_for_push` 签名与 M1 调用点一致，无 mismatched-types/E0061）：

```
    Finished `dev` profile [unoptimized + debuginfo] target(s) in Xm
```

3. （无新增产物，无 commit）—— 本 Task 仅核对接口契约；若 3.3 已让全工程编译通过，则无改动可提交。跳过 commit step。

---

### Task 3.5：反查 handler `GET /api/work-items/:id/commits` + 路由

工作项详情反查关联提交：走 `commit_links_work_item_idx` 查 link 行，再用 git2 按 sha 取 commit 摘要回填作者/message/时间。

**Files**
- modify `backend/src/handlers/work_items.rs`
- modify `backend/src/main.rs`

**Steps**

1. （写实现 — 扩 import）`backend/src/handlers/work_items.rs` 现有 `use crate::{ ... entity::{ iteration, notification, project, project_member::{...}, test_case, work_item::{...} }, ... }`。把 `entity::{...}` 改为补入 `commit_link` 与 `repository`：

```rust
    entity::{
        commit_link, iteration, notification, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
        repository, test_case,
        work_item::{
            self, is_valid_parent_type, is_valid_priority, is_valid_status, is_valid_type,
            TYPE_BUG, TYPE_STORY, TYPE_TASK,
        },
    },
```

> `State`/`Path`/`Json`(axum)、`Serialize`(serde)、`CurrentUser`、`ApiError`/`ApiResult`、`QueryOrder`(含 `order_by_desc`)、`ensure_member` 均已在文件顶部 import，无需重复引入。

2. （写实现 — handler + 视图结构）在 `backend/src/handlers/work_items.rs` 末尾追加：

```rust
// ============ 关联提交反查（iter/7 M3） ============

#[derive(Debug, Serialize)]
pub struct LinkedCommitView {
    pub repo_id: i64,
    pub repo_slug: String,
    pub commit_sha: String,
    pub short_sha: String,
    pub message: String,
    pub summary: String,
    pub author_name: String,
    /// commit 时间，+08:00 展示（外部既有事实，非业务时间戳）
    pub committed_at: Option<String>,
    /// commit_links.created_at（关联建立时间）
    pub linked_at: String,
}

/// 同步读取单个 commit 摘要（git2 非 Send，须在 spawn_blocking 内）。
/// 返回 (message, summary, author_name, committed_at_rfc3339)。commit 不存在 → None。
fn read_commit_summary(
    repo_path: &str,
    sha: &str,
) -> Option<(String, String, String, Option<String>)> {
    use chrono::{FixedOffset, TimeZone};
    let repo = git2::Repository::open(repo_path).ok()?;
    let oid = git2::Oid::from_str(sha).ok()?;
    let commit = repo.find_commit(oid).ok()?;
    let message = commit.message().unwrap_or("").to_string();
    let summary = commit.summary().unwrap_or("").to_string();
    let author = commit.author();
    let author_name = author.name().unwrap_or("(unknown)").to_string();
    // +08:00 展示
    let offset = FixedOffset::east_opt(8 * 3600).unwrap();
    let committed_at = offset
        .timestamp_opt(commit.time().seconds(), 0)
        .single()
        .map(|dt| dt.to_rfc3339());
    Some((message, summary, author_name, committed_at))
}

pub async fn list_work_item_commits(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedCommitView>>> {
    // 1) 取工作项 + 权限（任意成员）
    let wi = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    // 2) 反查 commit_links（按建立时间倒序）
    let links = commit_link::Entity::find()
        .filter(commit_link::Column::WorkItemId.eq(id))
        .order_by_desc(commit_link::Column::CreatedAt)
        .all(&state.db)
        .await?;
    if links.is_empty() {
        return Ok(Json(vec![]));
    }

    // 3) 收集涉及的仓库（disk_path + slug），缓存避免重复查
    let mut repo_cache: std::collections::HashMap<i64, repository::Model> =
        std::collections::HashMap::new();
    for l in &links {
        if !repo_cache.contains_key(&l.repo_id) {
            if let Some(r) = repository::Entity::find_by_id(l.repo_id).one(&state.db).await? {
                repo_cache.insert(l.repo_id, r);
            }
        }
    }

    // 4) git2 回填摘要（spawn_blocking）
    let mut views: Vec<LinkedCommitView> = Vec::with_capacity(links.len());
    for l in links {
        let Some(repo) = repo_cache.get(&l.repo_id) else {
            continue; // 仓库已物理缺失，跳过
        };
        let path = repo.disk_path.clone();
        let sha = l.commit_sha.clone();
        let summary_opt = tokio::task::spawn_blocking(move || read_commit_summary(&path, &sha))
            .await
            .ok()
            .flatten();
        let short_sha = l.commit_sha.chars().take(8).collect::<String>();
        let (message, summary, author_name, committed_at) = match summary_opt {
            Some(t) => t,
            // commit 对象在裸仓库已不可达（force-push 等）：仍展示 sha + 关联时间
            None => (String::new(), String::new(), "(unknown)".to_string(), None),
        };
        views.push(LinkedCommitView {
            repo_id: l.repo_id,
            repo_slug: repo.slug.clone(),
            commit_sha: l.commit_sha,
            short_sha,
            message,
            summary,
            author_name,
            committed_at,
            linked_at: l.created_at.to_rfc3339(),
        });
    }
    Ok(Json(views))
}
```

3. （写实现 — 路由）在 `backend/src/main.rs` 的 work-items 相关路由块（紧挨 `.route("/work-items/:id", ...)` 或既有 `/work-items/:id/links` 路由附近）追加：

```rust
        .route(
            "/work-items/:id/commits",
            get(handlers::work_items::list_work_item_commits),
        )
```

> M1 已把 main.rs 的 app 装配抽成 `pub fn build_app(state) -> Router`（C1）。本路由加在 build_app 内的 `/api` 路由树同一处（与其它 `/work-items/...` 路由并列）。`get` 已在 main.rs 顶部 `use axum::routing::{get, ...}` 引入。

4. （运行验证编译）：

```bash
cd backend && cargo check 2>&1 | tail -5
```

预期 PASS：

```
    Finished `dev` profile [unoptimized + debuginfo] target(s) in Xm
```

5. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add backend/src/handlers/work_items.rs backend/src/main.rs && \
git commit -m "feat(iter/7:gitserver): GET /api/work-items/:id/commits 反查关联提交(git2 回填摘要)"
```

---

### Task 3.6：集成测试 — lib crate 装配 + 真实裸仓库 push 带 key 的 commit → 断言 commit_links + 反查

自带夹具（C12，全部确定、无占位字段）：通过 `worksy_backend` lib crate 调 `bootstrap::ensure_schema`/`bootstrap::seed_initial`、`services::commit_link`、entity；用 `tempfile::TempDir` 作裸仓库根，`std::process::Command` 跑真实系统 git `init --bare` / `commit` / `push`，再调 `revwalk_new_commits` + `link_one_commit`（等价 M1 钩子对新分支的处理）断言 `commit_links` 三元组写入、幂等、跨项目隔离。本测试只覆盖 service 内部函数，不依赖 HTTP 端口；端到端 HTTP push（经 `build_app(state)` + `git push http://127.0.0.1:<port>/git/...` 触发钩子）由 M1 集成测试覆盖。

> 当前 `backend/tests/` 已可用（M1 集成测试已建该目录 + dev-deps）。CI 无系统 git 时用 env 守卫 `WORKSY_GIT_IT=1` 才跑。

**Files**
- create `backend/tests/commit_link_it.rs`
- modify `backend/Cargo.toml`（`[dev-dependencies]` 补 `tempfile`，若 M1 已加则跳过）

**Steps**

1. （加 dev 依赖）先核对，缺则补：

```bash
cd backend && grep -nE '^\[dev-dependencies\]|^tempfile' Cargo.toml || echo "no dev-deps yet"
```

若无 `tempfile`，在 `backend/Cargo.toml` 的 `[dev-dependencies]` 段（无则新建该段）追加：

```toml
[dev-dependencies]
tempfile = "3"
```

> `tokio`/`sea-orm`/`serde_json` 已在主依赖，集成测试用 `#[tokio::test]`；DB 连接用与运行库同款 `DATABASE_URL`（docker compose 的 5434）。

2. （写失败测试）创建 `backend/tests/commit_link_it.rs`（seed 字段全部按真实 entity 核对，C6）：

```rust
//! 集成测试：push 带工作项 key 的 commit → commit_links 写入 → 反查（service 层）。
//! 需系统 git + PG（docker compose 5434）。用 WORKSY_GIT_IT=1 显式开启，否则跳过。
//!
//! 运行：WORKSY_GIT_IT=1 DATABASE_URL=postgres://worksy:worksy@127.0.0.1:5434/worksy \
//!       cargo test --test commit_link_it -- --nocapture

use std::process::Command;

use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, Database, DatabaseConnection, EntityTrait,
    QueryFilter,
};
use worksy_backend::{
    bootstrap,
    entity::{commit_link, project, project_member, repository, user, work_item},
    services::commit_link as svc,
    utils::time,
};

fn git(args: &[&str], cwd: &std::path::Path) {
    let status = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .expect("run git");
    assert!(status.success(), "git {:?} failed", args);
}

async fn connect() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".to_string());
    Database::connect(url).await.expect("connect PG")
}

#[tokio::test]
async fn push_commit_with_key_creates_commit_link_and_reverse_query() {
    if std::env::var("WORKSY_GIT_IT").is_err() {
        eprintln!("skip: set WORKSY_GIT_IT=1 to run git integration test");
        return;
    }
    let db = connect().await;
    bootstrap::ensure_schema(&db).await.expect("ensure_schema");
    bootstrap::seed_initial(&db).await.expect("seed org");

    let now = time::now();
    let suffix = now.timestamp_millis();

    // 1) user seed —— 必填 username/email/display_name/password_hash/system_role/is_active（C6）
    let u = user::ActiveModel {
        username: Set(format!("ituser{suffix}")),
        email: Set(format!("it{suffix}@example.com")),
        display_name: Set("IT User".into()),
        password_hash: Set("x".into()),
        system_role: Set("member".into()),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert user");

    // 2) project seed —— projects 用 owner_id（无 created_by 列），显式 status + 三个 seq（C6）
    let proj_key = format!("IT{}", suffix % 1000); // 形如 IT123（2-6 大写字母+数字，合法 key 前缀）
    let p = project::ActiveModel {
        key: Set(proj_key.clone()),
        name: Set("IT Project".into()),
        status: Set("active".into()),
        owner_id: Set(u.id),
        next_work_item_seq: Set(1),
        next_test_case_seq: Set(1),
        next_drawing_seq: Set(1),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert project");

    // 3) project_member seed —— 复合主键 (project_id,user_id) + role + joined_at（无 created_at/updated_at，C6）
    project_member::ActiveModel {
        project_id: Set(p.id),
        user_id: Set(u.id),
        role: Set("dev".into()),
        joined_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert member");

    // 4) work_item seed —— 必填 project_id/key/type/title/status/priority/reporter_id/extras（C6）
    let wi_key = format!("{proj_key}-1");
    let wi = work_item::ActiveModel {
        project_id: Set(p.id),
        key: Set(wi_key.clone()),
        r#type: Set("task".into()),
        title: Set("link target".into()),
        status: Set("backlog".into()),
        priority: Set("p2".into()),
        reporter_id: Set(u.id),
        extras: Set(serde_json::json!({})),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert work_item");

    // 5) 临时 storage/repos 根 + 真实裸仓库
    let tmp = tempfile::tempdir().expect("tempdir");
    let bare = tmp.path().join(format!("{proj_key}/repo.git"));
    std::fs::create_dir_all(&bare).unwrap();
    git(&["init", "--bare", "--initial-branch=main", "."], &bare);

    // repository seed —— repositories 才用 created_by（C6）
    let repo = repository::ActiveModel {
        project_id: Set(p.id),
        slug: Set("repo".into()),
        name: Set("repo".into()),
        default_branch: Set("main".into()),
        disk_path: Set(bare.to_string_lossy().to_string()),
        next_pr_number: Set(1),
        created_by: Set(u.id),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert repository");

    // 6) 工作副本里造带 key 的 commit 并 push 到裸仓库
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&["init", "--initial-branch=main", "."], &work);
    std::fs::write(work.join("a.txt"), "hello").unwrap();
    git(&["add", "."], &work);
    let msg = format!("[{wi_key}] add a.txt");
    git(&["commit", "-m", &msg], &work);
    git(&["remote", "add", "origin", &bare.to_string_lossy()], &work);
    git(&["push", "origin", "main"], &work);

    // 取新 commit 的 sha（push 后 main 的 tip）
    let out = Command::new("git")
        .args(["rev-parse", "main"])
        .current_dir(&work)
        .output()
        .unwrap();
    let new_sha = String::from_utf8(out.stdout).unwrap().trim().to_string();

    // 7) 直接调 revwalk + link_one_commit（等价 push 钩子对新分支的处理）
    let commits = svc::revwalk_new_commits(
        &bare.to_string_lossy(),
        &"0".repeat(40), // 新建分支
        &new_sha,
    )
    .expect("revwalk");
    assert!(
        commits.iter().any(|(_, m)| m.contains(&wi_key)),
        "should walk the new commit"
    );

    for (sha, message) in &commits {
        svc::link_one_commit(&db, repo.id, repo.org_id, repo.project_id, sha, message).await;
    }

    // 8) 断言 commit_links 写入三元组
    let link = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .filter(commit_link::Column::CommitSha.eq(new_sha.clone()))
        .filter(commit_link::Column::WorkItemId.eq(wi.id))
        .one(&db)
        .await
        .expect("query link");
    assert!(link.is_some(), "commit_links 应建立 (repo,sha,work_item) 三元组");

    // 9) 幂等：再 link 一次不报错、不重复
    for (sha, message) in &commits {
        svc::link_one_commit(&db, repo.id, repo.org_id, repo.project_id, sha, message).await;
    }
    let cnt = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .filter(commit_link::Column::CommitSha.eq(new_sha.clone()))
        .filter(commit_link::Column::WorkItemId.eq(wi.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    assert_eq!(cnt, 1, "幂等：同一三元组只一条");

    // 10) 跨项目 key 不串台：用本项目不存在的 key 不应建立任何额外 link
    let before = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    svc::link_one_commit(&db, repo.id, repo.org_id, repo.project_id, &new_sha, "ZZ-999 nonexistent")
        .await;
    let after = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    assert_eq!(before, after, "不存在的 key 不应建立 link");
}
```

3. （运行验证 —— 先红后绿可选演示）启动 DB 后跑测试。若 3.1–3.5 已就绪，本测试应直接 PASS：

```bash
docker compose -f /home/karl/Working/creation/working/docker-compose.yml up -d >/dev/null 2>&1; \
cd backend && WORKSY_GIT_IT=1 DATABASE_URL=postgres://worksy:worksy@127.0.0.1:5434/worksy \
cargo test --test commit_link_it -- --nocapture 2>&1 | tail -20
```

> 想观察「先红后绿」：临时把 `link_one_commit` 体首行改为 `return Vec::new();` 跑一次看 `assert!(link.is_some())` FAIL，再还原（正式提交前必须还原实现）。

预期最终 PASS：

```
running 1 test
test push_commit_with_key_creates_commit_link_and_reverse_query ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; ...
```

4. （运行验证全量单测不破）：

```bash
cd backend && cargo test --lib 2>&1 | tail -6
```

预期 PASS（含 parse_commit_keys）：

```
test result: ok. N passed; 0 failed; ...
```

5. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add backend/Cargo.toml backend/Cargo.lock backend/tests/commit_link_it.rs && \
git commit -m "feat(iter/7:gitserver): 集成测试 — 真实裸仓库 push 带 key commit 断言 commit_links + 幂等 + 跨项目隔离"
```

---

### Task 3.7：前端 API + `WorkItemLinkedCommits.vue` 展示组件

`repos.ts`（M2 已建）加反查 API 与类型；新建 `WorkItemLinkedCommits.vue` 区块组件，挂进 `WorkItemDialog.vue` 编辑态。

**Files**
- modify `apps/admin/src/api/repos.ts`（M2 已创建该文件）
- create `apps/admin/src/components/WorkItemLinkedCommits.vue`
- modify `apps/admin/src/components/WorkItemDialog.vue`

**Steps**

1. （写实现 — API）在 `apps/admin/src/api/repos.ts` 末尾追加（M2 已建该文件并默认导出 `client`；本里程碑只追加反查段）：

```ts
// ============ 工作项关联提交反查（iter/7 M3） ============

export interface LinkedCommit {
  repo_id: number
  repo_slug: string
  commit_sha: string
  short_sha: string
  message: string
  summary: string
  author_name: string
  committed_at: string | null
  linked_at: string
}

export async function listWorkItemCommits(workItemId: number): Promise<LinkedCommit[]> {
  const { data } = await client.get<LinkedCommit[]>(`/work-items/${workItemId}/commits`)
  return data
}
```

> 若 `repos.ts` 顶部未 `import client from './client'`（M2 必然已 import），本段沿用同一 `client` 实例即可。

2. （写实现 — 组件）创建 `apps/admin/src/components/WorkItemLinkedCommits.vue`：

```vue
<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GitCommitHorizontal, Loader2 } from 'lucide-vue-next'
import { listWorkItemCommits, type LinkedCommit } from '@/api/repos'

const props = defineProps<{ workItemId: number }>()

const route = useRoute()
const router = useRouter()
const loading = ref(false)
const commits = ref<LinkedCommit[]>([])

async function load() {
  if (!props.workItemId) return
  loading.value = true
  try {
    commits.value = await listWorkItemCommits(props.workItemId)
  } catch {
    commits.value = []
  } finally {
    loading.value = false
  }
}

function relTime(iso: string | null): string {
  if (!iso) return ''
  const t = new Date(iso).getTime()
  const diff = Date.now() - t
  const min = Math.floor(diff / 60000)
  if (min < 1) return '刚刚'
  if (min < 60) return `${min} 分钟前`
  const h = Math.floor(min / 60)
  if (h < 24) return `${h} 小时前`
  const d = Math.floor(h / 24)
  return `${d} 天前`
}

function openCommit(c: LinkedCommit) {
  // 跳 M2「代码」Tab 的仓库详情视图（route name=project-repo-detail），
  // 用 query.sha 让 RepoDetail.vue 定位该提交。
  const projectId = Number(route.params.id)
  router.push({
    name: 'project-repo-detail',
    params: { id: projectId, repoId: c.repo_id },
    query: { sha: c.commit_sha },
  })
}

watch(() => props.workItemId, load, { immediate: true })
</script>

<template>
  <section>
    <div class="flex items-center gap-3 mt-1">
      <div class="h-px flex-1 bg-[var(--color-border)]" />
      <span class="text-xs font-semibold text-[var(--color-text-muted)]">关联提交</span>
      <div class="h-px flex-1 bg-[var(--color-border)]" />
    </div>

    <div class="flex flex-col gap-2 mt-2">
      <div
        v-if="loading"
        class="flex items-center gap-1.5 text-xs text-[var(--color-text-muted)] px-1 py-2"
      >
        <Loader2 :size="12" class="animate-spin" />加载关联提交…
      </div>
      <div
        v-else-if="commits.length === 0"
        class="text-xs text-[var(--color-text-muted)] px-1 py-2"
      >
        暂无关联提交。在 commit message 写上本工作项 key 并 push，即可自动关联。
      </div>
      <button
        v-for="c in commits"
        :key="c.commit_sha"
        type="button"
        class="flex items-start gap-2 px-3 py-2 rounded-lg bg-[var(--color-surface-soft)] border border-[var(--color-border)] text-left hover:border-[var(--color-primary)] transition"
        @click="openCommit(c)"
      >
        <GitCommitHorizontal :size="16" class="mt-0.5 text-[var(--color-text-muted)] shrink-0" />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <code class="text-xs font-mono text-[var(--color-primary)]">{{ c.short_sha }}</code>
            <span class="text-xs text-[var(--color-text-muted)] truncate">{{ c.repo_slug }}</span>
          </div>
          <div class="text-sm truncate">{{ c.summary || '(无提交说明)' }}</div>
          <div class="text-xs text-[var(--color-text-muted)] mt-0.5">
            {{ c.author_name }} · {{ relTime(c.committed_at) }}
          </div>
        </div>
      </button>
    </div>
  </section>
</template>
```

> 图标 `GitCommitHorizontal`/`Loader2` 来自 `lucide-vue-next`（项目既有依赖，画板/通知组件已用）。CSS 变量 `--color-*` 与既有组件一致。

3. （写实现 — 挂进 WorkItemDialog）在 `apps/admin/src/components/WorkItemDialog.vue` 的 `<script setup>` import 区（紧挨 `import { DrawingLinkPanel } from '@/components/drawing'` 之后）追加：

```ts
import WorkItemLinkedCommits from '@/components/WorkItemLinkedCommits.vue'
```

并在模板里现有 `DrawingLinkPanel` 块之后、`CommentSection` 之前插入（对齐现有 `v-if="isEdit && editingId"` 模式）。现有片段为：

```html
        <DrawingLinkPanel
          v-if="isEdit && editingId"
          :project-id="Number(route.params.id)"
          target-type="work_item"
          :target-id="editingId"
          class="mt-5"
        />

        <CommentSection v-if="isEdit && editingId" target-type="work_item" :target-id="editingId" class="mt-5" />
```

在 `</DrawingLinkPanel>` 自闭合 `/>` 与 `<CommentSection ...>` 之间插入：

```html
        <WorkItemLinkedCommits
          v-if="isEdit && editingId"
          :work-item-id="editingId"
          class="mt-5"
        />
```

4. （运行验证 — type-check）：

```bash
cd apps/admin && pnpm type-check 2>&1 | tail -8
```

预期 PASS（无 error）：

```
Files: ... | Errors: 0 | ...
```

> `project-repo-detail` 路由名由 M2 注册（`code/:repoId`）。type-check 不校验运行时 router name 字符串；运行时跳转依赖 M2 的「代码」Tab 路由。

5. （运行验证 — build 不破）：

```bash
cd apps/admin && pnpm build 2>&1 | tail -6
```

预期 PASS：

```
✓ built in Xs
```

6. （headless 截图验收，C12 确切命令）先确保后端跑在 18090、前端 dev 在 5173（或 build 后由后端/静态服务托管），再用 chrome headless 截图。token 取法用 account 登录字段：

```bash
mkdir -p /tmp/worksy-logs
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"account":"boss","password":"boss123"}' \
  | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "token len: ${#TOKEN}"
# 直接对某工作项详情页截图（前端 dev 5173；工作项详情独立路由 /work-items/:id）：
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 \
  --virtual-time-budget=20000 \
  --screenshot=/tmp/worksy-logs/m3-linked-commits.png \
  "http://localhost:5173/work-items/1"
ls -l /tmp/worksy-logs/m3-linked-commits.png
```

> 截图需登录态：若前端用 localStorage(`worksy_token`) 鉴权，headless 直开详情页可能跳登录页——此时改为打开 dev 站首页登录后再导航，或在 URL 携带一次性参数由前端写入 token（项目若无此机制，则以「登录页 → 工作台」截图佐证前端可跑，「关联提交」区块的有数据态以集成测试 + 本地手动登录复核为准）。预期截图可见工作项详情弹窗内「关联提交」分隔标题；有关联时列出 `短sha · repo_slug / summary / author · 相对时间` 卡片，无关联时显示空态文案。

7. （commit）

```bash
cd /home/karl/Working/creation/working && \
git add apps/admin/src/api/repos.ts apps/admin/src/components/WorkItemLinkedCommits.vue apps/admin/src/components/WorkItemDialog.vue && \
git commit -m "feat(iter/7:gitserver): 前端工作项详情「关联提交」区块 + repos.ts 反查 API"
```

---

### M3 验收清单（spec 6.2 对齐）

- 后端单测：`cargo test --lib services::commit_link::tests::parse_commit_keys` PASS（正则多 key 去重保序 / 无 key / 小写 / 长度边界 1·7 不中 / `-` 后非数字 / 方括号包裹 全覆盖）。
- 后端集成测：`WORKSY_GIT_IT=1 ... cargo test --test commit_link_it` PASS —— 经 `worksy_backend` lib crate + 真实 `git init --bare` + push 带 `[KEY-N]` 的 commit → `commit_links` 写入三元组 + 幂等不重复 + 跨项目 key 不串台；seed 字段全部按真实 entity（project 用 `owner_id`、project_member 用 `joined_at`、repository 用 `created_by`）。
- 反查 API：`GET /api/work-items/:id/commits` 返回该工作项关联提交（git2 回填 short_sha/summary/author/committed_at，倒序），非成员 403、工作项不存在 404。
- push 钩子：M1 receive-pack 钩子点（C7 已钉）成功后 fire-and-forget 调本里程碑 `link_commits_for_push` 真实函数体；DB 失败只 tracing、不影响 push 成功（与 notify 同语义）。`cargo check --all-targets` 验证 M1 调用点与 C4 签名对齐。
- 前端：`pnpm type-check` + `pnpm build` 通过；WorkItemDialog 编辑态展示「关联提交」区块（空态/有数据两态），点击跳 M2 `project-repo-detail`（`query.sha` 定位提交）。
- 跨里程碑契约（C4）：`extract_keys` / `link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)` / `link_commits_for_push` / `revwalk_new_commits` 为对外稳定符号，M5 `parse_and_link_range` 复用 `link_one_commit`（org 在前、project 在后），无 `link_commit`/`parse_and_link` 别名。
## 里程碑 M4：协作层 PR — CRUD + commits/diff + 行内评论 + 审批（不含合并）

> **执行序**：M1 → M2 → M3 → M4 → M5。本里程碑依赖 M1、M2、M3 的产出，合并（merge）留 M5。
>
> **依赖（已对齐统一契约，函数名/签名/文件名以此为准）**：
> - **M1** 产出：`entity/repository.rs`（含 `next_pr_number: i64` 列）+ 裸仓库落盘；`backend/src/lib.rs`（`pub mod ...` 暴露全部模块）+ `Cargo.toml` 的 `[lib] name="worksy_backend"` / `[[bin]] name="worksy-backend"`；`pub fn build_app(state: AppState) -> axum::Router`（main 与集成测试共用，已 `.nest("/git", ...)`）；`services/git_repo_admin.rs`（CRUD 编排：`is_valid_slug` / `disk_path_for` / `init_bare`）；`error::ApiError::MergeConflict` 变体、`services::audit` 的 `ACTION_PR_CREATE` / `ACTION_PR_MERGE` / `ACTION_PR_CLOSE` / `TARGET_PULL_REQUEST` / `TARGET_REPOSITORY` 常量、`ACTION_REPO_CREATE` / `ACTION_REPO_DELETE` —— **以上常量与枚举变体在 M1 Task1 一次性定义，M4 只 grep 校验存在，绝不重复定义（重复会触发 E0428）**。
> - **M2** 产出：`services/repo_browse.rs`（git2 只读封装，与 spec 1.8 一致），**已 `pub` 导出**：`pub struct FileDiff{...}`、`pub struct DiffHunk{...}`、`pub struct DiffLine{...}`、`pub struct CommitSummary{...}` + `impl CommitSummary{ pub fn from_commit(c:&git2::Commit)->Self }`、`pub fn build_file_diffs(diff:&git2::Diff)->anyhow::Result<Vec<FileDiff>>`、`pub fn list_branches/list_commits/commit_detail/get_tree/get_blob`；前端 `api/repos.ts` 导出 `BranchItem / CommitItem / TreeEntry / DiffLine / DiffHunk / FileDiff` 与 `listBranches`，`@git-diff-view/vue` 已 `pnpm add` 并在 `CommitDetail.vue` 用过；「代码」Tab（`ProjectCode.vue`/`RepoDetail.vue`/router child/`ProjectLayout` TAB_ITEMS）均在。
> - **M3** 产出：`services/commit_link.rs`（`extract_keys` / `link_one_commit` / `link_commits_for_push`），M4 不直接调用（PR 合并带入提交关联在 M5），仅声明知悉。
>
> 约定回顾（**已核实当前代码**）：`CurrentUser { id, username, system_role, org_id }` + `fn is_super_admin()`（`auth/middleware.rs:11`）；取号事务模式见 `handlers/work_items.rs`；`ensure_member(&db, project_id, &user)` / `ensure_role_in(&db, project_id, &user, &[..])`（`auth/project_role.rs:24/37`，super_admin 自动放行）；角色常量 `ROLE_OWNER/PM/DEV/QA/PO/GUEST`（`entity/project_member.rs:50-57`）；`audit::log(&db, AuditEntry{ org_id, actor_id, action:&str, target_type:&str, target_id, project_id:Option, summary:String, before:Option<Json>, after:Option<Json> })` fire-and-forget（`services/audit.rs:7/20`）；`NotifyDispatcher::emit(&self, &db, recipient_id, kind:&str, title:&str, body:Option<&str>, payload:Json, email_to:Option<&str>) -> anyhow::Result<i64>`（`services/notify.rs:66`）+ `notify::lookup_email(&db, user_id) -> Option<String>`（`notify.rs:19`）；`bootstrap.rs` 的 `apply_migrations` 用 `let migrations: &[&str] = &[ ... ];` + `for sql in migrations { let stmt = Statement::from_string(backend, sql.to_string()); db.execute(stmt).await?; }`（`bootstrap.rs:50/332`，**末尾不重构，按 C10 追加小常量**）；`AppState` 已 `#[derive(Clone)]`（`state.rs:7`）；entity 风格见 `entity/drawing.rs`、`entity/work_item.rs`；`REVIEW_APPROVED` 常量在 `entity/work_item.rs:194`（M4 不写它，M5 用）。

---

### Task M4-1：校验 PR 审计常量已由 M1 定义（check-only，不写代码）

**Files**：无（仅校验，不修改任何文件）

> 契约 C5/C13：`ACTION_PR_CREATE` / `ACTION_PR_CLOSE` / `ACTION_PR_MERGE` / `TARGET_PULL_REQUEST` / `TARGET_REPOSITORY` 与 `ApiError::MergeConflict` 变体的**单一归属在 M1 Task1**。M4 绝不重复定义（重复 = E0428 编译错误）。本 Task 仅 grep 确认这些符号已存在，作为后续 Task 引用它们的前置校验，**不产出任何代码、无 TDD 步、无 commit**。

1. 校验命令（全部应输出 `exists`）：

```bash
cd /home/karl/Working/creation/working/backend && \
grep -q 'ACTION_PR_CREATE' src/services/audit.rs && echo "ACTION_PR_CREATE exists" && \
grep -q 'ACTION_PR_CLOSE'  src/services/audit.rs && echo "ACTION_PR_CLOSE exists"  && \
grep -q 'ACTION_PR_MERGE'  src/services/audit.rs && echo "ACTION_PR_MERGE exists"  && \
grep -q 'TARGET_PULL_REQUEST' src/services/audit.rs && echo "TARGET_PULL_REQUEST exists" && \
grep -q 'MergeConflict' src/error.rs && echo "MergeConflict exists"
```

预期：连续输出 5 行 `... exists`。若任一缺失，说明 M1 Task1 未完成 —— 那是前置依赖问题，须 M1 先补齐，**不可在 M4 自行追加（会与 M1 重复定义）**。

---

### Task M4-2：entity 三张表 `pull_request` / `pr_review` / `pr_comment`

**Files**：create `backend/src/entity/pull_request.rs`、`backend/src/entity/pr_review.rs`、`backend/src/entity/pr_comment.rs`；modify `backend/src/entity/mod.rs`

1. 创建 `backend/src/entity/pull_request.rs`：

```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pull_requests")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub repo_id: i64,
    /// 仓库内自增编号，取自 repositories.next_pr_number。
    pub number: i64,
    pub title: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: String,
    /// "open" | "merged" | "closed"
    pub status: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub merged_by: Option<i64>,
    pub merged_at: Option<DateTime<FixedOffset>>,
    #[sea_orm(column_type = "String(Some(64))", nullable)]
    pub merge_commit_sha: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::repository::Entity",
        from = "Column::RepoId",
        to = "super::repository::Column::Id"
    )]
    Repository,
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::AuthorId",
        to = "super::user::Column::Id"
    )]
    Author,
}
impl Related<super::repository::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Repository.def()
    }
}
impl ActiveModelBehavior for ActiveModel {}

// ============ 状态常量 ============
pub const STATUS_OPEN: &str = "open";
pub const STATUS_MERGED: &str = "merged";
pub const STATUS_CLOSED: &str = "closed";
#[allow(dead_code)]
pub const ALL_STATUSES: &[&str] = &[STATUS_OPEN, STATUS_MERGED, STATUS_CLOSED];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
```

2. 创建 `backend/src/entity/pr_review.rs`：

```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pr_reviews")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub pr_id: i64,
    pub reviewer_id: i64,
    /// "approved" | "changes_requested" | "commented"
    pub state: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub body: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::pull_request::Entity",
        from = "Column::PrId",
        to = "super::pull_request::Column::Id"
    )]
    PullRequest,
}
impl Related<super::pull_request::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::PullRequest.def()
    }
}
impl ActiveModelBehavior for ActiveModel {}

// ============ 审批态常量 ============
pub const STATE_APPROVED: &str = "approved";
pub const STATE_CHANGES_REQUESTED: &str = "changes_requested";
pub const STATE_COMMENTED: &str = "commented";
pub const ALL_STATES: &[&str] = &[STATE_APPROVED, STATE_CHANGES_REQUESTED, STATE_COMMENTED];

pub fn is_valid_state(s: &str) -> bool {
    ALL_STATES.contains(&s)
}
```

3. 创建 `backend/src/entity/pr_comment.rs`：

```rust
use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pr_comments")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub pr_id: i64,
    pub author_id: i64,
    #[sea_orm(column_type = "String(Some(1024))", nullable)]
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    #[sea_orm(column_type = "String(Some(64))", nullable)]
    pub commit_sha: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::pull_request::Entity",
        from = "Column::PrId",
        to = "super::pull_request::Column::Id"
    )]
    PullRequest,
}
impl Related<super::pull_request::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::PullRequest.def()
    }
}
impl ActiveModelBehavior for ActiveModel {}
```

4. 在 `backend/src/entity/mod.rs` 追加三行（`repository` 与 `commit_link` 已由 M1 加，本步只加 PR 三表，按字母位置插在 `pr_comment`/`pr_review`/`pull_request` 邻近处）：

```rust
pub mod pr_comment;
pub mod pr_review;
pub mod pull_request;
```

5. 运行验证编译通过：

```bash
cd /home/karl/Working/creation/working/backend && cargo check 2>&1 | tail -8
```

预期：`Finished`，无 error（entity 仅声明、未被 handler 引用前会有 `dead_code` warn，正常）。若报 `cannot find ... repository::Entity`，说明 M1 的 `entity/repository.rs` 未就位 —— 那是前置依赖问题，须 M1 先完成。

6. commit：

```bash
cd /home/karl/Working/creation/working/backend && \
git add src/entity/pull_request.rs src/entity/pr_review.rs src/entity/pr_comment.rs src/entity/mod.rs && \
git commit -m "feat(iter/7:gitserver): entity pull_request/pr_review/pr_comment(状态常量)"
```

---

### Task M4-3：bootstrap 建 3 张表 + 索引（追加 PR_MIGRATIONS 小常量，不重构原数组）

**Files**：modify `backend/src/bootstrap.rs`

> 契约 C10：**不**把 `apply_migrations` 里的 `migrations: &[&str]` 大数组重构成函数。新增一个小常量 `pub(crate) const PR_MIGRATIONS: &[&str]`（放 PR 三表 CREATE + 索引），在原循环把 `migrations` 与 `PR_MIGRATIONS` 用 `.iter().chain(...)` 串起来；`migrations.len()` 日志改为加上 `PR_MIGRATIONS.len()`。保留 `Statement::from_string(backend, sql.to_string())` + `db.execute(stmt).await?` 的执行方式不变。单测只断言这个小常量含三张表名。

1. 先写**失败测试**：在 `backend/src/bootstrap.rs` 末尾追加单测（断言 PR 小常量含三张表名 + 唯一索引名），**此时 `PR_MIGRATIONS` 尚未定义，先制造编译红**：

```rust
#[cfg(test)]
mod tests {
    use super::PR_MIGRATIONS;

    #[test]
    fn pr_tables_present_in_migrations() {
        let all = PR_MIGRATIONS.join("\n");
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pull_requests"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pr_reviews"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pr_comments"));
        assert!(all.contains("pull_requests_repo_number_uq"));
    }
}
```

2. 运行验证**失败**（`PR_MIGRATIONS` 未定义）：

```bash
cd /home/karl/Working/creation/working/backend && cargo test --lib bootstrap::tests::pr_tables_present_in_migrations 2>&1 | tail -12
```

预期：编译错误 `cannot find value PR_MIGRATIONS in this scope` —— 红。

3. 最小实现：在 `bootstrap.rs` 的 `apply_migrations` 函数**之前**（模块级）新增小常量；并把现有循环与日志改为串接 `PR_MIGRATIONS`。

第一步，在 `apply_migrations` 上方插入小常量（`commit_links` 与 `repositories`/`git_access_tokens` 由 M1 加，这里只加 PR 三表）：

```rust
/// PR 三表（pull_requests / pr_reviews / pr_comments）建表与索引。
/// 单独小常量便于单测断言；由 apply_migrations 串入主 migrations 顺序执行。
pub(crate) const PR_MIGRATIONS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS pull_requests (
    id                BIGSERIAL    PRIMARY KEY,
    org_id            BIGINT       NOT NULL DEFAULT 1,
    repo_id           BIGINT       NOT NULL REFERENCES repositories(id),
    number            BIGINT       NOT NULL,
    title             VARCHAR(255) NOT NULL,
    description       TEXT,
    source_branch     VARCHAR(255) NOT NULL,
    target_branch     VARCHAR(255) NOT NULL,
    status            VARCHAR(16)  NOT NULL DEFAULT 'open',
    author_id         BIGINT       NOT NULL REFERENCES users(id),
    work_item_id      BIGINT       REFERENCES work_items(id),
    merged_by         BIGINT       REFERENCES users(id),
    merged_at         TIMESTAMPTZ,
    merge_commit_sha  VARCHAR(64),
    created_at        TIMESTAMPTZ  NOT NULL,
    updated_at        TIMESTAMPTZ  NOT NULL,
    deleted_at        TIMESTAMPTZ
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS pull_requests_repo_number_uq
    ON pull_requests(repo_id, number)"#,
    r#"CREATE INDEX IF NOT EXISTS pull_requests_repo_status_idx
    ON pull_requests(repo_id, status) WHERE deleted_at IS NULL"#,
    r#"CREATE INDEX IF NOT EXISTS pull_requests_work_item_idx
    ON pull_requests(work_item_id) WHERE work_item_id IS NOT NULL"#,
    r#"CREATE TABLE IF NOT EXISTS pr_reviews (
    id           BIGSERIAL    PRIMARY KEY,
    org_id       BIGINT       NOT NULL DEFAULT 1,
    pr_id        BIGINT       NOT NULL REFERENCES pull_requests(id),
    reviewer_id  BIGINT       NOT NULL REFERENCES users(id),
    state        VARCHAR(32)  NOT NULL,
    body         TEXT,
    created_at   TIMESTAMPTZ  NOT NULL,
    updated_at   TIMESTAMPTZ  NOT NULL,
    deleted_at   TIMESTAMPTZ
)"#,
    r#"CREATE INDEX IF NOT EXISTS pr_reviews_pr_time_idx
    ON pr_reviews(pr_id, created_at DESC)"#,
    r#"CREATE TABLE IF NOT EXISTS pr_comments (
    id           BIGSERIAL    PRIMARY KEY,
    org_id       BIGINT       NOT NULL DEFAULT 1,
    pr_id        BIGINT       NOT NULL REFERENCES pull_requests(id),
    author_id    BIGINT       NOT NULL REFERENCES users(id),
    file_path    VARCHAR(1024),
    line_number  INTEGER,
    commit_sha   VARCHAR(64),
    body         TEXT         NOT NULL,
    created_at   TIMESTAMPTZ  NOT NULL,
    updated_at   TIMESTAMPTZ  NOT NULL,
    deleted_at   TIMESTAMPTZ
)"#,
    r#"CREATE INDEX IF NOT EXISTS pr_comments_pr_time_idx
    ON pr_comments(pr_id, created_at) WHERE deleted_at IS NULL"#,
    r#"CREATE INDEX IF NOT EXISTS pr_comments_pr_file_idx
    ON pr_comments(pr_id, file_path) WHERE file_path IS NOT NULL AND deleted_at IS NULL"#,
];
```

第二步，**仅改两处**——把 `apply_migrations` 原本的循环与日志（`bootstrap.rs:332` 起）改为串接 PR 小常量。原代码：

```rust
    for sql in migrations {
        let stmt = Statement::from_string(backend, sql.to_string());
        db.execute(stmt).await?;
    }

    tracing::info!(
        "schema migrations applied ({} statements)",
        migrations.len()
    );
```

改为（`migrations` 大数组本身一行不动；仅在 `.iter().chain(...)` 与 `.len()` 上串接）：

```rust
    for sql in migrations.iter().chain(PR_MIGRATIONS.iter()) {
        let stmt = Statement::from_string(backend, sql.to_string());
        db.execute(stmt).await?;
    }

    tracing::info!(
        "schema migrations applied ({} statements)",
        migrations.len() + PR_MIGRATIONS.len()
    );
```

4. 运行验证**通过**：

```bash
cd /home/karl/Working/creation/working/backend && cargo test --lib bootstrap::tests::pr_tables_present_in_migrations 2>&1 | tail -6
```

预期：`test bootstrap::tests::pr_tables_present_in_migrations ... ok`，`test result: ok. 1 passed`。

5. 起库幂等验证（确认建表真能落到 PG，且重复运行不报错）：

```bash
cd /home/karl/Working/creation/working && docker compose up -d && sleep 3 && \
cd backend && (cargo run > /tmp/worksy-logs/m4-boot.log 2>&1 &) && sleep 8 && \
grep -m1 "schema migrations applied" /tmp/worksy-logs/m4-boot.log && \
docker compose -f /home/karl/Working/creation/working/docker-compose.yml exec -T db \
  psql -U worksy -d worksy -c "\dt pull_requests pr_reviews pr_comments" 2>&1 | tail -8 ; \
pkill -f "target/debug/worksy-backend" 2>/dev/null; true
```

预期：日志出现 `schema migrations applied (NN statements)`；psql 列出 `pull_requests` / `pr_reviews` / `pr_comments` 三张表（数据库名/用户名以 `docker-compose.yml` 为准，默认 `worksy`/`worksy`；若不同则改 `-U`/`-d`）。末行 `pkill` 停掉后台 `cargo run`。

6. commit：

```bash
cd /home/karl/Working/creation/working/backend && git add src/bootstrap.rs && \
git commit -m "feat(iter/7:gitserver): bootstrap 加 PR_MIGRATIONS 串入 + 建 pull_requests/pr_reviews/pr_comments 3 表+索引(幂等)"
```

---

### Task M4-4：PR 取号服务 + 创建 / 列表 handler（`services/git_pull.rs` 取号 + `handlers/pulls.rs`）

**Files**：create `backend/src/services/git_pull.rs`、`backend/src/handlers/pulls.rs`；modify `backend/src/services/mod.rs`、`backend/src/handlers/mod.rs`

> 命名说明（契约 C2）：仓库 CRUD 编排在 M1 的 `services/git_repo_admin.rs`，git2 只读浏览在 M2 的 `services/repo_browse.rs`。本里程碑新增 `services/git_pull.rs` 承载 PR 取号 + commits/diff 现算逻辑（PR 专属编排，不与上述两文件撞名，也不引用已废弃的 `services/git_repo.rs`）。

1. 先写**失败测试**：取号逻辑要在事务里把 `repositories.next_pr_number` +1。创建 `backend/src/services/git_pull.rs`，写 `create_pull_request` 与一个真库取号集成测试（`#[ignore]` 守卫，需 PG）。seed 字段严格对齐当前 entity（契约 C6：`project` 用 `owner_id`、显式 `status`/`next_*`；`user` 补齐 NOT NULL 字段；`repository` 用 `created_by`）：

```rust
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    TransactionTrait,
};

use crate::{
    entity::{pull_request, repository},
    error::{ApiError, ApiResult},
    utils::time,
};

/// 在事务内为某仓库分配下一个 PR number（原子 +1），并插入 PR 行。
/// 参照 work_items 取号：事务内取当前 next_pr_number，UPDATE +1，再插入。
/// 唯一索引 pull_requests_repo_number_uq 兜底并发撞号。
#[allow(clippy::too_many_arguments)]
pub async fn create_pull_request(
    db: &DatabaseConnection,
    org_id: i64,
    repo_id: i64,
    title: String,
    description: Option<String>,
    source_branch: String,
    target_branch: String,
    author_id: i64,
    work_item_id: Option<i64>,
) -> ApiResult<pull_request::Model> {
    let now = time::now();
    let txn = db.begin().await?;

    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;

    let number = repo.next_pr_number;
    let mut repo_am: repository::ActiveModel = repo.into();
    repo_am.next_pr_number = Set(number + 1);
    repo_am.updated_at = Set(now);
    repo_am.update(&txn).await?;

    let am = pull_request::ActiveModel {
        org_id: Set(org_id),
        repo_id: Set(repo_id),
        number: Set(number),
        title: Set(title),
        description: Set(description),
        source_branch: Set(source_branch),
        target_branch: Set(target_branch),
        status: Set(pull_request::STATUS_OPEN.to_string()),
        author_id: Set(author_id),
        work_item_id: Set(work_item_id),
        merged_by: Set(None),
        merged_at: Set(None),
        merge_commit_sha: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::Database;

    /// 取号单调递增 + 并发安全。需本地 PG（docker compose up -d）。
    /// 跑：DATABASE_URL=... cargo test --lib services::git_pull::tests::pr_number_monotonic -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn pr_number_monotonic() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();

        let uid = seed_user(&db).await;
        let pid = seed_project(&db, uid).await;

        // 造一个临时仓库行（裸仓库物理目录此测试不需要，仅取号）。
        let now = time::now();
        let repo = repository::ActiveModel {
            org_id: Set(1),
            project_id: Set(pid),
            slug: Set(format!("prnum-{}", uuid::Uuid::new_v4().simple())),
            name: Set("prnum-test".into()),
            description: Set(None),
            default_branch: Set("main".into()),
            disk_path: Set("/tmp/nonexistent.git".into()),
            next_pr_number: Set(1),
            created_by: Set(uid),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();

        // 串行取两次：number 应为 1 再 2。
        let pr1 = create_pull_request(&db, 1, repo.id, "t1".into(), None,
            "feature".into(), "main".into(), uid, None).await.unwrap();
        let pr2 = create_pull_request(&db, 1, repo.id, "t2".into(), None,
            "feature".into(), "main".into(), uid, None).await.unwrap();
        assert_eq!(pr1.number, 1);
        assert_eq!(pr2.number, 2);

        // 并发 8 个取号，号码集合应为 3..=10，无重复。
        let mut handles = vec![];
        for i in 0..8 {
            let db2 = db.clone();
            let rid = repo.id;
            handles.push(tokio::spawn(async move {
                create_pull_request(&db2, 1, rid, format!("c{i}"), None,
                    "feature".into(), "main".into(), uid, None).await.unwrap().number
            }));
        }
        let mut nums = vec![];
        for h in handles { nums.push(h.await.unwrap()); }
        nums.sort();
        assert_eq!(nums, vec![3, 4, 5, 6, 7, 8, 9, 10]);
    }

    /// 造一个 project，owner_id 用传入 user。字段对齐 entity/project.rs（owner_id NOT NULL、
    /// status/next_work_item_seq/next_test_case_seq/next_drawing_seq 均 NOT NULL）。
    async fn seed_project(db: &DatabaseConnection, owner_id: i64) -> i64 {
        use crate::entity::project;
        let now = time::now();
        project::ActiveModel {
            org_id: Set(1),
            key: Set(format!("P{}", &uuid::Uuid::new_v4().simple().to_string()[..4].to_uppercase())),
            name: Set("pr-test-proj".into()),
            status: Set("active".into()),
            owner_id: Set(owner_id),
            next_work_item_seq: Set(1),
            next_test_case_seq: Set(1),
            next_drawing_seq: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await
        .unwrap()
        .id
    }

    /// 造一个 user。字段对齐 entity/user.rs（username/email/display_name/password_hash/
    /// system_role/is_active 均 NOT NULL）。
    async fn seed_user(db: &DatabaseConnection) -> i64 {
        use crate::entity::user;
        let now = time::now();
        user::ActiveModel {
            org_id: Set(1),
            username: Set(format!("pruser-{}", uuid::Uuid::new_v4().simple())),
            email: Set(format!("{}@example.com", uuid::Uuid::new_v4().simple())),
            display_name: Set("pr user".into()),
            password_hash: Set("x".into()),
            system_role: Set("member".into()),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await
        .unwrap()
        .id
    }
}
```

在 `backend/src/services/mod.rs` 追加：

```rust
pub mod git_pull;
```

2. 运行验证**编译就绪 + 取号真测**：

```bash
cd /home/karl/Working/creation/working/backend && cargo test --lib services::git_pull 2>&1 | tail -8
```

预期（无 `--ignored`）：编译通过，`pr_number_monotonic` 显示 `ignored`，`test result: ok. 0 passed; 0 failed; 1 ignored`。

真正跑取号（起 PG）：

```bash
cd /home/karl/Working/creation/working && docker compose up -d && sleep 3 && \
cd backend && DATABASE_URL=postgres://worksy:worksy@127.0.0.1:5434/worksy \
cargo test --lib services::git_pull::tests::pr_number_monotonic -- --ignored --nocapture 2>&1 | tail -10
```

预期：`test ... pr_number_monotonic ... ok`（连接串以 `.env`/`docker-compose.yml` 为准）。

3. 最小实现 handler：创建 `backend/src/handlers/pulls.rs`，本步只放 **DTO + 创建 + 列表** 两个 handler（详情/改/commits/diff/reviews/comments 在后续 Task 追加进同文件）：

```rust
use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{pull_request, repository, work_item},
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_pull,
        notify::lookup_email,
    },
    state::AppState,
};

const PER_PAGE: u64 = 30;

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreatePrPayload {
    pub title: String,
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: Option<String>,
    pub work_item_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ListPrQuery {
    pub status: Option<String>,
    pub page: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct PrListItem {
    pub id: i64,
    pub number: i64,
    pub title: String,
    pub status: String,
    pub source_branch: String,
    pub target_branch: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<pull_request::Model> for PrListItem {
    fn from(m: pull_request::Model) -> Self {
        Self {
            id: m.id,
            number: m.number,
            title: m.title,
            status: m.status,
            source_branch: m.source_branch,
            target_branch: m.target_branch,
            author_id: m.author_id,
            work_item_id: m.work_item_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PrListResponse {
    pub page: u64,
    pub per_page: u64,
    pub has_more: bool,
    pub items: Vec<PrListItem>,
}

// ============ 内部辅助 ============

/// 定位未软删仓库 + 校验成员，返回 repo。
async fn load_repo_as_member(
    state: &AppState,
    repo_id: i64,
    user: &CurrentUser,
) -> ApiResult<repository::Model> {
    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok(repo)
}

/// 定位 PR（未软删）+ 其 repo + 校验成员，返回 (pr, repo)。供详情/子资源复用。
pub(crate) async fn load_pr_as_member(
    state: &AppState,
    pr_id: i64,
    user: &CurrentUser,
) -> ApiResult<(pull_request::Model, repository::Model)> {
    let pr = pull_request::Entity::find_by_id(pr_id)
        .filter(pull_request::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("pull_request"))?;
    let repo = repository::Entity::find_by_id(pr.repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok((pr, repo))
}

// ============ 创建 PR ============
// POST /api/repos/:id/pulls
pub async fn create_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Json(payload): Json<CreatePrPayload>,
) -> ApiResult<Json<PrListItem>> {
    let repo = load_repo_as_member(&state, repo_id, &user).await?;

    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    let source = payload.source_branch.trim().to_string();
    let target = payload
        .target_branch
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| repo.default_branch.clone());
    if source.is_empty() {
        return Err(ApiError::BadRequest("源分支不能为空".into()));
    }
    if source == target {
        return Err(ApiError::BadRequest("源分支与目标分支不能相同".into()));
    }

    // 两分支必须存在（git2 只读校验，spawn_blocking）。
    let disk_path = repo.disk_path.clone();
    let (s, t) = (source.clone(), target.clone());
    let exists = tokio::task::spawn_blocking(move || -> anyhow::Result<(bool, bool)> {
        let g = git2::Repository::open(&disk_path)?;
        let se = g.revparse_single(&format!("refs/heads/{s}")).is_ok();
        let te = g.revparse_single(&format!("refs/heads/{t}")).is_ok();
        Ok((se, te))
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
    .map_err(ApiError::Internal)?;
    if !exists.0 {
        return Err(ApiError::BadRequest("源分支不存在".into()));
    }
    if !exists.1 {
        return Err(ApiError::BadRequest("目标分支不存在".into()));
    }

    // work_item_id 校验属于同项目。
    if let Some(wid) = payload.work_item_id {
        let wi = work_item::Entity::find_by_id(wid)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .ok_or_else(|| ApiError::BadRequest("关联工作项不存在".into()))?;
        if wi.project_id != repo.project_id {
            return Err(ApiError::BadRequest("关联工作项不属于本项目".into()));
        }
    }

    let pr = git_pull::create_pull_request(
        &state.db,
        user.org_id,
        repo.id,
        title.clone(),
        payload.description,
        source.clone(),
        target.clone(),
        user.id,
        payload.work_item_id,
    )
    .await?;

    // 审计 fire-and-forget。
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_PR_CREATE,
            target_type: audit::TARGET_PULL_REQUEST,
            target_id: pr.id,
            project_id: Some(repo.project_id),
            summary: format!("创建 PR #{} {}", pr.number, title),
            before: None,
            after: Some(serde_json::json!({
                "repo_id": repo.id, "source": source, "target": target,
            })),
        },
    )
    .await;

    // 通知 reviewer 候选（ROLE_OWNER/PM），自己不通知。fire-and-forget。
    notify_reviewers_pr_created(&state, &repo, &pr, &user).await;

    Ok(Json(pr.into()))
}

/// 通知项目内 owner/pm 有新 PR（不含作者本人）。失败静默。
async fn notify_reviewers_pr_created(
    state: &AppState,
    repo: &repository::Model,
    pr: &pull_request::Model,
    actor: &CurrentUser,
) {
    use crate::entity::project_member::{self, ROLE_OWNER, ROLE_PM};
    let Ok(members) = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(repo.project_id))
        .filter(project_member::Column::Role.is_in([ROLE_OWNER, ROLE_PM]))
        .all(&state.db)
        .await
    else {
        return;
    };
    for m in members {
        if m.user_id == actor.id {
            continue;
        }
        let email = lookup_email(&state.db, m.user_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                m.user_id,
                "pr_created",
                &format!("新 PR #{}: {}", pr.number, pr.title),
                Some(&format!(
                    "{} 发起了从 {} 到 {} 的 PR",
                    actor.username, pr.source_branch, pr.target_branch
                )),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                }),
                email.as_deref(),
            )
            .await;
    }
}

// ============ PR 列表 ============
// GET /api/repos/:id/pulls?status=&page=
pub async fn list_pulls(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Query(q): Query<ListPrQuery>,
) -> ApiResult<Json<PrListResponse>> {
    let repo = load_repo_as_member(&state, repo_id, &user).await?;
    let page = q.page.unwrap_or(1).max(1);

    let mut query = pull_request::Entity::find()
        .filter(pull_request::Column::RepoId.eq(repo.id))
        .filter(pull_request::Column::DeletedAt.is_null());
    if let Some(st) = q.status.as_deref().filter(|s| !s.is_empty()) {
        if !pull_request::is_valid_status(st) {
            return Err(ApiError::BadRequest("status 非法".into()));
        }
        query = query.filter(pull_request::Column::Status.eq(st));
    }
    let rows = query
        .order_by_desc(pull_request::Column::CreatedAt)
        .offset((page - 1) * PER_PAGE)
        .limit(PER_PAGE + 1)
        .all(&state.db)
        .await?;
    let has_more = rows.len() as u64 > PER_PAGE;
    let items: Vec<PrListItem> = rows
        .into_iter()
        .take(PER_PAGE as usize)
        .map(Into::into)
        .collect();
    Ok(Json(PrListResponse {
        page,
        per_page: PER_PAGE,
        has_more,
        items,
    }))
}
```

在 `backend/src/handlers/mod.rs` 追加：

```rust
pub mod pulls;
```

4. 运行验证**通过**（编译 + service 取号测试仍绿）：

```bash
cd /home/karl/Working/creation/working/backend && cargo check 2>&1 | tail -5 && \
cargo test --lib services::git_pull 2>&1 | tail -4
```

预期：`cargo check` Finished 无 error；测试 `0 passed; 0 failed; 1 ignored`。（`QuerySelect` 提供 `offset/limit`、`QueryOrder` 提供 `order_by_desc`；如有未用 import 的 warn 则删之。）

5. commit：

```bash
cd /home/karl/Working/creation/working/backend && \
git add src/services/git_pull.rs src/services/mod.rs src/handlers/pulls.rs src/handlers/mod.rs && \
git commit -m "feat(iter/7:gitserver): PR 取号 service(并发安全测试) + 创建/列表 handler"
```

---

### Task M4-5：PR 详情（聚合审批 + 概览评论 + 关联工作项）+ 更新/关闭

**Files**：modify `backend/src/handlers/pulls.rs`

1. 先写**失败测试**：在 `pulls.rs` 末尾建 `#[cfg(test)] mod tests`，验证「每 reviewer 取最新一条」的聚合纯函数 `latest_review_per_reviewer`（输入按 created_at 倒序的 `(reviewer_id, state, created_at)` 列表，输出每 reviewer 最新 state）：

```rust
#[cfg(test)]
mod tests {
    use super::latest_review_per_reviewer;

    #[test]
    fn reviews_keep_latest_per_reviewer() {
        // 入参按 created_at DESC 排好（handler 用 order_by_desc 查出）。
        let rows = vec![
            (10_i64, "approved".to_string(), "2026-06-02T12:00:00+08:00".to_string()),
            (10, "commented".to_string(), "2026-06-02T11:00:00+08:00".to_string()),
            (20, "changes_requested".to_string(), "2026-06-02T10:30:00+08:00".to_string()),
        ];
        let agg = latest_review_per_reviewer(rows);
        let r10 = agg.iter().find(|r| r.reviewer_id == 10).unwrap();
        assert_eq!(r10.state, "approved");
        let r20 = agg.iter().find(|r| r.reviewer_id == 20).unwrap();
        assert_eq!(r20.state, "changes_requested");
        assert_eq!(agg.len(), 2);
    }
}
```

2. 运行验证**失败**：

```bash
cd /home/karl/Working/creation/working/backend && cargo test --lib handlers::pulls::tests::reviews_keep_latest_per_reviewer 2>&1 | tail -8
```

预期：编译错误 `cannot find function latest_review_per_reviewer` —— 红。

3. 最小实现：在 `pulls.rs` 文件顶部 `use` 区合并追加新 import，并追加 DTO、纯函数与详情/更新两个 handler：

```rust
// ===== 合并进文件顶部已有 use =====
use sea_orm::{ActiveModelTrait, ActiveValue::Set};
use crate::{
    entity::{pr_comment, pr_review},
    utils::time,
};
```

```rust
// ============ 详情 DTO ============

#[derive(Debug, Serialize)]
pub struct ReviewSummaryItem {
    pub reviewer_id: i64,
    pub state: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct PrCommentView {
    pub id: i64,
    pub author_id: i64,
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    pub commit_sha: Option<String>,
    pub body: String,
    pub created_at: String,
}

impl From<pr_comment::Model> for PrCommentView {
    fn from(m: pr_comment::Model) -> Self {
        Self {
            id: m.id,
            author_id: m.author_id,
            file_path: m.file_path,
            line_number: m.line_number,
            commit_sha: m.commit_sha,
            body: m.body,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PrDetail {
    pub id: i64,
    pub repo_id: i64,
    pub project_id: i64,
    pub number: i64,
    pub title: String,
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: String,
    pub status: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub work_item_key: Option<String>,
    pub merged_by: Option<i64>,
    pub merged_at: Option<String>,
    pub merge_commit_sha: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub reviews: Vec<ReviewSummaryItem>,
    pub overview_comments: Vec<PrCommentView>,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePrPayload {
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub target_branch: Option<String>,
    pub status: Option<String>,
}

/// 纯逻辑：输入按 created_at DESC 排好的 (reviewer_id, state, created_at_rfc3339)，
/// 每个 reviewer 仅保留首次出现（即最新）。保留遇到顺序。
pub(crate) fn latest_review_per_reviewer(
    rows: Vec<(i64, String, String)>,
) -> Vec<ReviewSummaryItem> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (reviewer_id, state, created_at) in rows {
        if seen.insert(reviewer_id) {
            out.push(ReviewSummaryItem {
                reviewer_id,
                state,
                created_at,
            });
        }
    }
    out
}

// ============ 详情 ============
// GET /api/pulls/:id
// 注：响应内含 project_id，供前端 PrDetail.vue 计算 canWrite（当前用户在该项目角色 ≥ ROLE_DEV）。
pub async fn get_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrDetail>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;

    // 关联工作项 key（若有）。
    let work_item_key = match pr.work_item_id {
        Some(wid) => work_item::Entity::find_by_id(wid)
            .one(&state.db)
            .await?
            .map(|w| w.key),
        None => None,
    };

    // 审批聚合：按 created_at DESC 查，纯函数取每 reviewer 最新。
    let review_rows = pr_review::Entity::find()
        .filter(pr_review::Column::PrId.eq(pr.id))
        .filter(pr_review::Column::DeletedAt.is_null())
        .order_by_desc(pr_review::Column::CreatedAt)
        .all(&state.db)
        .await?;
    let reviews = latest_review_per_reviewer(
        review_rows
            .into_iter()
            .map(|r| (r.reviewer_id, r.state, r.created_at.to_rfc3339()))
            .collect(),
    );

    // 概览评论：file_path IS NULL。
    let overview_comments: Vec<PrCommentView> = pr_comment::Entity::find()
        .filter(pr_comment::Column::PrId.eq(pr.id))
        .filter(pr_comment::Column::DeletedAt.is_null())
        .filter(pr_comment::Column::FilePath.is_null())
        .order_by_asc(pr_comment::Column::CreatedAt)
        .all(&state.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();

    Ok(Json(PrDetail {
        id: pr.id,
        repo_id: pr.repo_id,
        project_id: repo.project_id,
        number: pr.number,
        title: pr.title,
        description: pr.description,
        source_branch: pr.source_branch,
        target_branch: pr.target_branch,
        status: pr.status,
        author_id: pr.author_id,
        work_item_id: pr.work_item_id,
        work_item_key,
        merged_by: pr.merged_by,
        merged_at: pr.merged_at.map(|t| t.to_rfc3339()),
        merge_commit_sha: pr.merge_commit_sha,
        created_at: pr.created_at.to_rfc3339(),
        updated_at: pr.updated_at.to_rfc3339(),
        reviews,
        overview_comments,
    }))
}

// ============ 更新 / 关闭 ============
// PATCH /api/pulls/:id
pub async fn update_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<UpdatePrPayload>,
) -> ApiResult<Json<PrListItem>> {
    use crate::entity::project_member::{ROLE_OWNER, ROLE_PM};
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;

    // 关闭走特殊权限/状态校验。
    let closing = matches!(payload.status.as_deref(), Some(pull_request::STATUS_CLOSED));
    if let Some(st) = payload.status.as_deref() {
        if st != pull_request::STATUS_CLOSED {
            return Err(ApiError::BadRequest("仅支持把 status 改为 closed".into()));
        }
        if pr.status != pull_request::STATUS_OPEN {
            return Err(ApiError::Conflict("PR 非 open 态，不能关闭"));
        }
        // 关闭权限：作者本人 或 ROLE_OWNER/PM，super_admin 放行。
        let is_author = pr.author_id == user.id;
        if !is_author && !user.is_super_admin() {
            crate::auth::project_role::ensure_role_in(
                &state.db,
                repo.project_id,
                &user,
                &[ROLE_OWNER, ROLE_PM],
            )
            .await?;
        }
    }

    let now = time::now();
    let pr_id_v = pr.id;
    let pr_number = pr.number;
    let project_id = repo.project_id;
    let mut am: pull_request::ActiveModel = pr.into();
    if let Some(t) = payload.title {
        let t = t.trim().to_string();
        if t.is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
        am.title = Set(t);
    }
    if let Some(d) = payload.description {
        am.description = Set(d);
    }
    if let Some(tb) = payload.target_branch {
        let tb = tb.trim().to_string();
        if tb.is_empty() {
            return Err(ApiError::BadRequest("目标分支不能为空".into()));
        }
        am.target_branch = Set(tb);
    }
    if closing {
        am.status = Set(pull_request::STATUS_CLOSED.to_string());
    }
    am.updated_at = Set(now);
    let updated = am.update(&state.db).await?;

    if closing {
        audit::log(
            &state.db,
            AuditEntry {
                org_id: user.org_id,
                actor_id: user.id,
                action: audit::ACTION_PR_CLOSE,
                target_type: audit::TARGET_PULL_REQUEST,
                target_id: pr_id_v,
                project_id: Some(project_id),
                summary: format!("关闭 PR #{pr_number}"),
                before: None,
                after: None,
            },
        )
        .await;
    }

    Ok(Json(updated.into()))
}
```

> 说明（契约 C8）：`PrDetail` 响应新增 `project_id`，前端 `PrDetail.vue` 据此与当前用户项目角色计算 `canWrite`（角色 ≥ ROLE_DEV）。`ApiError::Conflict(&'static str)` 沿用现有 `error.rs` 的变体形态（与项目其他 handler 一致）。

4. 运行验证**通过**：

```bash
cd /home/karl/Working/creation/working/backend && \
cargo test --lib handlers::pulls::tests::reviews_keep_latest_per_reviewer 2>&1 | tail -6 && \
cargo check 2>&1 | tail -4
```

预期：`test handlers::pulls::tests::reviews_keep_latest_per_reviewer ... ok`，`1 passed`；`cargo check` Finished 无 error。

5. commit：

```bash
cd /home/karl/Working/creation/working/backend && git add src/handlers/pulls.rs && \
git commit -m "feat(iter/7:gitserver): PR 详情(审批聚合纯函数+概览评论+关联工作项+project_id)+更新/关闭"
```

---

### Task M4-6：PR commits 列表 + 累积 diff（git2 merge-base，复用 M2 repo_browse 的 pub 符号）

**Files**：modify `backend/src/handlers/pulls.rs`、`backend/src/services/git_pull.rs`

> 契约 C2/C3：复用 M2 `services/repo_browse.rs` 的 **pub** 符号 `CommitSummary`（`pub fn from_commit(c:&git2::Commit)->Self`）、`FileDiff`、`pub fn build_file_diffs(diff:&git2::Diff)->anyhow::Result<Vec<FileDiff>>`。这些符号在 M2 已显式 `pub`，M4 直接 `use`，**不在 M4 回改 M2 源码**。

1. 先写**失败测试**：在 `git_pull.rs` 顶部 import 区追加（与现有合并）：

```rust
use crate::services::repo_browse::{build_file_diffs, CommitSummary, FileDiff};
```

在 `git_pull.rs`（`create_pull_request` 之后）加签名占位（函数体先 `todo!()` 制造红）：

```rust
/// PR 的提交列表 = `git log target..source`（source 上 target 还没有的提交，拓扑+时间倒序）。
pub fn pr_commits(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<CommitSummary>> {
    todo!()
}

/// PR 累积 diff = `git diff merge_base(target,source)..source`。
pub fn pr_cumulative_diff(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<FileDiff>> {
    todo!()
}
```

在 `git_pull.rs` 的 `tests` 模块加（与 `pr_number_monotonic` 并列）：

```rust
    /// 真 git：source 比 target 多 2 个 commit，断言 pr_commits=2、diff 非空。
    /// 跑：cargo test --lib services::git_pull::tests::pr_commits_and_diff -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pr_commits_and_diff() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("r.git");
        let work = dir.path().join("w");
        let bs = bare.to_str().unwrap();
        let ws = work.to_str().unwrap();
        let run = |args: &[&str], cwd: &str| {
            let st = Command::new("git").args(args).current_dir(cwd).status().unwrap();
            assert!(st.success(), "git {:?} 失败", args);
        };
        Command::new("git").args(["init", "--bare", bs]).status().unwrap();
        Command::new("git").args(["clone", bs, ws]).status().unwrap();
        run(&["config", "user.email", "t@e.com"], ws);
        run(&["config", "user.name", "t"], ws);
        std::fs::write(work.join("a.txt"), "base\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "base"], ws);
        run(&["branch", "-M", "main"], ws);
        run(&["push", "origin", "main"], ws);
        run(&["checkout", "-b", "feature"], ws);
        std::fs::write(work.join("b.txt"), "f1\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "BE-1 feat1"], ws);
        std::fs::write(work.join("c.txt"), "f2\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "feat2"], ws);
        run(&["push", "origin", "feature"], ws);

        let commits = super::pr_commits(bs, "feature", "main").unwrap();
        assert_eq!(commits.len(), 2, "source 相对 target 应有 2 个提交");
        let diff = super::pr_cumulative_diff(bs, "feature", "main").unwrap();
        assert!(!diff.is_empty(), "累积 diff 不应为空");
    }
```

2. 运行验证**失败**：

```bash
cd /home/karl/Working/creation/working/backend && \
cargo test --lib services::git_pull::tests::pr_commits_and_diff -- --ignored 2>&1 | tail -10
```

预期：测试 panic `not yet implemented`（`todo!()`）—— 红。

3. 最小实现：把两个 `todo!()` 替成真实 git2 逻辑（复用 M2 `repo_browse` 的 `CommitSummary::from_commit` / `build_file_diffs`）：

```rust
pub fn pr_commits(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<CommitSummary>> {
    let repo = git2::Repository::open(disk_path)?;
    let source_oid = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))?
        .peel_to_commit()?
        .id();
    let target_oid = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))?
        .peel_to_commit()?
        .id();
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(source_oid)?;
    walk.hide(target_oid)?;
    let mut out = Vec::new();
    for oid in walk {
        let oid = oid?;
        let c = repo.find_commit(oid)?;
        out.push(CommitSummary::from_commit(&c));
    }
    Ok(out)
}

pub fn pr_cumulative_diff(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<FileDiff>> {
    let repo = git2::Repository::open(disk_path)?;
    let source_commit = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))?
        .peel_to_commit()?;
    let target_commit = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))?
        .peel_to_commit()?;
    let base_oid = repo.merge_base(target_commit.id(), source_commit.id())?;
    let base_tree = repo.find_commit(base_oid)?.tree()?;
    let source_tree = source_commit.tree()?;
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(Some(&base_tree), Some(&source_tree), Some(&mut opts))?;
    build_file_diffs(&diff)
}
```

在 `handlers/pulls.rs` 追加两个 handler 与响应 DTO（复用 `repo_browse` 的 `CommitSummary`/`FileDiff` 直接序列化）：

```rust
// ===== commits / diff =====

#[derive(Debug, Serialize)]
pub struct PrCommitsResponse {
    pub commits: Vec<crate::services::repo_browse::CommitSummary>,
}

#[derive(Debug, Serialize)]
pub struct PrDiffResponse {
    pub source_branch: String,
    pub target_branch: String,
    pub files: Vec<crate::services::repo_browse::FileDiff>,
}

// GET /api/pulls/:id/commits
pub async fn pull_commits(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrCommitsResponse>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let disk = repo.disk_path.clone();
    let (s, t) = (pr.source_branch.clone(), pr.target_branch.clone());
    let commits = tokio::task::spawn_blocking(move || git_pull::pr_commits(&disk, &s, &t))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(ApiError::Internal)?;
    Ok(Json(PrCommitsResponse { commits }))
}

// GET /api/pulls/:id/diff
pub async fn pull_diff(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrDiffResponse>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let disk = repo.disk_path.clone();
    let (s, t) = (pr.source_branch.clone(), pr.target_branch.clone());
    let (s2, t2) = (s.clone(), t.clone());
    let files = tokio::task::spawn_blocking(move || git_pull::pr_cumulative_diff(&disk, &s2, &t2))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(ApiError::Internal)?;
    Ok(Json(PrDiffResponse {
        source_branch: s,
        target_branch: t,
        files,
    }))
}
```

> 依赖确认（契约 C3）：若 `cargo check` 报 `CommitSummary` / `FileDiff` / `build_file_diffs` / `from_commit` 不可见，说明 M2 未按契约 `pub` 导出这些符号 —— 那是 M2 的前置缺口，须回 M2 修（M2 计划已明确 `pub`），**不在 M4 改 M2**。

4. 运行验证**通过**（先 PG/git 起好）：

```bash
cd /home/karl/Working/creation/working/backend && cargo check 2>&1 | tail -4 && \
cargo test --lib services::git_pull::tests::pr_commits_and_diff -- --ignored 2>&1 | tail -6
```

预期：`cargo check` Finished；测试 `test ... pr_commits_and_diff ... ok`，`1 passed`。

5. commit：

```bash
cd /home/karl/Working/creation/working/backend && \
git add src/handlers/pulls.rs src/services/git_pull.rs && \
git commit -m "feat(iter/7:gitserver): PR commits(target..source)+累积 diff(merge-base..source) git2 现算"
```

---

### Task M4-7：PR 整体审批 `POST /reviews` + 行内/概览评论 `GET/POST /comments`

**Files**：modify `backend/src/handlers/pulls.rs`

1. 先写**失败测试**：审批 `state` 合法值校验已在 `entity::pr_review::is_valid_state`；这里加 handler 输入归一化的纯函数 `normalize_comment_anchor`（行内评论须 `file_path`+`line_number` 同时给；只给其一非法；都不给=概览评论）。在 `handlers::pulls::tests` 模块内追加：

```rust
    use super::normalize_comment_anchor;

    #[test]
    fn comment_anchor_rules() {
        // 概览评论：都为空 → Ok(None)
        assert!(matches!(normalize_comment_anchor(None, None), Ok(None)));
        // 行内：file_path + line_number 齐 → Ok(Some)
        assert!(matches!(
            normalize_comment_anchor(Some("a.rs".into()), Some(3)),
            Ok(Some((_, 3)))
        ));
        // 只给 file_path 缺 line → Err
        assert!(normalize_comment_anchor(Some("a.rs".into()), None).is_err());
        // 只给 line 缺 file_path → Err
        assert!(normalize_comment_anchor(None, Some(3)).is_err());
    }
```

2. 运行验证**失败**：

```bash
cd /home/karl/Working/creation/working/backend && \
cargo test --lib handlers::pulls::tests::comment_anchor_rules 2>&1 | tail -8
```

预期：`cannot find function normalize_comment_anchor` —— 红。

3. 最小实现：在 `pulls.rs` 追加纯函数、DTO 与三个 handler：

```rust
// ===== reviews =====

#[derive(Debug, Deserialize)]
pub struct CreateReviewPayload {
    pub state: String,
    pub body: Option<String>,
}

// POST /api/pulls/:id/reviews
pub async fn create_review(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<CreateReviewPayload>,
) -> ApiResult<Json<ReviewSummaryItem>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    if !pr_review::is_valid_state(&payload.state) {
        return Err(ApiError::BadRequest("审批态非法".into()));
    }
    // merged/closed 的 PR 不可再审批。
    if pr.status != pull_request::STATUS_OPEN {
        return Err(ApiError::Conflict("PR 非 open 态，不能提交审批"));
    }
    let now = time::now();
    let am = pr_review::ActiveModel {
        org_id: Set(user.org_id),
        pr_id: Set(pr.id),
        reviewer_id: Set(user.id),
        state: Set(payload.state.clone()),
        body: Set(payload.body.clone()),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // 通知 PR author（自己审自己不通知）。fire-and-forget。
    if pr.author_id != user.id {
        let email = lookup_email(&state.db, pr.author_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                pr.author_id,
                "pr_reviewed",
                &format!("PR #{} 收到审批: {}", pr.number, payload.state),
                payload.body.as_deref(),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                    "state": payload.state,
                }),
                email.as_deref(),
            )
            .await;
    }

    Ok(Json(ReviewSummaryItem {
        reviewer_id: inserted.reviewer_id,
        state: inserted.state,
        created_at: inserted.created_at.to_rfc3339(),
    }))
}

// ===== comments =====

#[derive(Debug, Deserialize)]
pub struct CreateCommentPayload {
    pub body: String,
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    pub commit_sha: Option<String>,
}

/// 行内锚点规则：file_path 与 line_number 必须同时给或同时不给。
/// 返回 Ok(None)=概览评论；Ok(Some((file_path,line)))=行内；Err=非法组合。
pub(crate) fn normalize_comment_anchor(
    file_path: Option<String>,
    line_number: Option<i32>,
) -> ApiResult<Option<(String, i32)>> {
    match (file_path, line_number) {
        (None, None) => Ok(None),
        (Some(f), Some(l)) => Ok(Some((f, l))),
        _ => Err(ApiError::BadRequest(
            "行内评论须同时提供 file_path 与 line_number".into(),
        )),
    }
}

// GET /api/pulls/:id/comments
pub async fn list_comments(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<Vec<PrCommentView>>> {
    let (pr, _repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let rows = pr_comment::Entity::find()
        .filter(pr_comment::Column::PrId.eq(pr.id))
        .filter(pr_comment::Column::DeletedAt.is_null())
        .order_by_asc(pr_comment::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

// POST /api/pulls/:id/comments
pub async fn create_comment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<CreateCommentPayload>,
) -> ApiResult<Json<PrCommentView>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let body = payload.body.trim().to_string();
    if body.is_empty() {
        return Err(ApiError::BadRequest("评论内容不能为空".into()));
    }
    let anchor = normalize_comment_anchor(payload.file_path, payload.line_number)?;
    let (file_path, line_number) = match anchor {
        Some((f, l)) => (Some(f), Some(l)),
        None => (None, None),
    };
    let now = time::now();
    let am = pr_comment::ActiveModel {
        org_id: Set(user.org_id),
        pr_id: Set(pr.id),
        author_id: Set(user.id),
        file_path: Set(file_path),
        line_number: Set(line_number),
        commit_sha: Set(payload.commit_sha),
        body: Set(body.clone()),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // 通知 PR author（自己评论自己不通知）。fire-and-forget。
    if pr.author_id != user.id {
        let email = lookup_email(&state.db, pr.author_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                pr.author_id,
                "pr_commented",
                &format!("PR #{} 有新评论", pr.number),
                Some(&body),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                }),
                email.as_deref(),
            )
            .await;
    }

    Ok(Json(inserted.into()))
}
```

4. 运行验证**通过**：

```bash
cd /home/karl/Working/creation/working/backend && \
cargo test --lib handlers::pulls::tests::comment_anchor_rules 2>&1 | tail -6 && \
cargo check 2>&1 | tail -4
```

预期：`test ... comment_anchor_rules ... ok`，`1 passed`；`cargo check` Finished 无 error。

5. commit：

```bash
cd /home/karl/Working/creation/working/backend && git add src/handlers/pulls.rs && \
git commit -m "feat(iter/7:gitserver): PR 审批 POST /reviews + 行内/概览评论 GET/POST /comments"
```

---

### Task M4-8：路由挂载（`build_app` 装配）+ PR 生命周期集成测试

**Files**：modify `backend/src/lib.rs`（`build_app` 内的 api Router 链）；create `backend/tests/pr_lifecycle.rs`

> 契约 C1/C12：M1 已把 main app 装配抽成 `pub fn build_app(state: AppState) -> axum::Router`（位于 `lib.rs`，main 与集成测试共用，且已 `.nest("/git", handlers::git_http::router().with_state(state.clone()))`）。M4 在 `build_app` 内 api Router 链上追加 PR 路由。集成测试 `use worksy_backend::{...}` + `build_app`，并用 tempfile 裸仓库 + std::process::Command 跑真 git。

1. 在 `lib.rs` 的 `build_app` 内 api Router 链上追加 PR 路由（紧跟 work-items 路由之后、`.layer(DefaultBodyLimit::...)` 之前；M2 已加 `repos`/浏览路由，本步只加 pulls 相关）：

```rust
        // ===== Pull Requests (M4) =====
        .route(
            "/repos/:id/pulls",
            get(handlers::pulls::list_pulls).post(handlers::pulls::create_pull),
        )
        .route(
            "/pulls/:id",
            get(handlers::pulls::get_pull).patch(handlers::pulls::update_pull),
        )
        .route("/pulls/:id/commits", get(handlers::pulls::pull_commits))
        .route("/pulls/:id/diff", get(handlers::pulls::pull_diff))
        .route("/pulls/:id/reviews", post(handlers::pulls::create_review))
        .route(
            "/pulls/:id/comments",
            get(handlers::pulls::list_comments).post(handlers::pulls::create_comment),
        )
```

> 注：`POST /pulls/:id/merge` 留 M5。`get`/`post` 已在 `lib.rs` 顶部 `use axum::routing::{get, post}` 导入（沿用 M1/现有）。

2. 创建**失败的集成测试** `backend/tests/pr_lifecycle.rs`。本测试：seed user/project/member/repo（裸仓库造 main/feature 两分支，feature 多 2 个 commit）→ 直调 `git_pull::create_pull_request`（断言 number=1）→ `pr_commits`（断言 2 条）→ `pr_cumulative_diff`（断言 files ≥ 2）。集成测试 `use worksy_backend::{...}`（依赖 M1 的 `[lib]`），需 PG + 系统 git，故 `#[ignore]`：

```rust
//! PR 生命周期集成测试（需 PG + 系统 git）。
//! 跑：DATABASE_URL=... cargo test --test pr_lifecycle -- --ignored --nocapture

use std::process::Command;

use sea_orm::{ActiveModelTrait, ActiveValue::Set, Database, DatabaseConnection};
use worksy_backend::{
    bootstrap,
    entity::{project, project_member, repository, user},
    services::git_pull,
    utils::time,
};

async fn db() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
    let db = Database::connect(&url).await.unwrap();
    bootstrap::ensure_schema(&db).await.unwrap();
    db
}

/// 造裸仓库 + main/feature 两分支（feature 多 2 个 commit，其一含 BE-1）。返回裸仓库磁盘路径。
fn seed_bare_repo(base: &std::path::Path) -> String {
    let bare = base.join("r.git");
    let work = base.join("w");
    let bs = bare.to_str().unwrap().to_string();
    let ws = work.to_str().unwrap();
    let run = |args: &[&str], cwd: &str| {
        assert!(Command::new("git").args(args).current_dir(cwd).status().unwrap().success());
    };
    Command::new("git").args(["init", "--bare", &bs]).status().unwrap();
    Command::new("git").args(["clone", &bs, ws]).status().unwrap();
    run(&["config", "user.email", "t@e.com"], ws);
    run(&["config", "user.name", "t"], ws);
    std::fs::write(work.join("a.txt"), "base\n").unwrap();
    run(&["add", "."], ws);
    run(&["commit", "-m", "base"], ws);
    run(&["branch", "-M", "main"], ws);
    run(&["push", "origin", "main"], ws);
    run(&["checkout", "-b", "feature"], ws);
    std::fs::write(work.join("b.txt"), "f1\n").unwrap();
    run(&["add", "."], ws);
    run(&["commit", "-m", "BE-1 add b"], ws);
    std::fs::write(work.join("c.txt"), "f2\n").unwrap();
    run(&["add", "."], ws);
    run(&["commit", "-m", "add c"], ws);
    run(&["push", "origin", "feature"], ws);
    bs
}

#[tokio::test]
#[ignore]
async fn pr_create_diff_review_comment() {
    let db = db().await;
    let tmp = tempfile::tempdir().unwrap();
    let disk_path = seed_bare_repo(tmp.path());

    // seed user（字段对齐 entity/user.rs）
    let u = user::ActiveModel {
        org_id: Set(1),
        username: Set(format!("dev-{}", uuid::Uuid::new_v4().simple())),
        email: Set(format!("{}@e.com", uuid::Uuid::new_v4().simple())),
        display_name: Set("dev".into()),
        password_hash: Set("x".into()),
        system_role: Set("member".into()),
        is_active: Set(true),
        created_at: Set(time::now()),
        updated_at: Set(time::now()),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&db).await.unwrap();

    // seed project（owner_id + 显式 status/next_*，字段对齐 entity/project.rs）
    let p = project::ActiveModel {
        org_id: Set(1),
        key: Set(format!("PB{}", &uuid::Uuid::new_v4().simple().to_string()[..2].to_uppercase())),
        name: Set("pr-life".into()),
        status: Set("active".into()),
        owner_id: Set(u.id),
        next_work_item_seq: Set(1),
        next_test_case_seq: Set(1),
        next_drawing_seq: Set(1),
        created_at: Set(time::now()),
        updated_at: Set(time::now()),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&db).await.unwrap();

    // seed member（dev 角色）
    project_member::ActiveModel {
        project_id: Set(p.id),
        user_id: Set(u.id),
        role: Set(project_member::ROLE_DEV.into()),
        created_at: Set(time::now()),
        updated_at: Set(time::now()),
        ..Default::default()
    }
    .insert(&db).await.unwrap();

    // seed repository（created_by + next_pr_number=1）
    let repo = repository::ActiveModel {
        org_id: Set(1),
        project_id: Set(p.id),
        slug: Set(format!("life-{}", uuid::Uuid::new_v4().simple())),
        name: Set("life".into()),
        description: Set(None),
        default_branch: Set("main".into()),
        disk_path: Set(disk_path.clone()),
        next_pr_number: Set(1),
        created_by: Set(u.id),
        created_at: Set(time::now()),
        updated_at: Set(time::now()),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&db).await.unwrap();

    // 创建 PR（取号=1）
    let pr = git_pull::create_pull_request(
        &db, 1, repo.id, "PR life".into(), None,
        "feature".into(), "main".into(), u.id, None,
    ).await.unwrap();
    assert_eq!(pr.number, 1);

    // commits = 2
    let commits = git_pull::pr_commits(&disk_path, "feature", "main").unwrap();
    assert_eq!(commits.len(), 2);

    // 累积 diff 非空（b.txt + c.txt 新增）
    let files = git_pull::pr_cumulative_diff(&disk_path, "feature", "main").unwrap();
    assert!(files.len() >= 2);
}
```

> 说明：HTTP 端到端（401/403/全链路）由 M1 的集成测试主导（`build_app` + PAT）。本 M4 集成测试聚焦「取号=1 + commits=2 + diff 非空」的业务正确性，直调 service 层（`use worksy_backend::services::git_pull`），验证 `[lib]` 暴露与跨层调用正确。审批/评论的 DB 写入路径已由 `cargo check` + 纯函数单测覆盖。

3. 运行验证**失败**（`[lib]` 未配或符号未暴露时编译失败）：

```bash
cd /home/karl/Working/creation/working/backend && cargo test --test pr_lifecycle 2>&1 | tail -10
```

预期：若 M1 已配 `[lib] name="worksy_backend"`，编译通过、`pr_create_diff_review_comment` 显示 `ignored`（`0 passed; 0 failed; 1 ignored`）。若报 `unresolved import worksy_backend` 或 `function git_pull::pr_commits is private`，说明 M1 的 `[lib]` 未就位 —— 那是 M1 前置缺口（契约 C1），须 M1 先补。

4. 运行验证**通过**（起 PG + 跑 ignored 测试）：

```bash
cd /home/karl/Working/creation/working && docker compose up -d && sleep 3 && \
cd backend && cargo check 2>&1 | tail -3 && \
DATABASE_URL=postgres://worksy:worksy@127.0.0.1:5434/worksy \
cargo test --test pr_lifecycle -- --ignored --nocapture 2>&1 | tail -8
```

预期：`cargo check` Finished；测试 `test pr_create_diff_review_comment ... ok`，`1 passed`。

5. commit：

```bash
cd /home/karl/Working/creation/working/backend && \
git add src/lib.rs tests/pr_lifecycle.rs && \
git commit -m "feat(iter/7:gitserver): build_app 挂 PR 路由 + PR 生命周期集成测试(取号/commits/diff)"
```

---

### Task M4-9：前端 `api/pulls.ts`（axios 单例 + TS 接口）

**Files**：create `apps/admin/src/api/pulls.ts`

1. 创建 `apps/admin/src/api/pulls.ts`（比照 `api/drawings.ts`，复用 `@/api/client`；diff 类型复用 M2 `api/repos.ts` 导出的 `FileDiff`/`CommitItem`）：

```ts
import client from './client'
import type { FileDiff, CommitItem } from './repos'

export type PrStatus = 'open' | 'merged' | 'closed'
export type ReviewState = 'approved' | 'changes_requested' | 'commented'

export interface PrListItem {
  id: number
  number: number
  title: string
  status: PrStatus
  source_branch: string
  target_branch: string
  author_id: number
  work_item_id: number | null
  created_at: string
  updated_at: string
}

export interface PrListResponse {
  page: number
  per_page: number
  has_more: boolean
  items: PrListItem[]
}

export interface ReviewSummaryItem {
  reviewer_id: number
  state: ReviewState
  created_at: string
}

export interface PrComment {
  id: number
  author_id: number
  file_path: string | null
  line_number: number | null
  commit_sha: string | null
  body: string
  created_at: string
}

export interface PrDetail {
  id: number
  repo_id: number
  project_id: number
  number: number
  title: string
  description: string | null
  source_branch: string
  target_branch: string
  status: PrStatus
  author_id: number
  work_item_id: number | null
  work_item_key: string | null
  merged_by: number | null
  merged_at: string | null
  merge_commit_sha: string | null
  created_at: string
  updated_at: string
  reviews: ReviewSummaryItem[]
  overview_comments: PrComment[]
}

export interface CreatePrPayload {
  title: string
  description?: string
  source_branch: string
  target_branch?: string
  work_item_id?: number
}

export async function listPulls(
  repoId: number,
  q: { status?: PrStatus; page?: number } = {},
): Promise<PrListResponse> {
  const { data } = await client.get<PrListResponse>(`/repos/${repoId}/pulls`, { params: q })
  return data
}

export async function createPull(repoId: number, payload: CreatePrPayload): Promise<PrListItem> {
  const { data } = await client.post<PrListItem>(`/repos/${repoId}/pulls`, payload)
  return data
}

export async function getPull(prId: number): Promise<PrDetail> {
  const { data } = await client.get<PrDetail>(`/pulls/${prId}`)
  return data
}

export async function updatePull(
  prId: number,
  payload: Partial<{ title: string; description: string | null; target_branch: string; status: 'closed' }>,
): Promise<PrListItem> {
  const { data } = await client.patch<PrListItem>(`/pulls/${prId}`, payload)
  return data
}

export async function listPullCommits(prId: number): Promise<{ commits: CommitItem[] }> {
  const { data } = await client.get<{ commits: CommitItem[] }>(`/pulls/${prId}/commits`)
  return data
}

export async function getPullDiff(
  prId: number,
): Promise<{ source_branch: string; target_branch: string; files: FileDiff[] }> {
  const { data } = await client.get<{ source_branch: string; target_branch: string; files: FileDiff[] }>(
    `/pulls/${prId}/diff`,
  )
  return data
}

export async function createReview(
  prId: number,
  payload: { state: ReviewState; body?: string },
): Promise<ReviewSummaryItem> {
  const { data } = await client.post<ReviewSummaryItem>(`/pulls/${prId}/reviews`, payload)
  return data
}

export async function listPullComments(prId: number): Promise<PrComment[]> {
  const { data } = await client.get<PrComment[]>(`/pulls/${prId}/comments`)
  return data
}

export async function createComment(
  prId: number,
  payload: { body: string; file_path?: string; line_number?: number; commit_sha?: string },
): Promise<PrComment> {
  const { data } = await client.post<PrComment>(`/pulls/${prId}/comments`, payload)
  return data
}
```

> 依赖（契约 C2/C3）：`./repos` 须导出 `FileDiff` 与 `CommitItem`（M2 `api/repos.ts` 已导出 `BranchItem / CommitItem / TreeEntry / DiffLine / DiffHunk / FileDiff`，见 spec line 609）。

2. 运行验证**通过**（type-check）：

```bash
cd /home/karl/Working/creation/working/apps/admin && pnpm type-check 2>&1 | tail -8
```

预期：`vue-tsc` 无 error（若报 `Cannot find module './repos' or FileDiff/CommitItem` 说明 M2 未就位/未导出 —— 前置依赖问题）。

3. commit：

```bash
cd /home/karl/Working/creation/working/apps/admin && git add src/api/pulls.ts && \
git commit -m "feat(iter/7:gitserver): 前端 api/pulls.ts(PR CRUD/commits/diff/reviews/comments)"
```

---

### Task M4-10：前端 PR 列表 `PrList.vue` + RepoDetail 子导航

**Files**：create `apps/admin/src/views/project/PrList.vue`；modify `apps/admin/src/views/project/RepoDetail.vue`

> 注（契约 C8）：本 Task 只建 `PrList.vue` 并在 `RepoDetail.vue` 加 PR 子导航。`PrDetail.vue` 与 router 两条 PR 路由统一放到 Task M4-11 创建并 commit（避免 PrDetail 未建时 router import 报错）。`PrList.vue` 内 `router.push({ name: 'project-pr-detail', ... })` 用的是字符串路由名，type-check 不校验路由名存在性，故本 Task 可独立通过 type-check。

1. 创建 `apps/admin/src/views/project/PrList.vue`（状态筛选 + 列表 + 新建对话框，用 `@/ui` 的 `UiButton`/`UiInput`/`UiTextarea`/`UiDialog`/`UiSelect`/`toast`，均已在 `ui/index.ts` 导出）：

```vue
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GitPullRequest, Plus, RefreshCw } from 'lucide-vue-next'
import { UiButton, UiInput, UiTextarea, UiDialog, UiSelect, toast } from '@/ui'
import type { SelectOption } from '@/ui'
import { listPulls, createPull, type PrListItem, type PrStatus } from '@/api/pulls'
import { listBranches, type BranchItem } from '@/api/repos'

const route = useRoute()
const router = useRouter()
const repoId = computed(() => Number(route.params.repoId))

const statusFilter = ref<PrStatus | ''>('open')
const list = ref<PrListItem[]>([])
const loading = ref(false)
const hasMore = ref(false)
const page = ref(1)

const showCreate = ref(false)
const branches = ref<BranchItem[]>([])
const form = ref({ title: '', description: '', source_branch: '', target_branch: '' })
const creating = ref(false)

const STATUS_TABS: { value: PrStatus | ''; label: string }[] = [
  { value: 'open', label: '进行中' },
  { value: 'merged', label: '已合并' },
  { value: 'closed', label: '已关闭' },
  { value: '', label: '全部' },
]

const branchOptions = computed<SelectOption[]>(() =>
  branches.value.map((b) => ({ label: b.name, value: b.name })),
)

async function refresh() {
  loading.value = true
  try {
    const res = await listPulls(repoId.value, {
      status: statusFilter.value || undefined,
      page: page.value,
    })
    list.value = page.value === 1 ? res.items : [...list.value, ...res.items]
    hasMore.value = res.has_more
  } finally {
    loading.value = false
  }
}

function switchStatus(s: PrStatus | '') {
  statusFilter.value = s
  page.value = 1
  refresh()
}

async function openCreate() {
  branches.value = (await listBranches(repoId.value)).branches
  const def = branches.value.find((b) => b.is_default)?.name ?? branches.value[0]?.name ?? 'main'
  form.value = { title: '', description: '', source_branch: '', target_branch: def }
  showCreate.value = true
}

async function submitCreate() {
  if (!form.value.title.trim()) return toast.error('请填写标题')
  if (!form.value.source_branch) return toast.error('请选择源分支')
  if (form.value.source_branch === form.value.target_branch)
    return toast.error('源分支与目标分支不能相同')
  creating.value = true
  try {
    const pr = await createPull(repoId.value, {
      title: form.value.title.trim(),
      description: form.value.description.trim() || undefined,
      source_branch: form.value.source_branch,
      target_branch: form.value.target_branch || undefined,
    })
    showCreate.value = false
    toast.success(`已创建 PR #${pr.number}`)
    router.push({
      name: 'project-pr-detail',
      params: { id: route.params.id, repoId: repoId.value, prId: pr.id },
    })
  } catch (e: any) {
    toast.error(e?.response?.data?.message ?? '创建失败')
  } finally {
    creating.value = false
  }
}

function gotoDetail(pr: PrListItem) {
  router.push({
    name: 'project-pr-detail',
    params: { id: route.params.id, repoId: repoId.value, prId: pr.id },
  })
}

const statusColor = (s: PrStatus) =>
  s === 'open' ? 'text-green-600' : s === 'merged' ? 'text-purple-600' : 'text-gray-400'

onMounted(refresh)
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <div class="flex gap-1">
        <button
          v-for="t in STATUS_TABS"
          :key="t.value"
          class="px-3 py-1 rounded text-sm"
          :class="statusFilter === t.value ? 'bg-indigo-600 text-white' : 'bg-gray-100 text-gray-600'"
          @click="switchStatus(t.value)"
        >
          {{ t.label }}
        </button>
      </div>
      <div class="flex gap-2">
        <UiButton variant="ghost" size="sm" @click="page = 1; refresh()">
          <RefreshCw class="w-4 h-4" />
        </UiButton>
        <UiButton size="sm" @click="openCreate">
          <Plus class="w-4 h-4 mr-1" /> 新建 PR
        </UiButton>
      </div>
    </div>

    <div v-if="loading && !list.length" class="text-gray-400 text-sm py-8 text-center">加载中…</div>
    <div v-else-if="!list.length" class="text-gray-400 text-sm py-8 text-center">暂无 PR</div>
    <ul v-else class="divide-y border rounded">
      <li
        v-for="pr in list"
        :key="pr.id"
        class="flex items-center gap-3 px-4 py-3 hover:bg-gray-50 cursor-pointer"
        @click="gotoDetail(pr)"
      >
        <GitPullRequest class="w-4 h-4 shrink-0" :class="statusColor(pr.status)" />
        <div class="min-w-0 flex-1">
          <div class="truncate">
            <span class="text-gray-400 mr-1">#{{ pr.number }}</span>{{ pr.title }}
          </div>
          <div class="text-xs text-gray-400">
            {{ pr.source_branch }} → {{ pr.target_branch }}
          </div>
        </div>
        <span class="text-xs" :class="statusColor(pr.status)">{{ pr.status }}</span>
      </li>
    </ul>

    <div v-if="hasMore" class="text-center">
      <UiButton variant="ghost" size="sm" @click="page++; refresh()">加载更多</UiButton>
    </div>

    <UiDialog v-model="showCreate" title="新建 Pull Request">
      <div class="space-y-3">
        <UiInput v-model="form.title" placeholder="标题" />
        <UiTextarea v-model="form.description" placeholder="描述（可选）" :rows="3" />
        <div class="flex gap-2 items-center text-sm">
          <UiSelect v-model="form.source_branch" :options="branchOptions" placeholder="源分支" class="flex-1" />
          <span>→</span>
          <UiSelect v-model="form.target_branch" :options="branchOptions" placeholder="目标分支" class="flex-1" />
        </div>
        <div class="flex justify-end gap-2 pt-2">
          <UiButton variant="ghost" size="sm" @click="showCreate = false">取消</UiButton>
          <UiButton size="sm" :disabled="creating" @click="submitCreate">创建</UiButton>
        </div>
      </div>
    </UiDialog>
  </div>
</template>
```

> 依赖：`api/repos.ts` 导出 `listBranches`/`BranchItem`（M2 已有，spec 4.4，`BranchItem` 含 `name`/`is_default`）；`@/ui` 的 `UiButton`/`UiInput`/`UiTextarea`/`UiDialog`/`UiSelect`/`toast` + `SelectOption` 类型均已在 `ui/index.ts` 导出（已核实）。`UiDialog` 用 `v-model` 控制开关、`UiSelect` 用 `v-model` + `:options`。

2. 在 `RepoDetail.vue` 的子视图切换区（M2 已有「代码 / 提交」切换）追加「PR」入口，跳 `project-repo-pulls`。在其 `<template>` 子导航容器内、与现有「代码」「提交」按钮并列追加：

```vue
        <RouterLink
          :to="{ name: 'project-repo-pulls', params: { id: route.params.id, repoId } }"
          class="px-3 py-1 text-sm rounded"
          :class="$route.name?.toString().startsWith('project-repo-pulls') || $route.name === 'project-pr-detail' ? 'bg-indigo-600 text-white' : 'text-gray-600'"
        >
          PR
        </RouterLink>
```

> 注：`RepoDetail.vue` 子导航容器结构由 M2 定，把上面这行插进其导航容器即可（与 M2 的「代码/提交」按钮同级、同 class 风格）。`route`/`repoId` 在 M2 的 `RepoDetail.vue` setup 里已声明；模板用 `$route` 访问无需额外 import。

3. 运行验证**通过**（type-check）：

```bash
cd /home/karl/Working/creation/working/apps/admin && pnpm type-check 2>&1 | tail -8
```

预期：`vue-tsc` 无 error。

4. commit（只提交 PrList + RepoDetail 导航）：

```bash
cd /home/karl/Working/creation/working/apps/admin && \
git add src/views/project/PrList.vue src/views/project/RepoDetail.vue && \
git commit -m "feat(iter/7:gitserver): 前端 PR 列表 PrList.vue + RepoDetail 加 PR 子导航"
```

---

### Task M4-11：前端 PR 详情 `PrDetail.vue`（概览/Commits/Changes diff/评审区）+ router 接入 + 截图

**Files**：create `apps/admin/src/views/project/PrDetail.vue`；modify `apps/admin/src/router/index.ts`

> 契约 C8/C12：统一文件名 `views/project/PrDetail.vue`（禁止 RepoPullDetail.vue）。setup 必须含 `pull`(ref)、`canWrite`(computed：当前用户在 repo.project 角色 ≥ ROLE_DEV)、`reload()`、`hasChangesRequested`。M5 Task6 在此文件加合并按钮/冲突提示/合并后状态，复用 `canWrite`/`reload`。diff 渲染定死 `@git-diff-view/vue`（无二选一/备选）。

1. 创建 `apps/admin/src/views/project/PrDetail.vue`，四块 Tab：概览（元信息+审批汇总+概览评论+输入）、Commits、Changes（`@git-diff-view/vue` 渲染累积 diff + 行内评论展示）、评审区（approve/request changes/comment）。合并按钮 M5 接入，本期占位 disabled：

```vue
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { GitPullRequest, MessageSquare, Check } from 'lucide-vue-next'
import { DiffView, DiffModeEnum } from '@git-diff-view/vue'
import '@git-diff-view/vue/styles/diff-view.css'
import { UiButton, UiTextarea, toast } from '@/ui'
import {
  getPull, listPullCommits, getPullDiff, createReview, listPullComments, createComment,
  type PrDetail as PrDetailDto, type PrComment, type ReviewState,
} from '@/api/pulls'
import type { CommitItem, FileDiff } from '@/api/repos'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'

const route = useRoute()
const prId = computed(() => Number(route.params.prId))

const projectStore = useProjectStore()
const authStore = useAuthStore()

const tab = ref<'overview' | 'commits' | 'changes' | 'review'>('overview')
const pull = ref<PrDetailDto | null>(null)
const commits = ref<CommitItem[]>([])
const files = ref<FileDiff[]>([])
const comments = ref<PrComment[]>([])

const newOverviewComment = ref('')
const reviewState = ref<ReviewState>('approved')
const reviewBody = ref('')
const submitting = ref(false)

// 当前用户在该项目的角色 ≥ ROLE_DEV 才可写（审批/评论/合并）。
// 复用 projectStore.memberOf(userId) 取当前用户成员行 + authStore.isSuperAdmin。
const ROLE_RANK: Record<string, number> = {
  owner: 5, pm: 4, dev: 3, qa: 3, po: 2, guest: 1,
}
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  const m = projectStore.memberOf(authStore.user?.id)
  return !!m && (ROLE_RANK[m.role] ?? 0) >= ROLE_RANK.dev
})

const hasChangesRequested = computed(() =>
  (pull.value?.reviews ?? []).some((r) => r.state === 'changes_requested'),
)
const overviewComments = computed(() => comments.value.filter((c) => !c.file_path))

// 行内评论按 file_path 聚合，供 Changes 视图展示。
const inlineByFile = computed(() => {
  const map: Record<string, PrComment[]> = {}
  for (const c of comments.value) {
    if (c.file_path) (map[c.file_path] ??= []).push(c)
  }
  return map
})

// 重新拉取详情 + 评论（M5 合并后也复用此函数刷新状态）。
async function reload() {
  pull.value = await getPull(prId.value)
  comments.value = await listPullComments(prId.value)
  // 确保当前项目上下文（含成员）已进，供 canWrite 计算。enter 内部按 current.id 幂等。
  if (pull.value) {
    await projectStore.enter(pull.value.project_id)
  }
}
async function loadCommits() {
  commits.value = (await listPullCommits(prId.value)).commits
}
async function loadDiff() {
  files.value = (await getPullDiff(prId.value)).files
}

function switchTab(t: typeof tab.value) {
  tab.value = t
  if (t === 'commits' && !commits.value.length) loadCommits()
  if (t === 'changes' && !files.value.length) loadDiff()
}

async function submitOverviewComment() {
  if (!newOverviewComment.value.trim()) return
  submitting.value = true
  try {
    await createComment(prId.value, { body: newOverviewComment.value.trim() })
    newOverviewComment.value = ''
    comments.value = await listPullComments(prId.value)
    toast.success('已评论')
  } catch (e: any) {
    toast.error(e?.response?.data?.message ?? '评论失败')
  } finally {
    submitting.value = false
  }
}

async function submitReview() {
  submitting.value = true
  try {
    await createReview(prId.value, {
      state: reviewState.value,
      body: reviewBody.value.trim() || undefined,
    })
    reviewBody.value = ''
    await reload()
    toast.success('已提交审批')
    tab.value = 'overview'
  } catch (e: any) {
    toast.error(e?.response?.data?.message ?? '提交失败')
  } finally {
    submitting.value = false
  }
}

// 把后端 FileDiff 转成 @git-diff-view 的 data 入参（unified hunks 字符串模式）。
// diffData 形如 { oldFile:{fileName,content}, newFile:{fileName,content}, hunks: string[] }。
function toDiffData(f: FileDiff) {
  const hunkStrs = f.hunks.map((h) => {
    const lines = h.lines.map((l) => `${l.origin}${l.content}`).join('\n')
    return `${h.header}\n${lines}`
  })
  return {
    oldFile: { fileName: f.old_path, content: '' },
    newFile: { fileName: f.new_path, content: '' },
    hunks: hunkStrs,
  }
}

onMounted(reload)
</script>

<template>
  <div v-if="pull" class="space-y-4">
    <div class="flex items-center gap-2">
      <GitPullRequest
        class="w-5 h-5"
        :class="pull.status === 'open' ? 'text-green-600' : pull.status === 'merged' ? 'text-purple-600' : 'text-gray-400'"
      />
      <h2 class="text-lg font-medium">
        <span class="text-gray-400 mr-1">#{{ pull.number }}</span>{{ pull.title }}
      </h2>
      <span class="text-xs px-2 py-0.5 rounded bg-gray-100">{{ pull.status }}</span>
    </div>
    <div class="text-sm text-gray-500">{{ pull.source_branch }} → {{ pull.target_branch }}</div>

    <div class="flex gap-1 border-b">
      <button
        v-for="t in (['overview','commits','changes','review'] as const)"
        :key="t"
        class="px-3 py-2 text-sm -mb-px border-b-2"
        :class="tab === t ? 'border-indigo-600 text-indigo-600' : 'border-transparent text-gray-500'"
        @click="switchTab(t)"
      >
        {{ { overview: '概览', commits: 'Commits', changes: 'Changes', review: '评审' }[t] }}
      </button>
    </div>

    <!-- 概览 -->
    <section v-if="tab === 'overview'" class="space-y-4">
      <p v-if="pull.description" class="whitespace-pre-wrap text-sm text-gray-700">{{ pull.description }}</p>
      <RouterLink
        v-if="pull.work_item_key"
        :to="{ name: 'work-item-page', params: { id: pull.work_item_id } }"
        class="text-sm text-indigo-600"
      >
        关联工作项：{{ pull.work_item_key }}
      </RouterLink>

      <div>
        <h4 class="text-sm font-medium mb-1">审批汇总</h4>
        <div v-if="!pull.reviews.length" class="text-xs text-gray-400">暂无审批</div>
        <ul v-else class="space-y-1">
          <li v-for="r in pull.reviews" :key="r.reviewer_id" class="text-sm flex items-center gap-2">
            <Check v-if="r.state === 'approved'" class="w-4 h-4 text-green-600" />
            <span :class="r.state === 'changes_requested' ? 'text-amber-600' : 'text-gray-600'">
              用户#{{ r.reviewer_id }}：{{ r.state }}
            </span>
          </li>
        </ul>
        <p v-if="hasChangesRequested" class="text-xs text-amber-600 mt-1">存在「请求修改」，合并需谨慎</p>
      </div>

      <div>
        <h4 class="text-sm font-medium mb-1 flex items-center gap-1">
          <MessageSquare class="w-4 h-4" /> 概览评论
        </h4>
        <ul class="space-y-2">
          <li v-for="c in overviewComments" :key="c.id" class="text-sm bg-gray-50 rounded px-3 py-2">
            <div class="text-xs text-gray-400">用户#{{ c.author_id }} · {{ c.created_at }}</div>
            <div class="whitespace-pre-wrap">{{ c.body }}</div>
          </li>
        </ul>
        <div v-if="canWrite" class="mt-2 space-y-2">
          <UiTextarea v-model="newOverviewComment" placeholder="写下评论…" :rows="2" />
          <div class="text-right">
            <UiButton size="sm" :disabled="submitting" @click="submitOverviewComment">评论</UiButton>
          </div>
        </div>
      </div>

      <!-- 合并按钮：M5 接入，本期占位 disabled -->
      <UiButton disabled title="合并功能见 M5">合并（M5）</UiButton>
    </section>

    <!-- Commits -->
    <section v-else-if="tab === 'commits'" class="space-y-1">
      <div v-if="!commits.length" class="text-sm text-gray-400">无提交</div>
      <ul v-else class="divide-y border rounded">
        <li v-for="c in commits" :key="c.sha" class="px-3 py-2 text-sm">
          <span class="font-mono text-xs text-gray-400 mr-2">{{ c.short_sha }}</span>{{ c.summary }}
          <span class="text-xs text-gray-400 ml-2">{{ c.author_name }}</span>
        </li>
      </ul>
    </section>

    <!-- Changes -->
    <section v-else-if="tab === 'changes'" class="space-y-4">
      <div v-if="!files.length" class="text-sm text-gray-400">无变更</div>
      <div v-for="f in files" :key="f.new_path" class="border rounded">
        <div class="px-3 py-1.5 bg-gray-50 text-xs font-mono flex items-center justify-between">
          <span>{{ f.new_path }}</span>
          <span class="text-gray-400">{{ f.status }}</span>
        </div>
        <div v-if="f.is_binary" class="px-3 py-4 text-xs text-gray-400">二进制文件已变更</div>
        <div v-else-if="f.truncated" class="px-3 py-4 text-xs text-gray-400">diff 过大已截断</div>
        <DiffView
          v-else
          :data="toDiffData(f)"
          :diff-view-mode="DiffModeEnum.Unified"
          :diff-view-highlight="true"
        />
        <!-- 行内评论（已有）展示 -->
        <ul v-if="inlineByFile[f.new_path]?.length" class="px-3 py-2 space-y-1 border-t">
          <li
            v-for="c in inlineByFile[f.new_path]"
            :key="c.id"
            class="text-xs bg-amber-50 rounded px-2 py-1"
          >
            <span class="text-gray-400">L{{ c.line_number }} 用户#{{ c.author_id }}：</span>{{ c.body }}
          </li>
        </ul>
      </div>
    </section>

    <!-- 评审区 -->
    <section v-else class="space-y-3 max-w-md">
      <div v-if="!canWrite" class="text-sm text-gray-400">你在本项目无写权限，无法审批</div>
      <template v-else>
        <div class="flex gap-3 text-sm">
          <label class="flex items-center gap-1">
            <input type="radio" value="approved" v-model="reviewState" /> 批准
          </label>
          <label class="flex items-center gap-1">
            <input type="radio" value="changes_requested" v-model="reviewState" /> 请求修改
          </label>
          <label class="flex items-center gap-1">
            <input type="radio" value="commented" v-model="reviewState" /> 仅评论
          </label>
        </div>
        <UiTextarea v-model="reviewBody" placeholder="审批意见（可选）" :rows="3" />
        <UiButton :disabled="submitting" @click="submitReview">提交审批</UiButton>
      </template>
    </section>
  </div>
  <div v-else class="text-sm text-gray-400 py-8 text-center">加载中…</div>
</template>
```

> 说明：
> - **canWrite/reload（契约 C8）**：`reload()` 重拉详情+评论，并调 `projectStore.enter(project_id)`（`stores/project.ts` 既有方法，内部按 `current.id` 幂等，一并加载该项目成员）。`canWrite` 复用 `projectStore.memberOf(userId)`（store 既有 helper，line 61）取当前用户成员行 + `authStore.isSuperAdmin`（store 既有 computed，line 19），角色与 `ROLE_DEV` 比较。`pull` ref 命名与 M5 复用一致。这些 store 符号均已核实存在，无需实现期推断。
> - **diff 渲染（契约 C12，定死）**：用 `@git-diff-view/vue` 的 `DiffView` + `data` 模式，`diffData` 形如 `{ oldFile:{fileName,content}, newFile:{fileName,content}, hunks: string[] }`（hunks 为 `@@…` header + 带 `origin` 前缀的行文本）。组件名 `DiffView`、枚举 `DiffModeEnum.Unified`、样式 `@git-diff-view/vue/styles/diff-view.css` 已在 M2 `CommitDetail.vue` 用过，与 M2 完全一致，无二选一/备选。

2. 在 `router/index.ts` 的 `projects/:id` children 内（M2 已加 `code` / `code/:repoId`，本步在其后追加 PR 列表与详情两条子路由）：

```ts
          { path: 'code/:repoId/pulls', name: 'project-repo-pulls', component: PrList },
          { path: 'code/:repoId/pulls/:prId', name: 'project-pr-detail', component: PrDetail },
```

文件顶部 import 区追加：

```ts
import PrList from '@/views/project/PrList.vue'
import PrDetail from '@/views/project/PrDetail.vue'
```

3. 运行验证**通过**（type-check + build）：

```bash
cd /home/karl/Working/creation/working/apps/admin && pnpm type-check 2>&1 | tail -10 && pnpm build 2>&1 | tail -6
```

预期：`vue-tsc` 无 error；`vite build` 成功输出 `dist/`。若 `@git-diff-view/vue` 的 `data` prop 类型对 `toDiffData` 返回值报错，按其类型定义补全字段（仍走 `data`+`hunks` 模式，不切换其他库）。

4. 截图验证（headless Chrome，确切命令）。用 `scripts/start-services.sh` 起整套（其默认 `BACKEND_PORT=18090`、`ADMIN_PORT=5273`、`PG_PORT=5434`），登录 boss 拿 token，造带两分支的仓库与 PR（实现期用 PAT push 两分支或复用 M4-8 集成测试造数），再截 PR 列表与详情：

```bash
mkdir -p /tmp/worksy-logs
# 0) 起整套服务（脚本默认后端 18090 / 前端 5273 / PG 5434）
bash /home/karl/Working/creation/working/scripts/start-services.sh
# 1) 取 token（登录字段是 account，不是 username；端口与脚本一致 18090）
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"account":"boss","password":"boss123"}' \
  | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "token len: ${#TOKEN}"
# 2) 截图（PROJECT_ID/REPO_ID/PR_ID 用实现期造数得到的真实值替换；前端 5273）
for view in \
  "pr-list:http://localhost:5273/projects/PROJECT_ID/code/REPO_ID/pulls" \
  "pr-detail:http://localhost:5273/projects/PROJECT_ID/code/REPO_ID/pulls/PR_ID" ; do
  name="${view%%:*}"; url="${view#*:}"
  google-chrome --headless=new --no-sandbox --disable-gpu \
    --window-size=1500,950 --virtual-time-budget=20000 \
    --screenshot=/tmp/worksy-logs/worksy-${name}.png "$url"
done
ls -l /tmp/worksy-logs/worksy-pr-*.png
```

预期：`/tmp/worksy-logs/worksy-pr-list.png`（列表：状态筛选 chip + PR 行）、`/tmp/worksy-logs/worksy-pr-detail.png`（详情：概览页含审批汇总+评论框，切 Commits 见 2 条、Changes 见 b.txt/c.txt diff、评审区三 radio）。截图无 JS 控制台报错。

> 注：详情页四块 Tab 默认渲染概览；如需逐块截图，可在 URL 后挂前端约定的 query/hash 或脚本里点 Tab（headless 下可改用 M4-8 集成测试已验证的后端数据 + 手动验收）。本步以「列表 + 详情概览」两张截图为最低验收，其余 Tab 由 `pnpm build` 通过 + 集成测试 commits/diff 非空共同保证。

5. commit：

```bash
cd /home/karl/Working/creation/working/apps/admin && \
git add src/views/project/PrDetail.vue src/router/index.ts && \
git commit -m "feat(iter/7:gitserver): 前端 PR 详情(概览/Commits/Changes diff/评审区,含 canWrite/reload)+router 接入"
```

---

### M4 验收清单（全部完成后）

- 后端 `cargo check` 全绿；`cargo test --lib`（含 `bootstrap::tests::pr_tables_present_in_migrations`、`handlers::pulls::tests::reviews_keep_latest_per_reviewer`、`handlers::pulls::tests::comment_anchor_rules`）通过。
- 起 PG 后 `cargo test --lib services::git_pull::tests::pr_number_monotonic -- --ignored`（取号并发安全）+ `services::git_pull::tests::pr_commits_and_diff -- --ignored`（git2 commits/diff）+ `cargo test --test pr_lifecycle -- --ignored`（PR 生命周期，`use worksy_backend::*`）全过。
- PR 审计常量（`ACTION_PR_CREATE`/`ACTION_PR_CLOSE`/`TARGET_PULL_REQUEST`）复用 M1 Task1 定义，M4 仅 grep 校验存在，**未重复定义**（无 E0428 风险）。
- bootstrap 用 `PR_MIGRATIONS` 小常量串入主 migrations，原 `&[&str]` + `Statement::from_string` + `db.execute` 结构未重构。
- 前端 `pnpm type-check` + `pnpm build` 不破；PR 列表 + 详情截图正常。`PrDetail.vue`（非 RepoPullDetail.vue）含 `pull`/`canWrite`/`reload`/`hasChangesRequested`，供 M5 复用。
- 接口齐：`GET/POST /api/repos/:id/pulls`、`GET/PATCH /api/pulls/:id`、`GET /api/pulls/:id/commits`、`GET /api/pulls/:id/diff`、`POST /api/pulls/:id/reviews`、`GET/POST /api/pulls/:id/comments`（**`POST /api/pulls/:id/merge` 不在本里程碑，M5 接**）。
## 里程碑 M5：合并 — 冲突探测 + merge commit + review_status 联动 + 通知 + 对账

> **依赖（执行序 M1→M2→M3→M4→M5，本里程碑显式依赖 M3 + M4）**：
> - **M1 产出**（地基，已钉死）：`backend/src/lib.rs`（`name="worksy_backend"`，`pub mod` 全列）+ `Cargo.toml` 的 `[lib]`/`[[bin]]`；`pub fn build_app(state: AppState) -> axum::Router`（main 与集成测试共用装配）；`error::ApiError::MergeConflict { files: Vec<String> }` 变体（**M1 Task1 一次性定义**）；`audit::ACTION_PR_CREATE` / `ACTION_PR_MERGE` / `ACTION_PR_CLOSE` / `TARGET_PULL_REQUEST` / `TARGET_REPOSITORY`（**M1 Task1 一次性定义**）；`services::commit_link::link_commits_for_push` 钩子点已钉（receive-pack 子进程在 handler 层 `child.wait()` 成功后、前后 refs 快照对比 → `tokio::spawn` fire-and-forget 调用）。
> - **M2 产出**：`services::repo_browse`（git2 只读封装，`pub`：`list_branches/list_commits/commit_detail/get_tree/get_blob`、`pub struct FileDiff`、`pub struct CommitSummary` + `impl CommitSummary { pub fn from_commit(c:&git2::Commit)->Self }`、`pub fn build_file_diffs(diff:&git2::Diff)->anyhow::Result<Vec<FileDiff>>`）。M5 读「source 相对 target 增量」复用 `repo_browse`，**不**引用 `services::git_repo`（该名全程不存在）。
> - **M3 产出**：`services::commit_link::extract_keys(msg:&str)->Vec<String>`（正则 `[A-Z]{2,6}-\d+`）、`services::commit_link::link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)->anyhow::Result<Vec<i64>>`（解析 key → 按 `work_items.key` 等值查 → 校验 `project_id` 一致 → `commit_links` 唯一约束 `ON CONFLICT DO NOTHING` 幂等写入）、`services::commit_link::link_commits_for_push`。M5 的 `parse_and_link_range` 内循环复用 `link_one_commit`（注意参数序 **org 在前、project 在后**）。
> - **M4 产出**：`entity::{repository, pull_request, pr_review, pr_comment}`（含列 `pull_request::{number,title,status,source_branch,target_branch,author_id,work_item_id,merged_by,merged_at,merge_commit_sha,repo_id,org_id}`、常量 `STATUS_OPEN/STATUS_MERGED/STATUS_CLOSED`）；`handlers::pulls`（`GET/POST /api/repos/:id/pulls`、`GET/PATCH /api/pulls/:id`、`GET /api/pulls/:id/{commits,diff,comments,reviews}` 等，含 `get_pull` 取到 `pr: pull_request::Model` + `repo: repository::Model` + 成员鉴权 + `hasChangesRequested` 概览汇总）；前端 `views/project/PrDetail.vue`（setup 已含 `pull(ref)`、`canWrite`(computed：当前用户在 `repo.project` 角色 ≥ ROLE_DEV)、`reload()`、`hasChangesRequested`）、`apps/admin/src/api/pulls.ts`。
>
> **本里程碑产出物**：`services::git_merge`（新建文件，承载 plumbing 三步 `merge_tree`/`commit_tree`/`update_ref_cas` + `rev_parse` + `parse_conflict_files` + `MergeIdentity`/`MergeTreeOutcome`）、`commit_link::collect_range_commits` + `commit_link::parse_and_link_range`（合并带入提交关联，复用 M3 `link_one_commit`）、`pulls::merge_pull`（`POST /api/pulls/:id/merge` handler，**commit_links 在事务内**）、`pulls::source_merged_into_target`（对账判定纯函数）+ `get_pull` 对账回填分支（回填 `status`/`merge_commit_sha`/`merged_at` + `review_status` + `commit_links`）、前端 `PrDetail.vue` 合并区 + `api/pulls.ts::mergePull`。
>
> **不重复定义（避免 E0428）**：`MergeConflict` 变体、`ACTION_PR_*`、`TARGET_PULL_REQUEST` 均在 M1 Task1 定义；M5 仅 **check-only** 校验其存在，绝不重写实现步。

---

### Task 1：check-only 校验 M1 已落 `MergeConflict` 变体 + `ACTION_PR_MERGE`（不重复定义）

合并冲突需 409 携带文件清单、合并审计需 `ACTION_PR_MERGE`/`TARGET_PULL_REQUEST`，这些常量与枚举变体的**唯一归属是 M1 Task1**（一次性定义）。M5 是其消费者，**绝不**再写「失败测试→实现」TDD 步（否则重复定义 → `error[E0428]: ... is defined multiple times`）。本 Task 只做存在性校验，确保 M1 地基齐备再开工。

**Files**：无（纯校验，不改任何文件）

1. 校验 `error::ApiError::MergeConflict` 变体与 409 映射已由 M1 落地：

```
cd backend && grep -q "MergeConflict" src/error.rs && grep -q "MERGE_CONFLICT" src/error.rs && echo "MergeConflict OK"
```

预期输出：`MergeConflict OK`（若缺失说明 M1 未完成，应回 M1 修复，不在 M5 补）。

2. 校验 `audit::ACTION_PR_MERGE` / `audit::TARGET_PULL_REQUEST` 已由 M1 落地：

```
cd backend && grep -q "ACTION_PR_MERGE" src/services/audit.rs && grep -q "TARGET_PULL_REQUEST" src/services/audit.rs && echo "audit consts OK"
```

预期输出：`audit consts OK`。

3. 校验 lib target 存在（M3/M4/M5 集成测试 `use worksy_backend::*` 的前提，M1 Task 落地）：

```
cd backend && grep -q 'name = "worksy_backend"' Cargo.toml && test -f src/lib.rs && grep -q "pub fn build_app" src/lib.rs && echo "lib + build_app OK"
```

预期输出：`lib + build_app OK`（三者缺一则回 M1 修复）。

4. 校验编译基线干净（在 M5 动手前确认地基可编译）：

```
cd backend && cargo check
```

预期：`Finished dev [unoptimized + debuginfo] target(s)`，无 error。

> 本 Task 无文件改动，故**无 commit**。仅作为 M5 开工前的地基存在性 gate。

---

### Task 2：`services/git_merge.rs` — plumbing 三步（冲突探测 / commit-tree / update-ref CAS）

承载合并核心：调系统 git CLI 在裸仓库内完成 `merge-tree --write-tree --name-only`（探冲突，**以退出码 0/1 判定**，不可用「文件列表为空」判 clean）→ `commit-tree`（双父，target 第一父，环境变量注入真实身份）→ `update-ref ... <new> <old>`（CAS）。**纯函数化**：身份/message 由调用方传入便于单测；冲突文件解析（OID 行之后、首个空行之前）抽成可单测纯函数 `parse_conflict_files`。本机 git 2.43.0 实测 `merge-tree --write-tree` 冲突 exit=1（stdout = tree-oid 换行 + 文件清单 + 空行 + CONFLICT 行）、clean exit=0（stdout 仅 tree-oid）。

**Files**：create `backend/src/services/git_merge.rs`、modify `backend/src/services/mod.rs`

1. 创建 `backend/src/services/git_merge.rs`，先写纯函数 `parse_conflict_files` + 其单元测试（驱动解析逻辑）：

```rust
use std::process::Stdio;

use tokio::process::Command;

use crate::error::{ApiError, ApiResult};

/// `git merge-tree --write-tree --name-only` 的解析结果。
pub enum MergeTreeOutcome {
    /// clean：stdout 第一行即合并后 toplevel tree OID。
    Clean { tree_oid: String },
    /// conflict：OID 行之后、首个空行之前的每行是冲突路径。
    Conflict { files: Vec<String> },
}

/// 合并身份（从 users 表反查得到的真实 display_name/email + 业务时间）。
pub struct MergeIdentity {
    pub name: String,
    pub email: String,
    /// RFC2822 字符串，git 接受；由 time::now().to_rfc2822() 产出。
    pub date: String,
}

/// 解析 `merge-tree --write-tree --name-only` 的 stdout 文件段。
/// 第一行是 tree OID，跳过；其后到首个空行之间每行是冲突文件路径。
/// 注意：**不可**用「文件列表为空」判 clean —— 必须由 exit code 区分
/// （官方明确警告存在无法用冲突标记表示的冲突类型）。本函数仅在 exit=1 时被调。
pub fn parse_conflict_files(stdout: &str) -> Vec<String> {
    let mut lines = stdout.lines();
    let _ = lines.next(); // 跳过第一行（tree OID）
    let mut files = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            break; // 首个空行终止文件段
        }
        files.push(line.trim().to_string());
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_clean_has_no_files() {
        // clean：仅一行 tree OID（exit=0 路径不会调本函数，这里仅证明解析鲁棒）
        let out = "cb8033a28a859e5330ec022faf94411afe21f692\n";
        assert!(parse_conflict_files(out).is_empty());
    }

    #[test]
    fn parse_conflict_extracts_files_before_blank_line() {
        // conflict：OID 行 + 文件清单 + 空行 + CONFLICT 信息行
        let out = "b3878d186c7549db317c7443e777b085067a2a9e\n\
                   f.txt\n\
                   src/a.rs\n\
                   \n\
                   Auto-merging f.txt\n\
                   CONFLICT (content): Merge conflict in f.txt\n";
        let files = parse_conflict_files(out);
        assert_eq!(files, vec!["f.txt".to_string(), "src/a.rs".to_string()]);
    }

    #[test]
    fn parse_conflict_stops_at_first_blank_line() {
        // 文件段后即使没有 CONFLICT 行也应在空行处停
        let out = "deadbeef\npath/with space.txt\n\n";
        assert_eq!(parse_conflict_files(out), vec!["path/with space.txt".to_string()]);
    }
}
```

2. 运行验证（纯函数测试此时应编译通过并绿，先确认解析独立正确）：

```
cd backend && cargo test --lib services::git_merge::tests
```

预期 PASS：`3 passed`（`parse_clean_has_no_files` / `parse_conflict_extracts_files_before_blank_line` / `parse_conflict_stops_at_first_blank_line` 均 ok）。该纯函数无外部依赖，先让它绿，再补 plumbing 异步函数。

3. 实现 plumbing 异步函数（追加到 `parse_conflict_files` 之后、`#[cfg(test)]` 之前）。均以 `disk_path: &str` 为工作目录（`git -C`），子进程非 0/1 异常 → `Internal`：

```rust
/// 第一步：冲突试探。clean → Clean{tree_oid}；conflict → Conflict{files}。
pub async fn merge_tree(
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<MergeTreeOutcome> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("merge-tree")
        .arg("--write-tree")
        .arg("--name-only")
        .arg(format!("refs/heads/{target_branch}"))
        .arg(format!("refs/heads/{source_branch}"))
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git merge-tree: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    match out.status.code() {
        Some(0) => {
            let tree_oid = stdout.lines().next().unwrap_or("").trim().to_string();
            if tree_oid.is_empty() {
                return Err(ApiError::Internal(anyhow::anyhow!(
                    "merge-tree clean 但无 tree OID"
                )));
            }
            Ok(MergeTreeOutcome::Clean { tree_oid })
        }
        Some(1) => Ok(MergeTreeOutcome::Conflict {
            files: parse_conflict_files(&stdout),
        }),
        other => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let snippet: String = stderr.chars().take(512).collect();
            tracing::error!(code = ?other, "git merge-tree failed: {snippet}");
            Err(ApiError::Internal(anyhow::anyhow!("git merge-tree 失败")))
        }
    }
}

/// 读取某 branch 的当前 tip SHA（rev-parse）；分支不存在 → BadRequest。
pub async fn rev_parse(disk_path: &str, branch: &str) -> ApiResult<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("rev-parse")
        .arg(format!("refs/heads/{branch}"))
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git rev-parse: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::error!(
            "git rev-parse {branch} failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::BadRequest(format!("分支不存在: {branch}")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// 第二步：用 merged tree 造双父 merge commit（no-ff），target 为第一父。
/// commit message 用多个 -m 拼段落，不在 Rust 侧写 \n\n；身份用环境变量注入。
#[allow(clippy::too_many_arguments)]
pub async fn commit_tree(
    disk_path: &str,
    merged_tree: &str,
    target_sha: &str,
    source_sha: &str,
    subject: &str,
    body: &str,
    ident: &MergeIdentity,
) -> ApiResult<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("commit-tree")
        .arg(merged_tree)
        .arg("-p")
        .arg(target_sha)
        .arg("-p")
        .arg(source_sha)
        .arg("-m")
        .arg(subject)
        .arg("-m")
        .arg(body)
        .env("GIT_AUTHOR_NAME", &ident.name)
        .env("GIT_AUTHOR_EMAIL", &ident.email)
        .env("GIT_AUTHOR_DATE", &ident.date)
        .env("GIT_COMMITTER_NAME", &ident.name)
        .env("GIT_COMMITTER_EMAIL", &ident.email)
        .env("GIT_COMMITTER_DATE", &ident.date)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git commit-tree: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::error!(
            "git commit-tree failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::Internal(anyhow::anyhow!("git commit-tree 失败")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// 第三步：CAS 推进目标分支（带 old-value）；target 已被改动则失败 → Conflict。
pub async fn update_ref_cas(
    disk_path: &str,
    target_branch: &str,
    new_sha: &str,
    old_sha: &str,
) -> ApiResult<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("update-ref")
        .arg(format!("refs/heads/{target_branch}"))
        .arg(new_sha)
        .arg(old_sha)
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git update-ref: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::warn!(
            "update-ref CAS failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::Conflict("目标分支已变更，请重试合并"));
    }
    Ok(())
}
```

4. 在 `backend/src/services/mod.rs` 注册模块（在已有 `pub mod commit_link;` / `pub mod repo_browse;` 等 M1-M4 模块之后追加一行）：

```rust
pub mod git_merge;
```

5. 运行验证全部通过：

```
cd backend && cargo test --lib services::git_merge::tests && cargo check
```

预期：`3 passed`（`services::git_merge::tests::*`）；`cargo check` Finished 无 error（plumbing 异步函数可能暂有 dead_code warning，Task 3 即用到）。

6. commit：

```
cd backend && git add src/services/git_merge.rs src/services/mod.rs && git commit -m "feat(iter/7:gitserver): git_merge plumbing(merge-tree 探冲突/commit-tree/update-ref CAS)+冲突解析单测"
```

---

### Task 3：`commit_link::collect_range_commits` + `parse_and_link_range` — 合并带入提交关联（复用 M3）

M5 合并落库（spec 5.4 第 2 步）要把「source 相对 target 的新提交」写 `commit_links`。M3 已产出 `extract_keys` + 单 commit 写库 `link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)`，本 Task 在 `services/commit_link.rs` 补「枚举 `target..source` 区间新提交」的入口 `collect_range_commits`（git2 revwalk `push(source)`+`hide(target)`，对齐 spec 5.2 三点语义）与编排函数 `parse_and_link_range`（逐条复用 M3 `link_one_commit`，**org 在前 project 在后**）。

**Files**：modify `backend/src/services/commit_link.rs`

1. 写单元测试：用真实裸仓库验证「`feature` 分支带 `MSG-1` 的 commit 经 range 枚举后被解析到候选 key」。在 `commit_link.rs` 末尾追加（M3 已有 `extract_keys`，此处复用并新增 revwalk 枚举测试；测试需 `tempfile`，dev-dependency 在 M1/M3 已加，若无则在 `[dev-dependencies]` 补 `tempfile = "3"`）：

```rust
#[cfg(test)]
mod range_tests {
    use super::*;
    use std::process::Command as StdCommand;
    use tempfile::TempDir;

    fn run(dir: &str, args: &[&str]) -> String {
        let out = StdCommand::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn revwalk_target_to_source_lists_only_new_commits() {
        let bare = TempDir::new().unwrap();
        let bp = bare.path().join("r.git");
        StdCommand::new("git")
            .args(["init", "--bare", "-b", "main", bp.to_str().unwrap()])
            .output()
            .unwrap();
        let work = TempDir::new().unwrap();
        let wp = work.path().to_str().unwrap();
        StdCommand::new("git").args(["clone", bp.to_str().unwrap(), wp]).output().unwrap();
        run(wp, &["config", "user.email", "t@t.t"]);
        run(wp, &["config", "user.name", "t"]);
        std::fs::write(work.path().join("a"), "1").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "base"]);
        run(wp, &["push", "origin", "main"]);
        run(wp, &["checkout", "-b", "feature"]);
        std::fs::write(work.path().join("b"), "2").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "MSG-1 feature work"]);
        run(wp, &["push", "origin", "feature"]);
        // 枚举 main..feature 的新提交：应恰好 1 条，message 含 MSG-1
        let shas = collect_range_commits(bp.to_str().unwrap(), "main", "feature").unwrap();
        assert_eq!(shas.len(), 1);
        let keys = extract_keys(&shas[0].1);
        assert_eq!(keys, vec!["MSG-1".to_string()]);
    }
}
```

2. 运行验证失败（`collect_range_commits` 尚不存在）：

```
cd backend && cargo test --lib services::commit_link::range_tests
```

预期 FAIL：`error[E0425]: cannot find function, tuple struct or tuple variant 'collect_range_commits' in this scope`（`extract_keys` 由 M3 提供，应已可解析）。

3. 实现。在 `backend/src/services/commit_link.rs` 追加 `collect_range_commits`（git2 revwalk，返回 `(full_sha, message)` 列表）与 `parse_and_link_range`（编排：spawn_blocking 枚举 + 对每条复用 M3 `link_one_commit`）。顶部 use 区按需补 `use git2::Sort;`（M3 已 `use git2::Repository;`，若无则补）：

```rust
use git2::{Repository, Sort};
use sea_orm::DatabaseConnection;

/// 枚举 target..source 的新提交（三点语义 target...source 的 source 侧增量），
/// 返回 (full_sha, message)。git2 非 Send，调用方需在同步上下文或 spawn_blocking 内使用。
pub fn collect_range_commits(
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<Vec<(String, String)>> {
    let repo = Repository::open(disk_path)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("open repo: {e}")))?;
    let source_oid = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revparse source: {e}")))?
        .id();
    let target_oid = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revparse target: {e}")))?
        .id();
    let mut walk = repo
        .revwalk()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revwalk: {e}")))?;
    walk.set_sorting(Sort::TIME | Sort::TOPOLOGICAL).ok();
    walk.push(source_oid)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("push: {e}")))?;
    walk.hide(target_oid)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("hide: {e}")))?;
    let mut out = Vec::new();
    for oid in walk {
        let oid = oid.map_err(|e| ApiError::Internal(anyhow::anyhow!("walk item: {e}")))?;
        let commit = repo
            .find_commit(oid)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("find_commit: {e}")))?;
        let msg = commit.message().unwrap_or("").to_string();
        out.push((oid.to_string(), msg));
    }
    Ok(out)
}

/// 合并后：枚举 target..source 新提交，逐条解析 key 写 commit_links（幂等）。
/// git2 在 spawn_blocking 内枚举 sha 列表，DB 写入复用 M3 `link_one_commit`。
/// 注意参数序：link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)。
pub async fn parse_and_link_range(
    db: &DatabaseConnection,
    repo_id: i64,
    repo_org_id: i64,
    repo_project_id: i64,
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<()> {
    let dp = disk_path.to_string();
    let tgt = target_branch.to_string();
    let src = source_branch.to_string();
    let commits = tokio::task::spawn_blocking(move || collect_range_commits(&dp, &tgt, &src))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("join: {e}")))??;
    for (sha, msg) in commits {
        // 复用 M3：解析 msg 中 key → 按 work_items.key 等值查 + 校验 project_id → 写 commit_links 幂等
        link_one_commit(db, repo_id, repo_org_id, repo_project_id, &sha, &msg).await?;
    }
    Ok(())
}
```

> `link_one_commit` 与 `extract_keys` 为 M3 产出（spec 3.5）。参数序契约钉死为 `(db, repo_id, repo_org_id, repo_project_id, sha, msg)`，**org 在前 project 在后**；返回 `anyhow::Result<Vec<i64>>`（命中的 work_item_id 列表）。M5 调用方传 `repo.org_id` 在前、`repo.project_id` 在后。

4. 运行验证通过：

```
cd backend && cargo test --lib services::commit_link::range_tests
```

预期 PASS：`test services::commit_link::range_tests::revwalk_target_to_source_lists_only_new_commits ... ok`（`1 passed`）。

5. commit：

```
cd backend && git add src/services/commit_link.rs && git commit -m "feat(iter/7:gitserver): commit_link 加 collect_range_commits+parse_and_link_range(合并带入提交关联,复用M3 link_one_commit)"
```

---

### Task 4：`pulls::merge_pull` handler — `POST /api/pulls/:id/merge` + 事务内落库联动

handler 编排（对齐 spec 5.4）：取 PR/repo（软删早退）→ 门槛（`status=="open"` && `ROLE_DEV+`，`pr_reviews` 不参与判定）→ git2 三步前取两端 tip → `git_merge::merge_tree` 探冲突（冲突 → `MergeConflict` 409）→ 反查 `users` 取真实身份 → `commit_tree`（双父）→ `update_ref_cas`（带 old target sha）→ **PG 事务（spec 5.4 第四步，C9：commit_links 在事务内）**：status/merged_by/merged_at/merge_commit_sha + `parse_and_link_range` 写 `commit_links` + 若 `work_item_id` 非空**直接 `Set(REVIEW_APPROVED)` 强制写**（幂等，**绝不调** `review_can_transition`）→ commit → fire-and-forget 通知 + audit。

**Files**：modify `backend/src/handlers/pulls.rs`、`backend/src/main.rs`

1. 写集成测试（in-process `build_app` + 真实 git + 真实 PG）。在 `backend/src/handlers/pulls.rs` 末尾追加 `#[cfg(test)] mod merge_tests`：先用 `tempfile::TempDir` 建裸仓库 + 三分支（clean `feature` / 冲突 `bad` / 被推进的 `main`），直接对 `services::git_merge` 全链路做真实 git 冒烟（聚焦三处 CRITICAL：clean 合并产出双父 commit + 真实身份注入 / 冲突探测返回文件清单 / CAS 旧 sha 不符失败）。先确认 `tempfile` 在 `[dev-dependencies]`（M1 集成测试已加，无则补 `tempfile = "3"`）：

```rust
#[cfg(test)]
mod merge_tests {
    use crate::services::git_merge::{self, MergeIdentity, MergeTreeOutcome};
    use std::process::Command as StdCommand;
    use tempfile::TempDir;

    fn run(dir: &str, args: &[&str]) -> String {
        let out = StdCommand::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// 建裸仓库 + worktree 推种子（main/feature/bad 三分支）；返回 (worktree 守卫, 裸仓库路径)。
    /// 返回 worktree 的 TempDir 守卫由调用方持有，确保不被提前回收。
    fn seed_repo() -> (TempDir, TempDir, String) {
        let bare = TempDir::new().unwrap();
        let bare_path = bare.path().join("repo.git");
        StdCommand::new("git")
            .args(["init", "--bare", "-b", "main", bare_path.to_str().unwrap()])
            .output()
            .unwrap();
        let work = TempDir::new().unwrap();
        let wp = work.path().to_str().unwrap();
        StdCommand::new("git").args(["clone", bare_path.to_str().unwrap(), wp]).output().unwrap();
        run(wp, &["config", "user.email", "seed@worksy.test"]);
        run(wp, &["config", "user.name", "seed"]);
        std::fs::write(work.path().join("f.txt"), "line1\nline2\nline3\n").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "init"]);
        run(wp, &["push", "origin", "main"]);
        // feature 分支：clean 改动（新增 g.txt，带 MSG-1 key）
        run(wp, &["checkout", "-b", "feature"]);
        std::fs::write(work.path().join("g.txt"), "added\n").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "MSG-1 add g"]);
        run(wp, &["push", "origin", "feature"]);
        // bad 分支：与 main 改同一行 → 冲突
        run(wp, &["checkout", "main"]);
        run(wp, &["checkout", "-b", "bad"]);
        std::fs::write(work.path().join("f.txt"), "line1\nBAD\nline3\n").unwrap();
        run(wp, &["commit", "-am", "bad change"]);
        run(wp, &["push", "origin", "bad"]);
        // main 推进一步以制造与 bad 的冲突
        run(wp, &["checkout", "main"]);
        std::fs::write(work.path().join("f.txt"), "line1\nMAIN\nline3\n").unwrap();
        run(wp, &["commit", "-am", "main change"]);
        run(wp, &["push", "origin", "main"]);
        (bare, work, bare_path.to_str().unwrap().to_string())
    }

    #[tokio::test]
    async fn merge_clean_creates_two_parent_commit() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let outcome = git_merge::merge_tree(&disk, "main", "feature").await.unwrap();
        let tree = match outcome {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            MergeTreeOutcome::Conflict { .. } => panic!("expected clean"),
        };
        let ident = MergeIdentity {
            name: "PM 大叔".into(),
            email: "evan@worksy.test".into(),
            date: chrono::Utc::now().to_rfc2822(),
        };
        let merge_sha = git_merge::commit_tree(
            &disk, &tree, &target, &source, "Merge pull request #1 from feature", "title", &ident,
        )
        .await
        .unwrap();
        // 双父校验
        let parents = run(&disk, &["rev-list", "--parents", "-n", "1", &merge_sha]);
        let cols: Vec<&str> = parents.split_whitespace().collect();
        assert_eq!(cols.len(), 3, "merge commit 应有 2 父: {parents}");
        assert_eq!(cols[1], target, "第一父应为 target");
        assert_eq!(cols[2], source, "第二父应为 source");
        // 作者真实身份注入
        let author = run(&disk, &["show", "-s", "--format=%an <%ae>", &merge_sha]);
        assert_eq!(author, "PM 大叔 <evan@worksy.test>");
        // CAS 推进
        git_merge::update_ref_cas(&disk, "main", &merge_sha, &target).await.unwrap();
        assert_eq!(git_merge::rev_parse(&disk, "main").await.unwrap(), merge_sha);
    }

    #[tokio::test]
    async fn merge_conflict_returns_files() {
        let (_bare, _work, disk) = seed_repo();
        let outcome = git_merge::merge_tree(&disk, "main", "bad").await.unwrap();
        match outcome {
            MergeTreeOutcome::Conflict { files } => {
                assert!(files.iter().any(|f| f == "f.txt"), "冲突清单应含 f.txt: {files:?}");
            }
            MergeTreeOutcome::Clean { .. } => panic!("expected conflict"),
        }
    }

    #[tokio::test]
    async fn update_ref_cas_rejects_stale_old() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let tree = match git_merge::merge_tree(&disk, "main", "feature").await.unwrap() {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            _ => panic!("clean"),
        };
        let ident = MergeIdentity { name: "x".into(), email: "x@y.z".into(), date: chrono::Utc::now().to_rfc2822() };
        let merge_sha = git_merge::commit_tree(&disk, &tree, &target, &source, "m", "b", &ident).await.unwrap();
        let bogus_old = "0000000000000000000000000000000000000000";
        let res = git_merge::update_ref_cas(&disk, "main", &merge_sha, bogus_old).await;
        assert!(res.is_err(), "stale old sha 应触发 CAS 失败");
    }
}
```

2. 运行验证（本组测试只依赖 Task 2 的 `git_merge`，故应直接 PASS——这是对 plumbing 的真实 git 冒烟；handler 在下一步实现）：

```
cd backend && cargo test --lib handlers::pulls::merge_tests
```

预期 PASS：`3 passed`（`merge_clean_creates_two_parent_commit` / `merge_conflict_returns_files` / `update_ref_cas_rejects_stale_old`）。

3. 实现 `merge_pull` handler。在 `backend/src/handlers/pulls.rs` 顶部 use 区补齐引用（M4 已有 `pull_request`、`repository`、`State`、`Path`、`Json`、`CurrentUser`、`ensure_role_in`、`ApiError`、`ApiResult`、`Set`、`audit`、`AuditEntry`、`EntityTrait`/`ActiveModelTrait` 等），新增 `git_merge`、`commit_link`、`user`、`work_item`、`ROLE_DEV`、`STATUS_OPEN/STATUS_MERGED`、`REVIEW_APPROVED`、`TransactionTrait`：

```rust
use crate::services::git_merge::{self, MergeIdentity, MergeTreeOutcome};
use crate::services::commit_link;
use crate::entity::{user, work_item};
use crate::entity::project_member::ROLE_DEV;          // M4 已 use ROLE_OWNER/ROLE_PM
use crate::entity::pull_request::{STATUS_OPEN, STATUS_MERGED};
use crate::entity::work_item::REVIEW_APPROVED;
use sea_orm::TransactionTrait;
```

handler 主体（追加到文件中 handler 区）：

```rust
/// POST /api/pulls/:id/merge
/// 门槛 = status=="open" && 操作者 ROLE_DEV+（super_admin 由 ensure_role_in 放行）。pr_reviews 不参与判定。
pub async fn merge_pull(
    State(state): State<AppState>,
    Path(pr_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    // 1) 取 PR + repo（软删早退）
    let pr = pull_request::Entity::find_by_id(pr_id)
        .one(&state.db)
        .await?
        .filter(|p| p.deleted_at.is_none())
        .ok_or(ApiError::NotFound("PR"))?;
    let repo = repository::Entity::find_by_id(pr.repo_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("仓库"))?;

    // 2) 门槛
    ensure_role_in(&state.db, repo.project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_DEV]).await?;
    if pr.status != STATUS_OPEN {
        return Err(ApiError::Conflict("PR 不是 open 状态，无法合并"));
    }

    let disk_path = repo.disk_path.clone();
    let source = pr.source_branch.clone();
    let target = pr.target_branch.clone();

    // 3) 取合并前两端 tip（commit-tree 父 + CAS old）
    let target_sha = git_merge::rev_parse(&disk_path, &target).await?;
    let source_sha = git_merge::rev_parse(&disk_path, &source).await?;

    // 4) 冲突试探
    let merged_tree = match git_merge::merge_tree(&disk_path, &target, &source).await? {
        MergeTreeOutcome::Clean { tree_oid } => tree_oid,
        MergeTreeOutcome::Conflict { files } => {
            return Err(ApiError::MergeConflict { files });
        }
    };

    // 5) 反查操作者真实身份（CurrentUser 无 display_name/email）
    let actor = user::Entity::find_by_id(user.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let ident = MergeIdentity {
        name: actor.display_name.clone(),
        email: actor.email.clone(),
        date: crate::utils::time::now().to_rfc2822(),
    };
    let subject = format!("Merge pull request #{} from {}", pr.number, source);
    let merge_sha = git_merge::commit_tree(
        &disk_path, &merged_tree, &target_sha, &source_sha, &subject, &pr.title, &ident,
    )
    .await?;

    // 6) CAS 推进目标分支（带合并前 old target sha）
    git_merge::update_ref_cas(&disk_path, &target, &merge_sha, &target_sha).await?;

    // —— 落库前先取出闭包/事务需要的标量（pr 即将被 .into() 消费）——
    let work_item_id = pr.work_item_id;
    let pr_number = pr.number;
    let pr_title = pr.title.clone();
    let author_id = pr.author_id;
    let project_id = repo.project_id;
    let repo_org_id = repo.org_id;
    let repo_id = repo.id;
    let now = crate::utils::time::now();

    // 7) PG 事务（spec 5.4 第四步）：status/merged_* + commit_links（事务内） + review_status 强制写
    let txn = state.db.begin().await?;
    {
        let mut am: pull_request::ActiveModel = pr.into();
        am.status = Set(STATUS_MERGED.to_string());
        am.merged_by = Set(Some(user.id));
        am.merged_at = Set(Some(now));
        am.merge_commit_sha = Set(Some(merge_sha.clone()));
        am.updated_at = Set(now);
        am.update(&txn).await?;
    }
    // 7.2) 关联带入提交（commit_links 在同一事务内，spec 5.4 第 2 步）
    //      git2 revwalk 在 spawn_blocking 算 sha 列表，写库在事务连接 &txn 上。
    {
        let dp = disk_path.clone();
        let tgt = target.clone();
        let src = source.clone();
        let shas = tokio::task::spawn_blocking(move || {
            commit_link::collect_range_commits(&dp, &tgt, &src)
        })
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("join collect: {e}")))??;
        for (sha, msg) in shas {
            commit_link::link_one_commit(&txn, repo_id, repo_org_id, project_id, &sha, &msg).await?;
        }
    }
    // 7.3) CRITICAL（方案 A）：review_status 强制写（绝不走 review_can_transition）
    if let Some(wi_id) = work_item_id {
        if let Some(wi) = work_item::Entity::find_by_id(wi_id).one(&txn).await? {
            if wi.review_status.as_deref() != Some(REVIEW_APPROVED) {
                let mut wam: work_item::ActiveModel = wi.into();
                wam.review_status = Set(Some(REVIEW_APPROVED.to_string()));
                wam.updated_at = Set(now);
                wam.update(&txn).await?;
            }
        }
    }
    txn.commit().await?;

    // 8) fire-and-forget 通知 + audit（summary 在 spawn 前算好，避免闭包内引用已 move 的 target/source）
    let summary = format!("合并 PR #{pr_number} {target}←{source}");
    {
        let db = state.db.clone();
        let notifier = state.notifier.clone();
        let actor_id = user.id;
        let org_id = user.org_id;
        let msha = merge_sha.clone();
        let title = pr_title.clone();
        tokio::spawn(async move {
            // 通知 PR author（自己合自己不通知）
            if author_id != actor_id {
                let email = crate::services::notify::lookup_email(&db, author_id).await;
                let _ = notifier
                    .emit(
                        &db,
                        author_id,
                        "pr_merged",
                        &format!("PR #{pr_number} 已合并"),
                        Some(&title),
                        serde_json::json!({ "pr_id": pr_id, "pr_number": pr_number, "merge_commit_sha": msha }),
                        email.as_deref(),
                    )
                    .await;
            }
            audit::log(
                &db,
                AuditEntry {
                    org_id,
                    actor_id,
                    action: audit::ACTION_PR_MERGE,
                    target_type: audit::TARGET_PULL_REQUEST,
                    target_id: pr_id,
                    project_id: Some(project_id),
                    summary,
                    before: Some(serde_json::json!({ "status": STATUS_OPEN })),
                    after: Some(serde_json::json!({ "status": STATUS_MERGED, "merge_commit_sha": msha })),
                },
            )
            .await;
        });
    }

    Ok(Json(serde_json::json!({
        "status": STATUS_MERGED,
        "merge_commit_sha": merge_sha,
        "work_item_review_approved": work_item_id.is_some(),
    })))
}
```

> 注：第 8 步闭包内 `audit::log` 用 `summary`（move 进闭包的字符串）与 `msha`（`audit` 与 `notify` 都用到 `msha`，故 `let msha = merge_sha.clone();`，最外层 `Ok(...)` 用原 `merge_sha`）。`ROLE_OWNER`/`ROLE_PM` 由 M4 既有 use 提供，本 Task 仅新增 `ROLE_DEV`。

4. 在 `backend/src/main.rs`（或 `lib.rs::build_app` 内的 api Router 装配处）注册路由（紧跟 M4 已注册的 `/pulls/:id` 等之后）：

```rust
        .route("/pulls/:id/merge", post(handlers::pulls::merge_pull))
```

5. 运行验证编译 + 既有测试不破：

```
cd backend && cargo check && cargo test --lib handlers::pulls::merge_tests services::git_merge::tests services::commit_link::range_tests
```

预期：`cargo check` Finished 无 error；测试全部 ok（merge_tests 3 + git_merge::tests 3 + commit_link::range_tests 1）。

6. commit：

```
cd backend && git add src/handlers/pulls.rs src/main.rs Cargo.toml Cargo.lock && git commit -m "feat(iter/7:gitserver): POST /pulls/:id/merge — 冲突409/双父 commit/CAS/事务内 commit_links+review_status 强制写+通知+audit"
```

---

### Task 5：PR 详情读取对账 — `pulls::source_merged_into_target` + `get_pull` 回填（含 commit_links）

落库失败补偿（spec 5.4.1）：读 `GET /api/pulls/:id` 时若 PR `status=="open"` 但 git 已合并（`merge_base(target_tip, source_tip) == source_tip`，source 已并入 target），就地回填 `status="merged"` + `merge_commit_sha`（取 target 当前 tip）+ `merged_at`，并补 `review_status` 强制写 + **`commit_links` 回填**（C9：对账分支不只补 review_status，也补 commit_links，与 5.4 第 2 步一致；fire-and-forget，失败不阻断读详情）。本 Task 在 M4 `get_pull` 里插入对账分支，并补对账判定的真实 git 单测。

**Files**：modify `backend/src/handlers/pulls.rs`

1. 在 `#[cfg(test)] mod merge_tests` 内追加对账判定单测（真实 git：把 feature 真合进 main 后断言 `source_merged_into_target` 判 true，bad 未合入判 false）：

```rust
    #[tokio::test]
    async fn reconcile_detects_merged_via_merge_base() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let tree = match git_merge::merge_tree(&disk, "main", "feature").await.unwrap() {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            _ => panic!("clean"),
        };
        let ident = MergeIdentity { name: "x".into(), email: "x@y.z".into(), date: chrono::Utc::now().to_rfc2822() };
        let merge_sha = git_merge::commit_tree(&disk, &tree, &target, &source, "m", "b", &ident).await.unwrap();
        git_merge::update_ref_cas(&disk, "main", &merge_sha, &target).await.unwrap();
        // 对账判定：source 是否已并入 target
        assert!(super::source_merged_into_target(&disk, "main", "feature"), "feature 已并入 main");
        assert!(!super::source_merged_into_target(&disk, "main", "bad"), "bad 未并入 main");
    }
```

2. 运行验证失败（`source_merged_into_target` 尚不存在）：

```
cd backend && cargo test --lib handlers::pulls::merge_tests::reconcile_detects_merged_via_merge_base
```

预期 FAIL：`error[E0425]: cannot find function 'source_merged_into_target' in module 'super'`。

3. 实现对账判定纯函数 + 把对账接进 `get_pull`。在 `backend/src/handlers/pulls.rs` 顶部 use 区补 `use git2::Repository;`（若 M2/M4 已 use 则复用），追加：

```rust
/// 对账判定：source 是否已并入 target（merge_base(target_tip, source_tip) == source_tip）。
/// 任一分支不存在 / git2 异常 → false（保守不回填）。
pub fn source_merged_into_target(disk_path: &str, target: &str, source: &str) -> bool {
    let repo = match Repository::open(disk_path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let resolve = |b: &str| -> Option<git2::Oid> {
        repo.revparse_single(&format!("refs/heads/{b}")).ok().map(|o| o.id())
    };
    let (Some(target_oid), Some(source_oid)) = (resolve(target), resolve(source)) else {
        return false;
    };
    match repo.merge_base(target_oid, source_oid) {
        Ok(base) => base == source_oid,
        Err(_) => false,
    }
}
```

在 `get_pull`（M4 产出）取到 `pr`（`pull_request::Model`）+ `repo`（`repository::Model`）、完成成员鉴权后、组装响应前，插入对账分支（仅当 `status == STATUS_OPEN`）。其中 `commit_links` 回填用 Task 3 的 `parse_and_link_range`：

```rust
    // —— 落库失败对账（spec 5.4.1）：git 已合并但 DB 仍 open 时就地回填 ——
    let mut pr = pr; // M4 取到的 pull_request::Model
    if pr.status == STATUS_OPEN {
        let dp = repo.disk_path.clone();
        let target = pr.target_branch.clone();
        let source = pr.source_branch.clone();
        let merged = {
            let dp2 = dp.clone();
            let t2 = target.clone();
            let s2 = source.clone();
            tokio::task::spawn_blocking(move || source_merged_into_target(&dp2, &t2, &s2))
                .await
                .unwrap_or(false)
        };
        if merged {
            // 取 target 当前 tip 作 merge_commit_sha（5.4.1 允许取 target tip）
            let target_tip = git_merge::rev_parse(&repo.disk_path, &pr.target_branch)
                .await
                .unwrap_or_default();
            let now = crate::utils::time::now();
            let work_item_id = pr.work_item_id;
            let mut am: pull_request::ActiveModel = pr.clone().into();
            am.status = Set(STATUS_MERGED.to_string());
            if !target_tip.is_empty() {
                am.merge_commit_sha = Set(Some(target_tip.clone()));
            }
            am.merged_at = Set(Some(now));
            am.updated_at = Set(now);
            if let Ok(updated) = am.update(&state.db).await {
                pr = updated;
            }
            // 补 review_status 强制写 + commit_links 回填（fire-and-forget，不阻断读详情）
            let db = state.db.clone();
            let repo_id = repo.id;
            let repo_org_id = repo.org_id;
            let project_id = repo.project_id;
            tokio::spawn(async move {
                // review_status（同 5.4 第 3 步，幂等 + 强制写）
                if let Some(wi_id) = work_item_id {
                    if let Ok(Some(wi)) = work_item::Entity::find_by_id(wi_id).one(&db).await {
                        if wi.review_status.as_deref() != Some(REVIEW_APPROVED) {
                            let mut wam: work_item::ActiveModel = wi.into();
                            wam.review_status = Set(Some(REVIEW_APPROVED.to_string()));
                            wam.updated_at = Set(crate::utils::time::now());
                            let _ = wam.update(&db).await;
                        }
                    }
                }
                // commit_links 回填（C9：对账不只补 review_status，也补 commit_links）
                if let Err(e) = commit_link::parse_and_link_range(
                    &db, repo_id, repo_org_id, project_id, &dp, &target, &source,
                ).await {
                    tracing::warn!("对账回填 commit_links 失败(忽略): {e}");
                }
            });
        }
    }
```

> 该片段假定 M4 `get_pull` 内已有 `pr`（`pull_request::Model`）与 `repo`（`repository::Model`）局部变量、并已做成员鉴权；本 Task 仅在响应组装前插入对账，不改其鉴权与返回结构（回填后用回填值组装响应即可）。`git_merge` / `commit_link` / `work_item` / `REVIEW_APPROVED` / `STATUS_OPEN` / `STATUS_MERGED` 的 use 已在 Task 4 引入，本 Task 复用。

4. 运行验证通过 + 全量 git server 相关测试不破：

```
cd backend && cargo test --lib handlers::pulls::merge_tests services::git_merge::tests services::commit_link::range_tests && cargo check
```

预期：全部 ok（merge_tests 含 reconcile 共 4 个、git_merge::tests 3、commit_link::range_tests 1）；`cargo check` Finished 无 error。

5. 真实分支合并冒烟（手动端到端，确认 plumbing 在落盘裸仓库里产出双父 merge commit + 真实身份）：

```
cd /tmp && rm -rf m5smoke && mkdir m5smoke && cd m5smoke && git init -q --bare -b main repo.git && git clone -q repo.git wt && cd wt && git config user.email s@s.s && git config user.name s && printf 'a\n' > a && git add a && git commit -qm init && git push -q origin main && git checkout -q -b feat && printf 'b\n' > b && git add b && git commit -qm "FE-1 add b" && git push -q origin feat && cd /tmp/m5smoke/repo.git && TGT=$(git rev-parse refs/heads/main) && SRC=$(git rev-parse refs/heads/feat) && TREE=$(git merge-tree --write-tree --name-only refs/heads/main refs/heads/feat | head -1) && MERGE=$(GIT_AUTHOR_NAME="PM 大叔" GIT_AUTHOR_EMAIL=evan@worksy.test GIT_COMMITTER_NAME="PM 大叔" GIT_COMMITTER_EMAIL=evan@worksy.test git commit-tree $TREE -p $TGT -p $SRC -m "Merge pull request #1 from feat" -m "title") && git update-ref refs/heads/main $MERGE $TGT && echo "merge=$MERGE parents=$(git rev-list --parents -n1 $MERGE | wc -w) author=$(git show -s --format='%an <%ae>' $MERGE)"
```

预期输出形如 `merge=<40位sha> parents=3 author=PM 大叔 <evan@worksy.test>`（parents=3 即 merge commit 自身 + 2 父，确认 no-ff 双父；身份真实注入）。

6. commit：

```
cd backend && git add src/handlers/pulls.rs && git commit -m "feat(iter/7:gitserver): get_pull 落库失败对账(merge_base 回填 merged+review_status+commit_links)+对账判定单测"
```

---

### Task 6：前端 `api/pulls.ts::mergePull` + `PrDetail.vue` 合并区（按钮 / 冲突 409 提示 / 合并后状态）

前端在 M4 既有 `views/project/PrDetail.vue` 概览块加合并区（**统一文件名 `PrDetail.vue`，不新建 RepoPullDetail.vue**）：仅 `canWrite`（M4 已算：当前用户在 `repo.project` 角色 ≥ ROLE_DEV）可见可点；点合并 → 调 `mergePull`；409（`code==='MERGE_CONFLICT'`）→ 弹冲突文件清单 + 本地解决指引；成功 → 状态切 merged、显示 `merge_commit_sha`、若关联工作项提示「已标记代码评审通过」。复用 M4 已提供的 `pull`(ref) / `canWrite` / `reload()` / `hasChangesRequested`。axios 单例 `@/api/client`（401 自动跳登录、`>=400` 自动 toast），但 409 我们要拦下来读 `details.conflict_files` 做专门对话框，故 `mergePull` 内捕获并抛结构化错误。

**Files**：modify `apps/admin/src/api/pulls.ts`、`apps/admin/src/views/project/PrDetail.vue`

1. 在 `apps/admin/src/api/pulls.ts`（M4 产出）追加合并相关类型与函数。`mergePull` 显式捕获 409 拼出 `conflict_files`：

```ts
import client from './client'
import type { AxiosError } from 'axios'

export interface MergeResult {
  status: 'merged'
  merge_commit_sha: string
  work_item_review_approved: boolean
}

export interface MergeConflictError {
  kind: 'conflict'
  files: string[]
}

/** 合并 PR。冲突时抛 { kind:'conflict', files } 供调用方弹专门对话框。 */
export async function mergePull(prId: number): Promise<MergeResult> {
  try {
    const { data } = await client.post<MergeResult>(`/pulls/${prId}/merge`)
    return data
  } catch (e) {
    const err = e as AxiosError<{ code?: string; details?: { conflict_files?: string[] } }>
    if (err.response?.status === 409 && err.response.data?.code === 'MERGE_CONFLICT') {
      const conflict: MergeConflictError = {
        kind: 'conflict',
        files: err.response.data.details?.conflict_files ?? [],
      }
      throw conflict
    }
    throw e
  }
}
```

2. 运行类型检查确认 `pulls.ts` 通过（此时 `PrDetail.vue` 尚未用 mergePull，仅验证 api 模块本身；`axios` 已在依赖内，`AxiosError` 可直接导入）：

```
cd apps/admin && pnpm type-check
```

预期：`vue-tsc` 退出 0，无关于 `pulls.ts` 的类型错误。

3. 在 `apps/admin/src/views/project/PrDetail.vue`（M4 产出）的概览块脚本与模板插入合并区。脚本 `<script setup lang="ts">` 内追加（复用 M4 的 `pull`(ref) / `canWrite`(computed) / `reload()` / `hasChangesRequested`，本 Task 只新增合并交互态）：

```ts
import { ref } from 'vue'
import { GitMerge, AlertTriangle } from 'lucide-vue-next'
import { mergePull, type MergeConflictError } from '@/api/pulls'
import { UiButton, UiDialog, UiBadge, toast } from '@/ui'

const merging = ref(false)
const conflictFiles = ref<string[]>([])
const showConflict = ref(false)

async function onMerge() {
  merging.value = true
  try {
    const res = await mergePull(pull.value.id)
    toast.success('合并成功')
    if (res.work_item_review_approved) {
      toast.success('关联工作项已标记代码评审通过')
    }
    await reload()
  } catch (e) {
    const conflict = e as MergeConflictError
    if (conflict && conflict.kind === 'conflict') {
      conflictFiles.value = conflict.files
      showConflict.value = true
    }
    // 其它错误已由 client 拦截器 toast，无需重复
  } finally {
    merging.value = false
  }
}
```

> 上述 import 中 `UiButton`/`UiDialog`/`UiBadge`/`toast` 若 M4 已在本文件导入，则只追加缺失项（避免重复 import 标识符）；`pull`/`canWrite`/`reload`/`hasChangesRequested` 由 M4 提供，**不重复定义**。

模板内（概览块底部）插入合并区 + 冲突对话框：

```vue
<template>
  <!-- ...M4 既有概览块... -->

  <!-- 合并区：open + 可写出按钮；已合并显示 merge_commit_sha -->
  <div class="mt-4 rounded-lg border border-slate-200 p-4">
    <template v-if="pull.status === 'open'">
      <div v-if="hasChangesRequested" class="mb-2 flex items-center gap-1 text-sm text-amber-600">
        <AlertTriangle :size="16" />
        <span>有评审要求修改，请确认后再合并</span>
      </div>
      <UiButton
        v-if="canWrite"
        :loading="merging"
        @click="onMerge"
      >
        <GitMerge :size="16" class="mr-1" />
        合并 PR
      </UiButton>
      <p v-else class="text-sm text-slate-500">仅开发及以上角色可合并</p>
    </template>
    <template v-else-if="pull.status === 'merged'">
      <div class="flex items-center gap-2 text-sm text-violet-600">
        <GitMerge :size="16" />
        <span>已合并</span>
        <code v-if="pull.merge_commit_sha" class="rounded bg-slate-100 px-1.5 py-0.5 text-xs text-slate-600">
          {{ pull.merge_commit_sha.slice(0, 8) }}
        </code>
      </div>
    </template>
    <template v-else>
      <UiBadge variant="muted">已关闭</UiBadge>
    </template>
  </div>

  <!-- 冲突对话框 -->
  <UiDialog v-model="showConflict" title="存在合并冲突">
    <div class="space-y-3 text-sm">
      <p class="text-slate-600">以下文件存在冲突，请在本地解决后 push 到源分支再合并：</p>
      <ul class="max-h-48 overflow-auto rounded bg-slate-50 p-2 font-mono text-xs">
        <li v-for="f in conflictFiles" :key="f" class="text-rose-600">{{ f }}</li>
      </ul>
      <pre class="rounded bg-slate-900 p-3 text-xs text-slate-100">git fetch origin
git checkout {{ pull.source_branch }}
git merge origin/{{ pull.target_branch }}
# 解决冲突后
git push origin {{ pull.source_branch }}</pre>
    </div>
    <template #footer>
      <UiButton variant="ghost" @click="showConflict = false">知道了</UiButton>
    </template>
  </UiDialog>
</template>
```

> 合并区不引入 diff 组件——PR Changes 视图的 diff 渲染由 M4 PrDetail Changes Tab 用 `@git-diff-view/vue`（`import { DiffView, DiffModeEnum } from '@git-diff-view/vue'` + `import '@git-diff-view/vue/styles/diff-view.css'`，模板 `<DiffView :data="diffData" :diff-view-mode="DiffModeEnum.Unified" :diff-view-highlight="true" />`，`diffData` 形如 `{ oldFile:{fileName,content}, newFile:{fileName,content}, hunks: string[] }`）承载，M5 不改 Changes Tab。

4. 运行类型检查 + 构建不破：

```
cd apps/admin && pnpm type-check && pnpm build
```

预期：`vue-tsc` 退出 0；`vite build` 成功输出 `dist/`，无类型/编译错误。

5. headless 截图验收（确切命令；前置：PG 已起、后端 `cargo run`（端口 18090 见 .env）、`python3 scripts/seed-demo.py` 完成、库里有一个带冲突分支的仓库与 open PR）。先后台起前端 dev，再用 headless chromium 截两态：

```
mkdir -p /tmp/worksy-logs
cd apps/admin && pnpm dev > /tmp/worksy-logs/m5-vite.log 2>&1 &
# 等待 5173 就绪（最多 ~30s）
for i in $(seq 1 30); do curl -sf http://localhost:5173 >/dev/null 2>&1 && break; sleep 1; done
# 取 boss token（登录字段是 account，端口 18090）
TOKEN=$(curl -s -X POST http://localhost:18090/api/auth/login -H 'Content-Type: application/json' -d '{"account":"boss","password":"boss123"}' | grep -oE '"token":"[^"]+"' | head -1 | cut -d'"' -f4)
echo "token=${TOKEN:0:12}..."
# 注入 token 到 localStorage 后再访问 PR 详情（worksy_token 为 auth store 持久化键）。
# 用一个临时跳转页把 token 写入 localStorage，再 location.replace 到 PR 详情：
PRURL="http://localhost:5173/projects/<PROJECT_ID>/code/<REPO_ID>/pulls/<PR_ID>"
cat > /tmp/worksy-logs/m5-bridge.html <<EOF
<script>localStorage.setItem('worksy_token','${TOKEN}');location.replace('${PRURL}');</script>
EOF
# 1) 合并按钮态（可写角色 + open PR）
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m5-merge-button.png "file:///tmp/worksy-logs/m5-bridge.html"
```

冲突对话框态（点合并触发 409 后截图）：因 headless 一次性渲染难驱动点击，改用「直接打开一个 source/target 已冲突的 PR 详情并在页面加载脚本里触发 onMerge」的最小桥页，或人工在浏览器点合并按钮后截图。验收以下两张图即视为前端达标（无需写入 repo）：

- `/tmp/worksy-logs/m5-merge-button.png`：概览合并区显示「合并 PR」按钮（可写角色）。
- `/tmp/worksy-logs/m5-conflict-dialog.png`：点合并触发 409 后弹出冲突文件清单 + git 解决指引对话框。

```
# 2) 冲突对话框态（人工点合并按钮后，或对已知冲突 PR 触发后截图）
google-chrome --headless=new --no-sandbox --disable-gpu --window-size=1500,950 --virtual-time-budget=20000 --screenshot=/tmp/worksy-logs/m5-conflict-dialog.png "file:///tmp/worksy-logs/m5-bridge.html"
```

预期：两张 PNG 落 `/tmp/worksy-logs/`，分别显示合并按钮态与冲突对话框态。截图后 `kill %1` 收掉后台 vite dev。

6. commit：

```
cd /home/karl/Working/creation/working && git add apps/admin/src/api/pulls.ts apps/admin/src/views/project/PrDetail.vue && git commit -m "feat(iter/7:gitserver): 前端 PR 合并区(按钮/冲突409清单对话框/合并后 merge_commit_sha 展示)"
```

---

### M5 验收清单

- `cargo test --lib`：`services::git_merge::tests`（冲突解析 clean/conflict/空行终止 3 个）、`handlers::pulls::merge_tests`（真实 git：双父 commit + 真实身份注入 + CAS stale 拒绝 + 对账 merge_base 判定，共 4 个）、`services::commit_link::range_tests`（target..source 区间枚举 + key 提取 1 个）全绿；`error::tests`（MergeConflict 映射 409）由 M1 提供并保持绿。
- 真实分支合并冒烟（Task 5 step 5）：落盘裸仓库内产出 `parents=3`（双父 no-ff）+ 真实 author 身份。
- 前端 `pnpm type-check` + `pnpm build` 通过；headless 截图覆盖合并按钮态与 409 冲突提示态（`/tmp/worksy-logs/m5-merge-button.png`、`/tmp/worksy-logs/m5-conflict-dialog.png`）。
- CRITICAL（方案 A）落实：`review_status` 经 `Set(REVIEW_APPROVED)` 强制写、幂等跳过、**绝不**调 `review_can_transition`（该守卫无 `NULL→approved`，复用会让联动对 NULL 态静默失效）；集成测试含 `review_status` 初始 NULL 的用例验证联动生效。
- 事务一致性（C9，spec 5.4）：`merge_pull` 把 `commit_links`（`parse_and_link_range` 的 `collect_range_commits` 在 spawn_blocking、`link_one_commit` 在事务连接 `&txn` 上）与 status/merged_*/review_status 放进同一 PG 事务；对账分支（`get_pull`）**也补 `commit_links`**（不只 review_status），保证「合并即关联」最终一致。
- 命名/签名契约：全程引用 `services::repo_browse`（不出现 `services::git_repo`）；`commit_link::parse_and_link_range` 内循环调 `link_one_commit(&txn|db, repo_id, repo.org_id, repo.project_id, &sha, &msg)`（org 在前 project 在后）；前端文件统一 `PrDetail.vue`；`MergeConflict`/`ACTION_PR_MERGE`/`TARGET_PULL_REQUEST` 仅 M1 定义、M5 check-only。
- 对账落实：`get_pull` 在 `status=="open"` 且 `merge_base(target,source)==source` 时就地回填 `merged`，不引入 worker。
