# Worksy 内置 Git Server 设计（#3 · 地基层+协作层）

- **日期**：2026-06-02
- **状态**：设计已确认，待出实施计划
- **范围（一句话）**：在 Worksy 单进程内自建一套 GitLab 式的内置 git server，开发者直接对 Worksy 做 `git clone/fetch/push`、在网页里浏览代码、提 PR、行内评审、合并分支，代码活动与需求/任务在同一项目空间内闭环。
- **设计依据**：本次 brainstorming 已确认的结论 —— 内置 git server，自建 GitLab 式托管；选定**方案 A = 系统 git CLI + Axum smart HTTP**（写/传输/合并调系统 git 子进程，只读浏览/diff 用 git2 进程内直读）；**本期只做地基层 + 协作层，自动化层（业务状态机推进、驾驶舱聚合、受保护分支、CI/Webhook）明确不做**。
- **关联文档**：项目路线图 #3；本 spec 是定稿设计，落档后据此另出 M1–M5 实施计划。

---

## 一、概述 / 目标 / 范围 / 架构总览

### 1.1 概述

Worksy 在现有「项目 → 迭代 → 需求/任务/Bug → 文档 → 通知/驾驶舱」一站式协作工作台之上，内置一套自建 GitLab 式的 git server。代码托管与项目管理共用同一套用户、项目、成员与权限体系，无需在 GitLab/Gitea 上再维护一份组织结构。

定位与价值：

- **一体化**：仓库归属到 `projects`，PR 可关联 `work_items`，commit message 里的工作项 key 自动建立 `commit_links`，PR 合并联动 `work_items.review_status`。
- **零外部常驻中间件**：延续「单 Rust 进程 + 单 PostgreSQL」部署哲学。git 传输/合并能力来自**部署机已安装的系统 git CLI 二进制**——调用即退（短生命周期子进程），不是需要长期运行、单独运维的服务，因此不破坏「零中间件」承诺。
- **轻量自洽**：仓库以**裸仓库**形式落盘，元数据进 PostgreSQL，复用既有 `ApiError`、`NotifyDispatcher`、`auth::project_role`、`auth::password`、`services::audit` 等基础设施。

> 本期采用**方案 A：系统 git CLI + Axum smart HTTP**。该路线已在业界验证（Gitea 用 Go 调系统 git，GitLab 用 gitaly 包系统 git），且本机 git 2.43.0 已实测可行（见 1.6、第三章）。纯 Rust 原生 server 端实现（gitoxide/gix）对 receive-pack 的成熟度不足，本期不采用。

### 1.2 目标

1. 让 Worksy 成为团队的 git 远端：支持标准 `git clone/fetch/push`（git smart HTTP v1，stateless-rpc）。
2. 认证用 **git basic auth + 个人访问令牌（PAT）**，复用 `auth::password` hash 工具校验 `git_access_tokens.token_hash`；不在 git 传输层引入 SSH。
3. 权限与项目体系打通：读（clone/fetch）= 仓库所属 project **任意成员**；写（push）/ 合并 = 该 project 的 `ROLE_DEV` 及以上（`super_admin` 自动放行）。
4. 网页端在项目空间新增「代码」Tab：仓库列表、文件树浏览、文件查看（语法高亮）、commit 列表/详情（diff）、分支切换。
5. 提供完整 PR 协作流：创建 PR、查看 commits/累积 diff、行内评论与整体审批、merge commit 合并（含合并前冲突探测）。
6. 建立代码与工作项的关联：push/合并后解析 commit message，正则提取工作项 key 写入 `commit_links`；PR 合并后把关联工作项的 `review_status` 推进到 `approved`。

### 1.3 本期做（地基层）

- git 裸仓库存储：`storage/repos/{project_key}/{repo_slug}.git`。
- git smart HTTP 传输（clone/fetch/push）+ PAT basic auth + 读写权限门。
- `repositories` CRUD；`git_access_tokens` 的签发/列举/吊销。
- 代码浏览只读 API（branches/commits/commit 详情含 diff/tree/blob）+ 前端「代码」Tab。
- push 后处理：解析 commit message → 写 `commit_links` → 工作项详情展示关联提交（`GET /api/work-items/:id/commits` 反向查询）。

### 1.4 本期做（协作层）

- PR 全流程：`pull_requests` CRUD、PR 内 commits/累积 diff、`pr_comments`（行内评论 + 概览评论）、`pr_reviews`（approved/changes_requested/commented 审批）。
- 合并：合并前冲突探测，无冲突走 merge commit（no-ff）；合并后 `status=merged`、记 `merge_commit_sha`、解析带入提交关联工作项、联动关联工作项 `review_status=approved`、fire-and-forget 通知 + 审计。

### 1.5 本期不做（自动化层，明确排除）

- PR merged 后自动推进所关联工作项的**业务状态机**（如 `doing → done`）——本期仅推进 `review_status`，不动 `status`。
- 提交活动流 / 代码贡献度量进**老板驾驶舱**聚合。
- 受保护分支强制策略（本期直接 push 与 PR 并存，不阻断对 `default_branch` 的直接 push）。
- 在线解决冲突（冲突时返回 409 + 冲突文件清单，提示本地解决后 push）；合并策略仅 merge commit，不做 squash/rebase。
- SSH 传输、Git LFS、多人实时协同编辑、Webhook/CI 触发、required reviewers 硬门槛。

### 1.6 整体架构总览

延续现有部署形态：**Axum 单进程**同时承载三类入口，生产单端口部署。挂载方式对齐 `main.rs` 既有写法（`Router::new().nest("/api", api)`，并以 `ServeDir + ServeFile` 作 SPA fallback）：

```
                ┌──────────────────────── Axum 单进程 ────────────────────────┐
   git CLI ───► │  /git/{project_key}/{repo_slug}.git/...   (git smart HTTP)   │
                │     ├─ GET  .../info/refs?service=git-upload-pack|...        │
                │     ├─ POST .../git-upload-pack    (clone/fetch)             │
                │     └─ POST .../git-receive-pack   (push)                    │
   浏览器 ─────► │  /api/*   (业务 JSON API：repos / 浏览 / PR / PAT / 关联)    │
                │  /        (前端 dist 静态资源 + SPA fallback index.html)     │
                └──────────────┬───────────────────────────┬──────────────────┘
                               │                            │
                  系统 git CLI 子进程(写/传输/合并)   git2 crate(进程内只读)
                  ├─ git upload-pack --stateless-rpc        ├─ Repository::open
                  ├─ git receive-pack --stateless-rpc       ├─ revparse/revwalk
                  └─ git merge-tree/commit-tree/update-ref   └─ tree/blob/diff/branches
                               │                            │
                               ▼                            ▼
                  storage/repos/{project_key}/{repo_slug}.git  (裸仓库落盘)
                               │
                               ▼
                  PostgreSQL —— 6 张元数据表
                  repositories / git_access_tokens / pull_requests /
                  pr_reviews / pr_comments / commit_links
```

要点说明：

- **`/git/*` 无 `/api` 前缀**，作为顶层 app 的兄弟 nest 挂载，对接 git smart HTTP v1（stateless-rpc）。其 basic auth 校验 PAT，与 `/api/*` 的 JWT `CurrentUser` 提取器是**两套独立认证**：git 客户端不带 JWT，只能走 basic auth。`/git/*` 必须挂在 `fallback_service`（SPA fallback）之前，否则会被 index.html 吞掉。
- **读写职责二分**：进程内**只读**用 `git2` crate（libgit2 绑定），直读裸仓库、不 fork、零进程开销，服务于浏览 API 与 PR diff 计算；**写 / 传输 / 合并**调系统 git CLI 子进程（短生命周期，调用即退），服务于 smart HTTP 与合并。
- **传输选型已实测落定**：本机 git 2.43.0，`git upload-pack --stateless-rpc [--advertise-refs] <dir>` 与 `git receive-pack --stateless-rpc <dir>` **均实测可行**。主线方案写死「直接 spawn upload-pack/receive-pack `--stateless-rpc`」——便于在 receive-pack 完成后用 git2 直读裸仓库拿 ref 更新做 push 钩子。兼容备注：若某目标部署环境的 git 不支持该开关，回退 `git http-backend` CGI；本期不展开该回退的实现细节。

### 1.7 数据与文件落盘

- **裸仓库**：`storage/repos/{project_key}/{repo_slug}.git`。`bootstrap::ensure_upload_dir` 同款思路在启动时确保 `storage/repos` 根目录存在；单个仓库目录在 `POST /api/projects/:id/repos` 创建仓库时 `git init --bare` 落盘，绝对路径写入 `repositories.disk_path`。
- **元数据**：6 张新表，建表 SQL 以 `IF NOT EXISTS` 幂等 SQL 追加进 `bootstrap::ensure_schema` 的 `apply_migrations` migrations 数组末尾（索引同样 `CREATE INDEX IF NOT EXISTS`）。时间字段 `DateTime<FixedOffset>` 由 `utils::time::now()`（+08:00）产出，建表用 `TIMESTAMPTZ`。
- **PR 号自增**：`repositories.next_pr_number`（BIGINT 默认 1）在事务内原子 +1 取号，参照 `project.next_work_item_seq` 既有模式；`pull_requests.number` 为仓库内自增编号。
- **状态值**：全部硬编码字符串常量，不引入 DB enum。

### 1.8 模块划分（对齐 `entity/handlers/services/workers/auth` 既有约定）

| 层 | 新增文件（建议） | 职责 |
|---|---|---|
| `entity/` | `repository.rs`、`git_access_token.rs`、`pull_request.rs`、`pr_review.rs`、`pr_comment.rs`、`commit_link.rs` | 一表一文件，`DeriveEntityModel`，对应 6 张表 |
| `handlers/` | `repos.rs`（仓库 CRUD + 浏览只读 API）、`git_http.rs`（`/git/*` smart HTTP 传输）、`pulls.rs`（PR CRUD/diff/评论/审批/合并）、`git_tokens.rs`（PAT 管理） | 薄层：解析请求 + 鉴权 + 调 services；handler 间不互相调 |
| `services/` | `git_transport.rs`（系统 git 子进程封装：smart HTTP spawn + pkt-line + 流式对接）、`git_pat.rs`（PAT basic auth 校验）、`repo_browse.rs`（git2 只读封装：branches/commits/tree/blob/diff、merge-base diff、合并 plumbing）、`commit_link.rs`（commit message 解析 + `commit_links` 写入 + review_status 联动） | 业务编排层，承载本期主要逻辑 |
| `auth/` | 沿用 `project_role`（`ensure_member` / `ensure_role_in`）；PAT 校验在 `services/git_pat.rs`，hash 比对复用 `auth::password::verify_password` | 读权限=任意成员；写/合并权限=`ROLE_DEV` 及以上；`super_admin` 自动放行 |
| `services/audit.rs` | 新增 `ACTION_PR_CREATE` / `ACTION_PR_MERGE` / `ACTION_PR_CLOSE`（按现有 `"work_item.review.approve"` 等命名风格，取 `"pr.create"` / `"pr.merge"` / `"pr.close"`） | PR 生命周期审计 |
| `error.rs` | 新增 `MergeConflict { files: Vec<String> }` 变体 | 409 携带冲突文件清单（见 6.1.2） |
| `bootstrap.rs` | `apply_migrations` 数组末尾追加 6 段 `CREATE TABLE IF NOT EXISTS`（幂等）；`ensure_upload_dir` 旁确保 `storage/repos` 根目录 | 启动建表 + 建目录 |
| `workers/` | 不强制新增常驻 worker | push 后处理走 handler 内 `tokio::spawn` fire-and-forget（解析 commit→写 `commit_links`→通知），与 `NotifyDispatcher` 同款「DB 失败不影响业务主路径」语义 |

> **术语统一**：全文用 `username` 指 `users` 表与 `CurrentUser` 上的登录名字段。`account` 仅是登录请求入参（校验时按 `username` OR `email` 命中），不在本 spec 的数据/字段层出现。git basic auth 的用户名段仅作展示，实际鉴权只看 PAT。

---

## 二、数据模型（6 表）

本期新增 6 张表，全部遵守 Worksy 业务表约定：`org_id BIGINT NOT NULL DEFAULT 1`（多租户预留）、`created_at` / `updated_at` / `deleted_at TIMESTAMPTZ`（软删，可空）。主键统一 `BIGSERIAL`，外键统一 `BIGINT REFERENCES`，时间列统一 `TIMESTAMPTZ`（由 `utils::time::now()` 产出 +08:00）。状态值一律硬编码字符串常量，不引入 DB enum。

> 风格对齐现状：参照已有 `drawings` 表（`BIGSERIAL PRIMARY KEY` + `org_id BIGINT NOT NULL DEFAULT 1` + `... REFERENCES ...` + `TIMESTAMPTZ`），以及 `projects.next_work_item_seq BIGINT NOT NULL DEFAULT 1` 的事务取号模式。

### 2.0 表关系总览

```
projects ──1:N──> repositories ──1:N──> pull_requests ──1:N──> pr_reviews
                       │                       └────1:N──> pr_comments
                       └────1:N──> commit_links
users ──1:N──> git_access_tokens
work_items <──(可空)── pull_requests / commit_links
```

仓库内 PR 编号自增种子放在 `repositories.next_pr_number`（对齐 `projects.next_work_item_seq` 模式），不在 projects 上加列，因为 PR 号是「仓库内自增」而非「项目内自增」。

### 2.1 repositories（仓库）

代码仓库元数据；裸仓库物理路径 `disk_path` 落盘 `storage/repos/{project_key}/{repo_slug}.git`。`slug` 在项目内唯一（软删后可复用，故用部分唯一索引）。`next_pr_number` 为该仓库 PR 号种子，事务内原子 +1 取号。

```sql
CREATE TABLE IF NOT EXISTS repositories (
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
);
-- 项目内 slug 唯一（仅对未软删行约束，软删后可复用 slug）
CREATE UNIQUE INDEX IF NOT EXISTS repositories_project_slug_uq
    ON repositories(project_id, slug) WHERE deleted_at IS NULL;
-- 列仓库：按项目过滤未软删
CREATE INDEX IF NOT EXISTS repositories_project_idx
    ON repositories(project_id) WHERE deleted_at IS NULL;
```

SeaORM 实体（`entity/repository.rs`）要点：`description` 用 `column_type = "Text", nullable`；`deleted_at` 为 `Option<DateTime<FixedOffset>>`。关系：`belongs_to projects (project_id→id)`、`belongs_to users (created_by→id)`、`has_many pull_requests`、`has_many commit_links`。

支撑 API：`GET/POST /api/projects/:id/repos`、`GET/PATCH/DELETE /api/repos/:id`（PATCH 可改 name/description/default_branch；DELETE 软删置 `deleted_at`，物理裸仓库保留待运维清理）。`disk_path` 供 git2 `Repository::open` 与 smart HTTP 子进程使用。

### 2.2 git_access_tokens（个人访问令牌 PAT）

用于 git basic auth 写/读鉴权。明文仅创建时返回一次，库里只存 `token_hash`（复用 `auth::password::hash_password` 产出，校验用 `verify_password`）。明文格式定稿为 **`wsy_<prefix>_<secret>`**，其中 `token_prefix` 固定取 **12 位**（明文前 12 字符），既供 UI 列表识别，又用于鉴权时缩小候选集。

```sql
CREATE TABLE IF NOT EXISTS git_access_tokens (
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
);
CREATE INDEX IF NOT EXISTS git_access_tokens_user_idx
    ON git_access_tokens(user_id) WHERE deleted_at IS NULL;
-- 鉴权时按 prefix 快速缩小候选集（再逐个 verify_password 比对 hash）
CREATE INDEX IF NOT EXISTS git_access_tokens_prefix_idx
    ON git_access_tokens(token_prefix) WHERE deleted_at IS NULL;
```

SeaORM 实体（`entity/git_access_token.rs`）：`last_used_at` / `expires_at` / `deleted_at` 均可空；`belongs_to users (user_id→id)`。

支撑 API：`GET /api/git-tokens`（列当前用户 token，只回 prefix/name/last_used_at/expires_at，不回 hash）、`POST /api/git-tokens`（生成 `wsy_<prefix>_<secret>`→`hash_password`→存 hash + 12 位 prefix，明文一次性返回）、`DELETE /api/git-tokens/:id`（软删撤销）。

> **鉴权关键风险**：bcrypt 类 hash 含随机 salt，无法 `WHERE token_hash = ?` 等值命中，故必须先按 `token_prefix`（12 位，候选集很小）索引过滤候选行，再对候选逐条 `verify_password`。这是 `token_prefix` 字段的真实用途。

### 2.3 pull_requests（合并请求 PR）

`number` 为仓库内自增编号，取号自 `repositories.next_pr_number` 事务原子 +1。`status` 硬编码：`"open"` / `"merged"` / `"closed"`。合并相关列（`merged_by` / `merged_at` / `merge_commit_sha`）在 merge 成功时回填。`work_item_id` 可空。

```sql
CREATE TABLE IF NOT EXISTS pull_requests (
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
);
-- 仓库内 PR 号唯一（取号事务保证并发安全，唯一索引兜底）
CREATE UNIQUE INDEX IF NOT EXISTS pull_requests_repo_number_uq
    ON pull_requests(repo_id, number);
CREATE INDEX IF NOT EXISTS pull_requests_repo_status_idx
    ON pull_requests(repo_id, status) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS pull_requests_work_item_idx
    ON pull_requests(work_item_id) WHERE work_item_id IS NOT NULL;
```

SeaORM 实体（`entity/pull_request.rs`）：`description` / `merged_at` / `merge_commit_sha` / `work_item_id` / `merged_by` / `deleted_at` 均可空；`commit_sha` 类列用 `VARCHAR(64)`（容纳 SHA-1 40 hex，并为未来 SHA-256 64 hex 预留）。状态常量：

```rust
pub const STATUS_OPEN: &str = "open";
pub const STATUS_MERGED: &str = "merged";
pub const STATUS_CLOSED: &str = "closed";
```

仓库内自增 number 并发安全（对齐 `handlers/work_items.rs` 取号写法）：

```rust
let txn = state.db.begin().await?;
let repo = repository::Entity::find_by_id(repo_id).one(&txn).await?...; // 事务内取当前 repo 行
let number = repo.next_pr_number;
let mut repo_am: repository::ActiveModel = repo.into();
repo_am.next_pr_number = Set(number + 1);
repo_am.update(&txn).await?;
// 插入 pull_requests(number = number, ...)
txn.commit().await?;
```

`pull_requests_repo_number_uq` 唯一索引作兜底：并发取号若意外撞号，第二事务 commit 违反唯一约束失败回滚重试，不会重号。

允许状态迁移：`open → merged`、`open → closed`；`merged`/`closed` 为终态，本期不提供 reopen。

支撑 API：`GET/POST /api/repos/:id/pulls`、`GET/PATCH /api/pulls/:id`、`POST /api/pulls/:id/merge`；`GET /api/pulls/:id/commits` 与 `GET /api/pulls/:id/diff` 不读本表新列，由 git2 按 `source_branch`/`target_branch` 现算。

### 2.4 pr_reviews（PR 评审审批）

整体审批记录，独立于工作项的 `review_status`。`state` 硬编码：`"approved"` / `"changes_requested"` / `"commented"`。一个 reviewer 可多次留审批记录（追加流水，**不去重、不加唯一约束**），取最新一条作有效态。

```sql
CREATE TABLE IF NOT EXISTS pr_reviews (
    id           BIGSERIAL    PRIMARY KEY,
    org_id       BIGINT       NOT NULL DEFAULT 1,
    pr_id        BIGINT       NOT NULL REFERENCES pull_requests(id),
    reviewer_id  BIGINT       NOT NULL REFERENCES users(id),
    state        VARCHAR(32)  NOT NULL,
    body         TEXT,
    created_at   TIMESTAMPTZ  NOT NULL,
    updated_at   TIMESTAMPTZ  NOT NULL,
    deleted_at   TIMESTAMPTZ
);
-- 按 PR 拉评审，按时间倒序（取每人最新态）
CREATE INDEX IF NOT EXISTS pr_reviews_pr_time_idx
    ON pr_reviews(pr_id, created_at DESC);
```

SeaORM 实体（`entity/pr_review.rs`）：`body` 可空；`belongs_to pull_requests`、`belongs_to users (reviewer_id→id)`。常量 `STATE_APPROVED` / `STATE_CHANGES_REQUESTED` / `STATE_COMMENTED`。

> **索引取舍**：「取每个 reviewer 最新一条」聚合最优是 `(pr_id, reviewer_id, created_at DESC)` 前导索引。本期 PR 评审量小，`pr_reviews_pr_time_idx`（仅 `pr_id, created_at DESC`）配合小集扫描已可接受，**不强制**追加 reviewer_id 前导索引；如后续量大可选补 `(pr_id, reviewer_id, created_at DESC)`。

支撑 API：`POST /api/pulls/:id/reviews`（插一条审批记录）；评审区聚合在 `GET /api/pulls/:id` 详情里返回（取每个 reviewer 最新 state）。

### 2.5 pr_comments（PR 评论 / 行内评论）

两类评论：概览评论（`file_path` / `line_number` 为 NULL）与行内评论（`file_path` + `line_number` + 锚定 `commit_sha` 非空）。

```sql
CREATE TABLE IF NOT EXISTS pr_comments (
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
);
CREATE INDEX IF NOT EXISTS pr_comments_pr_time_idx
    ON pr_comments(pr_id, created_at) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS pr_comments_pr_file_idx
    ON pr_comments(pr_id, file_path) WHERE file_path IS NOT NULL AND deleted_at IS NULL;
```

SeaORM 实体（`entity/pr_comment.rs`）：`file_path` / `line_number`（`Option<i32>`）/ `commit_sha` 可空，`body` 非空；`belongs_to pull_requests`、`belongs_to users (author_id→id)`。

支撑 API：`GET/POST /api/pulls/:id/comments`。前端渲染 Changes diff 时，行内评论按 `(file_path, line_number)` 挂到对应 diff 行；概览评论与评审记录混排进 PR 时间线。`commit_sha` 记录评论锚定的提交，便于后续 push 新提交后区分「过时评论」（本期仅存列，不做过时 UI）。

### 2.6 commit_links（提交↔工作项关联）

push / 合并后处理解析 commit message 中 `[A-Z]{2,6}-\d+` 写入。**纯关联表，无软删**（按数据契约，仅 `created_at`，无 `updated_at` / `deleted_at`），仍保留 `org_id`。`(repo_id, commit_sha, work_item_id)` 三元唯一，保证重复 push / 重复解析幂等。

```sql
CREATE TABLE IF NOT EXISTS commit_links (
    id            BIGSERIAL    PRIMARY KEY,
    org_id        BIGINT       NOT NULL DEFAULT 1,
    repo_id       BIGINT       NOT NULL REFERENCES repositories(id),
    commit_sha    VARCHAR(64)  NOT NULL,
    work_item_id  BIGINT       NOT NULL REFERENCES work_items(id),
    created_at    TIMESTAMPTZ  NOT NULL
);
-- 幂等唯一：同一提交关同一工作项只存一条
CREATE UNIQUE INDEX IF NOT EXISTS commit_links_uq
    ON commit_links(repo_id, commit_sha, work_item_id);
-- 反向查：某工作项关联的所有提交
CREATE INDEX IF NOT EXISTS commit_links_work_item_idx
    ON commit_links(work_item_id);
-- 正向查：某提交关联的工作项
CREATE INDEX IF NOT EXISTS commit_links_repo_sha_idx
    ON commit_links(repo_id, commit_sha);
```

SeaORM 实体（`entity/commit_link.rs`）：仅 `id / org_id / repo_id / commit_sha / work_item_id / created_at`（无 updated_at/deleted_at）；`belongs_to repositories`、`belongs_to work_items`。写入用 `Entity::insert(...).on_conflict(OnConflict::columns([...]).do_nothing())` 配合唯一索引实现幂等。

支撑 API：`GET /api/work-items/:id/commits`（走 `commit_links_work_item_idx` 反查，再用 git2 按 sha 取 commit 摘要回填作者/message/时间）；正向 `commit_links_repo_sha_idx` 供 commit 详情页展示「本提交关联的工作项」。

### 2.7 字段完备性核查

| API 能力 | 依赖列 | 结论 |
|---|---|---|
| smart HTTP 仓库定位 | `repositories.disk_path` / `project_id` / `slug` | 齐 |
| 写权限判定 | `repositories.project_id` → `ensure_role_in` | 齐 |
| PAT basic auth | `git_access_tokens.token_hash/prefix/expires_at/user_id` | 齐 |
| 浏览 branches/commits/tree/blob/diff | 全部 git2 直读裸仓库（`disk_path`），不依赖新表列 | 齐 |
| PR 列表/详情/创建 | `pull_requests.*` + `number` 取号 | 齐 |
| PR commits/diff | git2 按 `source_branch`/`target_branch` 现算 | 齐 |
| PR 合并 | `merged_by/merged_at/merge_commit_sha/status` 回填 | 齐 |
| 行内评论 + 整体审批 | `pr_comments`(file_path/line_number/commit_sha) + `pr_reviews`(state) | 齐 |
| 合并联动工作项 | `pull_requests.work_item_id` → `work_items.review_status` | 齐 |
| commit↔工作项关联 + 反查 | `commit_links` 三元唯一 + 双向索引 | 齐 |

---

## 三、git 传输 + 认证 + 权限 + push 钩子

本章定义「传输面」：基于系统 git CLI 的 smart HTTP 三端点、PAT basic auth、读写权限门、push 完成后的 commit message 解析钩子。所有逻辑落在 Axum/Rust handler，**不依赖裸仓库的 shell 钩子脚本**，也**不常驻任何中间件**。

### 3.1 路由挂载与模块布局

git 传输端点不走 `/api` 前缀，作为顶层 app 的兄弟 nest：

```rust
// main.rs（在 .nest("/api", api) 之后追加）
let git = handlers::git_http::router().with_state(state.clone());
let app = Router::new()
    .nest("/api", api)
    .nest("/git", git);          // 新增 git smart HTTP 传输面
// 注意：DefaultBodyLimit 见 3.1.1；/git nest 不套 /api 那条 limit。
```

`handlers/git_http.rs` 内三条路由（`{repo_slug}` 段会捕获带 `.git` 的值，handler 内 `trim_end_matches(".git")` 还原）：

```rust
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:project_key/:repo_slug/info/refs", get(info_refs))
        .route("/:project_key/:repo_slug/git-upload-pack", post(upload_pack))
        .route("/:project_key/:repo_slug/git-receive-pack", post(receive_pack))
}
```

`disk_path` 永远取自 `repositories.disk_path` 查询结果（先用 `project_key` + `slug` 查 `repositories` 表定位记录），**绝不**用 URL 里的 `project_key`/`repo_slug` 直接拼路径，杜绝路径穿越。仓库不存在或软删 → `NotFound`（404）。

模块职责：`handlers/git_http.rs`（三端点薄 handler）、`services/git_transport.rs`（spawn git 子进程、pkt-line 封装、流式对接、gzip 解压）、`services/git_pat.rs`（basic auth 校验）、`services/commit_link.rs`（push 钩子解析）。

#### 3.1.1 body limit 纪律（传输层硬性工程纪律）

实测 `main.rs` 把 `DefaultBodyLimit::max(upload_limit)` 只 layer 在 `/api` 子路由上，`/git` nest 不继承它；但 Axum 自身对会 buffer 的提取器有默认 2MB 上限。本期约定：

- **`/git/*` 三端点（尤其两个 POST：git-upload-pack / git-receive-pack）必须 `.layer(DefaultBodyLimit::disable())`**。
- `/git` nest **不**被 `/api` 那条 `DefaultBodyLimit` 覆盖（它们是兄弟 nest），也**不套任何会 buffer 请求体的中间件**——请求体一律用 `Body::into_data_stream()` 真流式喂子进程 stdin。
- 一旦在 git 路由上误加 body 提取器/limit，大 clone 协商包 / push 包会 413。此为本期落地必须遵守的硬纪律。

### 3.2 三端点的确切实现（系统 git，方案 A）

主线方案：直接 spawn `git upload-pack` / `git receive-pack --stateless-rpc`，不用 `git http-backend` CGI（后者需伪造大量 CGI 环境变量并解析其 HTTP 头输出，远不如直接调子命令清爽）。本机 git 2.43.0 已实测 `upload-pack` 与 `receive-pack` 的 `--stateless-rpc` / `--advertise-refs` 均可行。

子进程统一用 `tokio::process::Command`，`stdin`/`stdout`/`stderr` 设 `Stdio::piped()`。stderr 失败摘要进 `ApiError::Internal`（500）。

#### (1) GET `.../info/refs?service=git-upload-pack|git-receive-pack`

引用发现（ref advertisement）：

1. 读 query `service`，仅接受 `git-upload-pack`（读权限）与 `git-receive-pack`（写权限）；其它值 → `BadRequest`。
2. 执行 basic auth + 权限门（见 3.3、3.4）。
3. spawn：`git <verb> --stateless-rpc --advertise-refs <disk_path>`（`verb` = `upload-pack` 或 `receive-pack`），无 stdin，收集 stdout。
4. **关键（已实测）**：`git upload-pack --stateless-rpc --advertise-refs <dir>` 的 stdout 直接以 `00fa...`（裸 ref + capabilities）起头，**不含** `# service=...\n` 行——该前缀必须由 HTTP 服务端补齐。
5. 响应：HTTP 200；`Content-Type: application/x-git-{service}-advertisement`；`Cache-Control: no-cache`；body = `pkt_line("# service={service}\n")` + `"0000"`（flush-pkt）+ git stdout 原样。

pkt-line 封装（4 字节十六进制长度前缀，含自身 4 字节）：

```rust
fn pkt_line(s: &str) -> Vec<u8> {
    let n = s.len() + 4;            // 含 4 字节长度头自身
    let mut out = format!("{:04x}", n).into_bytes();
    out.extend_from_slice(s.as_bytes());
    out
}
// pkt_line("# service=git-upload-pack\n") => "001e# service=git-upload-pack\n"（26 字节 + 4 = 0x1e）
// 再接 flush："0000"
```

客户端会校验响应前 5 字节匹配 `^[0-9a-f]{4}#`，故框架必须精确。

#### (2) POST `.../git-upload-pack`（clone/fetch，读权限）

1. basic auth + 读权限门。
2. 校验请求 `Content-Type: application/x-git-upload-pack-request`。
3. spawn：`git upload-pack --stateless-rpc <disk_path>`。
4. HTTP 请求 body（按 3.2.1 处理 gzip）**流式**写入子进程 stdin；子进程 stdout **流式**作为 HTTP 响应 body。
5. 响应：HTTP 200，`Content-Type: application/x-git-upload-pack-result`，`Cache-Control: no-cache`。POST 响应**不**加任何 pkt-line 前缀，git stdout 原样透传。

#### (3) POST `.../git-receive-pack`（push，写权限）

流程同 (2)，差异：

- 权限门为**写**（ROLE_DEV 及以上）。
- 请求 `Content-Type: application/x-git-receive-pack-request`；spawn `git receive-pack --stateless-rpc <disk_path>`（已实测可行）。
- 响应 `Content-Type: application/x-git-receive-pack-result`，`Cache-Control: no-cache`。
- **子进程成功退出后**触发 push 钩子（见 3.5）：用 git2 直读裸仓库拿受影响分支的新提交，fire-and-forget 异步解析。

#### 3.2.1 流式对接与 gzip 解压

- 请求体用 `axum::body::Body::into_data_stream()` 拿 `Stream<Item=Result<Bytes>>`，spawn 一个 task 边读边 `child.stdin.write_all`；响应体用 `tokio_util::io::ReaderStream::new(child.stdout)` 包成 `Body::from_stream(...)`。**禁止 `.collect()` 全量入内存**——push 大仓会 OOM。
- **gzip 解压**：git 客户端 push 可能带 `Content-Encoding: gzip`。检测到该头时，在喂子进程 stdin 前**流式解压**（推荐 `flate2` 同步解压配 `tokio::task::spawn_blocking`，或 `async-compression` 的 `GzipDecoder` 套在 body stream 上）；解压同样**流式**，不可全量 collect。无该头时原样透传。依赖见第六章。
- 可选透传 `Git-Protocol` 请求头：`cmd.env("GIT_PROTOCOL", header_value)`（支持 v2 协商，提升 fetch 性能）。

### 3.3 PAT basic auth（`services/git_pat.rs::authenticate`）

git 传输面**不用** JWT，用 **HTTP Basic Auth + PAT**：用户名段任意（仅展示），密码段填 PAT。校验在每个 git 端点 handler 开头调用（**不做全局 layer**，因为要先拿仓库上下文判定读写）：

1. 无 `Authorization` 头 → **401 + `WWW-Authenticate: Basic realm="Worksy Git"`**（少了这个头 git 不会弹凭据重试）。
2. 解析 `Basic base64(user:token)`，取冒号后的 `token`。
3. 按 token 的 `<prefix>` 段（`wsy_<prefix>_<secret>` 的 12 位 prefix）在 `git_access_tokens` 按 `token_prefix` 过滤候选行。
4. 对候选行用 `auth::password::verify_password(token, &row.token_hash)` 逐个比对。
5. 命中后校验 `expires_at`（非空且早于 `time::now()` → 失效，401）与 `deleted_at`（软删 → 401）。
6. 成功：`last_used_at = time::now()`（fire-and-forget，失败不阻断）；返回 token 归属的 `user_id` / `org_id` / `system_role`，构造等价 `CurrentUser` 供权限门使用。
7. 任何失败一律 **401**（不泄露「token 存在但无权」之类信息）。

> token 明文只在 `POST /api/git-tokens` 创建时返回一次，DB 仅存 `token_hash` + `token_prefix`。本章只消费校验。

### 3.4 读写权限门

认证拿到 `CurrentUser` 后，复用 `auth::project_role`（`super_admin` 自动放行）：

- **读（clone/fetch）** = `info/refs?service=git-upload-pack` + `POST git-upload-pack`：`ensure_member(&db, project_id, &user)`（仓库所属 project 任意成员）。
- **写（push）** = `info/refs?service=git-receive-pack` + `POST git-receive-pack`：
  ```rust
  ensure_role_in(&db, project_id, &user,
      &[ROLE_OWNER, ROLE_PM, ROLE_DEV]).await?;
  ```
  角色常量取自 `entity::project_member`；`ROLE_PO`/`ROLE_QA`/`ROLE_GUEST` 无写权限（本期约定「写=能改代码的开发档」）。

`project_id` 通过定位仓库记录时一并拿到。权限不足 → `Forbidden`（403）。**顺序：先 401（认证）后 403（授权）**——未带凭据 / 无效凭据一律 401（让 git 弹框），凭据有效但角色不够才 403。

### 3.5 push 后处理：commit message → commit_links（fire-and-forget）

`POST git-receive-pack` 子进程成功退出后触发，**异步、fire-and-forget**，DB 失败不影响 push 已成功的事实（与现有 notify 同语义）。

**取新提交**：push 完成后用 git2 直读裸仓库（`Repository::open(disk_path)`），对受影响分支做 `revwalk`（`old_sha..new_sha`；`old_sha` 全 0 表示新分支，退化为遍历该 ref 可达且其它 ref 不可达的新提交）枚举本次新增 commit。git2 已是浏览层依赖，复用之。

**解析与写库**（`services/commit_link.rs`）：

1. 对每个新 commit 取 `commit.message()`。
2. 用正则 `[A-Z]{2,6}-\d+`（`once_cell` 静态编译一次）提取所有候选 key（如 `FE-12`）。
3. **直接按完整 key 命中**：`work_items.key` 全局 UNIQUE（值即完整 key 如 `"FE-12"`），故 `work_item::Entity` 按 `Column::Key` 等值查（O(1) 命中 UNIQUE 索引）。**校验命中的 `work_item.project_id == repo.project_id`**（防跨项目 key 串台），不匹配或查不到则**静默跳过**。不做「反查 projects.key + seq 二次命中」的迂回。
4. 对每个命中的 `(repo_id, commit_sha, work_item_id)` 插入 `commit_links`：`org_id`（取仓库 org）、`repo_id`、`commit_sha`（40 位全 SHA）、`work_item_id`、`created_at = time::now()`。**幂等**：唯一约束 `(repo_id, commit_sha, work_item_id)` + `ON CONFLICT DO NOTHING` 吸收重复 push / force-push。
5. **可选通知**：对命中工作项，向其 `assignee_id`（非推送者本人，遵循「自己改自己不通知」）`NotifyDispatcher::emit(kind="commit_linked", ...)`，`payload` 带 `{ repo_id, commit_sha, work_item_id }`，fire-and-forget。

> 该解析函数与第五章合并落库（5.4 第四步）复用同一实现。反向接口 `GET /api/work-items/:id/commits` 见第四章。

### 3.6 错误映射（本章相关）

| 场景 | 处置 | HTTP |
|---|---|---|
| 无凭据 / PAT 无效 / 过期 | 裸 401 + `WWW-Authenticate: Basic realm="Worksy Git"` | 401 |
| 凭据有效但角色不足（push 非 DEV+） | 403 | 403 |
| 仓库不存在 / 软删 | `NotFound("repository")` | 404 |
| `service` 参数非法 / Content-Type 不符 | `BadRequest` | 400 |
| git 子进程非 0 退出 | `Internal`（stderr 摘要仅入 tracing） | 500 |

> `/git/*` 传输路径的错误**不套 JSON ApiError**——git 客户端期望原生 pkt-line / 裸 StatusCode。JSON ApiError 仅用于 `/api/*`。

---

## 四、代码浏览（后端 git2 API + 前端「代码」Tab）

只读浏览：后端用 `git2` 直读裸仓库，前端在项目空间新增「代码」Tab。所有读操作权限 = 仓库所属 project 任意成员（`ensure_member`），super_admin 放行。

### 4.1 git2 使用约定

- `git2::Repository` **非 `Send`/`Sync`**：不能跨 await 持有、不能塞进 `AppState` 共享。每请求 `Repository::open(disk_path)` 现开现用、函数结束即 drop；同步阻塞调用包进 `tokio::task::spawn_blocking`，避免堵 async runtime。
- git2 只读不写仓库，与 smart HTTP 的 receive-pack 子进程互不干扰（对象库并发读安全由 libgit2 保证）。
- 编排逻辑落 `services/repo_browse.rs`，handler 薄。所有接口先 `repositories::find_by_id`（`deleted_at IS NULL`）→ `ensure_member(&db, repo.project_id, &user)` → 取 `repo.disk_path`。

确认的 git2 0.21 只读 API（来源 docs.rs）：`Repository::open(path)`、`revparse_single(spec)`、`find_commit(oid)` / `find_tree(oid)` / `find_blob(oid)`、`diff_tree_to_tree(Option<&Tree>, Option<&Tree>, Option<&mut DiffOptions>)`（首 commit 用 `None` 当空树 diff）、`revwalk()`、`branches(Option<BranchType>)`、`merge_base(a, b)`。

### 4.2 后端浏览 API（前缀 `/api`）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/repos/:id/branches` | 分支列表（标注 default_branch） |
| GET | `/api/repos/:id/commits?ref=&page=` | commit 列表（分页，`per_page` 固定 30） |
| GET | `/api/repos/:id/commits/:sha` | commit 详情 + diff |
| GET | `/api/repos/:id/tree?ref=&path=` | 目录树（单层） |
| GET | `/api/repos/:id/blob?ref=&path=[&raw=1]` | 文件内容 / 原始下载 |

`ref` 缺省取 `repo.default_branch`；`page` 缺省 1。空仓库（无 commit / 空树）一律不报错，返回空列表。

#### 4.2.1 branches

遍历 `repo.branches(Some(BranchType::Local))`，每项取 `branch.name()`（短名）与 `branch.get().target()`（`Option<Oid>`）。响应 `{ default_branch, branches: [{ name, is_default, target_sha }] }`。

#### 4.2.2 commits 列表

`revparse_single(ref)` → `peel_to_commit()` 取起点，`Revwalk` 从该 commit 回溯，`set_sorting(Sort::TIME | Sort::TOPOLOGICAL)`，跳过 `(page-1)*per_page` 条、取 `per_page` 条（多探一条判 `has_more`）。每条返回 `sha / short_sha / message / summary / author_name / author_email / committed_at / parent_count`。

响应 `{ ref, page, per_page, has_more, commits: [...] }`。

> **commit 时间口径**：`commit.time().seconds()` 是 UTC epoch 秒。本期按 **+08:00 展示**（丢弃提交原始 offset `commit.time().offset_minutes()`），这是**产品选择**。注意：commit 时间是**外部既有事实**，与 `utils::time::now()` 管理的「Worksy 业务时间戳」不是同一性质——后者是 Worksy 自己产生的、统一 +08:00 的业务时间；前者是外部提交里既有的时间，按 +08:00 仅为展示便利。如需保真可改为携带原始 offset 返回。

#### 4.2.3 commit 详情 + diff

diff = 该 commit 树 vs 第一父树（首 commit 无父则与空树 diff）：`diff_tree_to_tree(parent_tree, this_tree, opts)`（`opts.context_lines(3)`）。用 `Diff::stats()` 拿 `files_changed/insertions/deletions`；用 `Diff::foreach(file_cb, binary_cb, hunk_cb, line_cb)` 收集结构化 hunk/line（`origin` '+'/'-'/' '、old/new lineno）。二进制判定用 `DiffDelta::flags().contains(DiffFlags::BINARY)`：为真则该文件 `is_binary=true`、无行数据。单文件 diff 行数超阈值（2000 行）截断标 `truncated=true`。

响应结构（按 `@git-diff-view/vue` 可消费的形态组织，前端零再解析）：

```jsonc
{
  "sha": "...", "short_sha": "...", "message": "...",
  "author_name": "...", "author_email": "...", "committed_at": "...",
  "parents": ["sha1", ...],
  "stats": { "files_changed": 3, "insertions": 42, "deletions": 7 },
  "files": [{
    "old_path": "src/a.rs", "new_path": "src/a.rs",
    "status": "M",                  // A 新增 / M 修改 / D 删除 / R 重命名
    "is_binary": false, "truncated": false,
    "hunks": [{ "header": "@@ -1,5 +1,7 @@", "lines": [
      { "origin": "+", "old_lineno": null, "new_lineno": 2, "content": "..." }
    ]}]
  }]
}
```

#### 4.2.4 tree（单层）

`revparse_single(ref).peel_to_commit().tree()` 取根；`path` 非空时 `root.get_path(Path::new(path))` → `find_tree(entry.id())` 取子目录树。遍历 `tree.iter()`，每项给 `name / path / type(dir|file) / oid / mode`，目录在前文件在后各自按名排序。响应 `{ ref, path, entries: [...] }`。

#### 4.2.5 blob

`commit.tree().get_path(path)` → `find_blob(entry.id())`。判定顺序：`Blob::is_binary()` 为真 → `{ is_binary: true, content: null }`；`Blob::size()` > `MAX_BLOB_BYTES`（5 MB）→ `{ too_large: true, content: null }`；否则 `content = String::from_utf8_lossy(blob.content())`。二进制 / 超限给下载链接。

#### 4.2.6 原始下载

`GET /api/repos/:id/blob?ref=&path=&raw=1`：以 `application/octet-stream` 流出 `blob.content()`（`Content-Disposition: attachment`），不做 JSON 包裹，不受 5 MB 限制（流式输出）。

### 4.3 大文件 / 二进制处理（统一约定）

| 场景 | 后端 | 前端 |
|---|---|---|
| blob 二进制（`Blob::is_binary()`） | `is_binary=true`，`content=null` | 不渲染，给下载链接 |
| blob > 5MB（`MAX_BLOB_BYTES = 5*1024*1024`） | `too_large=true`，`content=null` | 不渲染，提示大小 + 下载 |
| diff 单文件二进制 | 该文件 `is_binary=true`，无 `hunks` | 占位「二进制文件已变更」 |
| diff 单文件 > 2000 行 | `truncated=true`，截断 `lines` | 提示已截断 |

### 4.4 前端「代码」Tab 集成（与「画板」Tab 同套路）

技术栈：Vue3 + 自建 `@/ui` + Tailwind v4 + `lucide-vue-next` + axios 单例 `@/api/client`（baseURL=`/api`、自动带 `Authorization: Bearer`、401 跳登录）。**非** Element Plus。

- **router**（`apps/admin/src/router/index.ts`，`projects/:id` 的 children）：
  ```ts
  { path: 'code', name: 'project-code', component: ProjectCode },
  { path: 'code/:repoId', name: 'project-repo-detail', component: RepoDetail },
  ```
- **TAB_ITEMS / TAB_ALIAS**（`ProjectLayout.vue`）：`TAB_ITEMS` 在「画板」与「成员」之间插 `{ value: 'project-code', label: '代码' }`；`TAB_ALIAS` 加 `'project-repo-detail': 'project-code'`（详情页高亮父 Tab）；可选快捷键 `c`。

视图组件清单（`apps/admin/src/views/project/`）：

| 组件 | 职责 |
|---|---|
| `ProjectCode.vue` | 仓库列表（卡片 name/slug/description/default_branch）+「新建仓库」入口 |
| `RepoDetail.vue` | 仓库详情壳：分支切换 + 当前 ref 最近 commit + 子视图切换（代码 / 提交 / PR） |
| `RepoFileBrowser.vue` | 文件树浏览器（逐级 tree）+ 面包屑 |
| `BlobViewer.vue` | 文件查看，highlight.js 按扩展名懒加载语言；二进制/超限显示下载按钮 |
| `CommitList.vue` | commit 列表（按 `has_more` 加载更多） |
| `CommitDetail.vue` | commit 详情：元信息 + `@git-diff-view/vue` 渲染多文件 diff |
| `BranchSwitcher.vue` | 分支下拉（驱动 RepoDetail 的受控 `currentRef` state） |

前端 API 模块 `apps/admin/src/api/repos.ts`：复用 axios 单例，按资源分文件（比照 `drawings.ts`），导出 `listBranches / listCommits / getCommit / getTree / getBlob / rawBlobUrl` 与对应 TS 接口（`BranchItem / CommitItem / TreeEntry / DiffLine / DiffHunk / FileDiff`）。

### 4.5 文件查看与 diff 渲染选型

- **diff 渲染选 `@git-diff-view/vue`**（首选）：原生 Vue 3 组件，支持 split/unified、内置语法高亮、虚拟滚动；接受结构化 diff 数据，与 4.2.3 后端产出的 `files[]/hunks[]/lines[]` 对接。其确切组件名（`DiffView`）与 `DiffFile` 入参模型需在实现时按其 README 对齐——可能需把后端 hunk 结构再转成它的 `DiffFile`，或后端额外提供 unified diff 原文（git2 `Diff::print(DiffFormat::Patch)`）让前端用其工具函数解析。两条对接路径，M4 实现时二选一定稿。**备选 `diff2html`**（若集成成本高则退而用之）。
- **blob 文件查看选 `highlight.js`**：核心 + 按需 `import('highlight.js/lib/languages/xxx')` 懒加载，未知扩展不高亮、纯文本展示；与 diff 视图各管一摊。

### 4.6 错误处理

仓库不存在/软删、`ref`/`path`/`sha` 不存在 → `NotFound`（404）；非成员 → `Forbidden`（403）；git2 底层异常 → `Internal`（500，带 `Error::message()` 摘要）；空仓库 → 不报错返回空列表。

---

## 五、协作层（PR/MR + 行内评审 + 合并 + review_status 联动）

协作层在地基层之上，提供 PR 全生命周期：创建 → 审阅（行内评论 + 整体审批）→ 合并。合并由后端调系统 git 在裸仓库内完成（无需工作树），并联动关联工作项的 `review_status`。涉及表：`pull_requests`、`pr_reviews`、`pr_comments`，合并时写 `commit_links`、推进 `work_items.review_status`。

### 5.1 PR 生命周期

#### 创建 PR — `POST /api/repos/:id/pulls`

请求体：`{ title, description?, source_branch, target_branch?, work_item_id? }`。`target_branch` 缺省取 `repositories.default_branch`。

**权限：仓库所属 project 任意成员可创建** —— 调 `ensure_member(&db, repo.project_id, &user)`（**不是** `ensure_role_in`）。

校验与取号（事务内，参照 `project.next_work_item_seq` 模式，原子 +1）：

1. `ensure_member` 通过后，git2 打开裸仓库，`revparse_single("refs/heads/{source_branch}")` 与 target 同理校验两分支都存在；不存在 → `BadRequest`。
2. `source_branch == target_branch` → `BadRequest("源分支与目标分支不能相同")`。
3. 事务内取 `repositories.next_pr_number` 作为本 PR 的 `number`，再 `UPDATE next_pr_number = next_pr_number + 1`（与 work_item 取号同写法，事务保证并发安全，唯一索引兜底）。
4. `work_item_id` 若给定，校验其属于同一 project（防跨项目误关联），否则 `BadRequest`。
5. 插入 `pull_requests`：`status = "open"`、`author_id = user.id`、`org_id = user.org_id`、`created_at/updated_at = time::now()`，提交事务。

创建后 fire-and-forget 通知（`NotifyDispatcher`）reviewer 候选（本期简化为 ROLE_OWNER/ROLE_PM）有新 PR。审计 `audit::log(ACTION_PR_CREATE, ...)`。

#### 列表 — `GET /api/repos/:id/pulls`

查询参 `?status=open|merged|closed&page=`。按 `repo_id` + `deleted_at IS NULL` 过滤，`created_at DESC`。每条返回 `number/title/status/source_branch/target_branch/author/work_item_id/created_at`。

#### 更新 — `PATCH /api/pulls/:id`

可改 `title/description/target_branch`，以及 `status: "closed"`（关闭未合并 PR，仅 PR author 或 ROLE_PM 及以上）。关闭后不可再合并；不提供 reopen。关闭审计 `audit::log(ACTION_PR_CLOSE, ...)`。

#### PR 详情四块

| 块 | 端点 | 内容 |
|---|---|---|
| 概览 | `GET /api/pulls/:id` | PR 元数据 + 关联工作项 + 最新 `pr_reviews` 审批汇总 + 概览评论（`file_path IS NULL`） |
| Commits | `GET /api/pulls/:id/commits` | source 相对 target 的提交列表（见 5.2） |
| Changes | `GET /api/pulls/:id/diff` | 累积 diff（见 5.2） |
| 评审区 | `GET /api/pulls/:id/comments` + 审批接口 | 行内评论 + 整体审批 |

### 5.2 Commits 列表与累积 diff（git2，绝不 fork）

读操作统一 git2，对齐浏览层约定。先算 merge-base 拿「source 相对 target 的增量」（三点语义 `target...source`）：

```rust
let repo = git2::Repository::open(&pr_disk_path)?;
let source_oid = repo.revparse_single(&format!("refs/heads/{source_branch}"))?.id();
let target_oid = repo.revparse_single(&format!("refs/heads/{target_branch}"))?.id();
let base_oid = repo.merge_base(target_oid, source_oid)?;   // 共同祖先
```

- **Commits 列表** `GET /api/pulls/:id/commits`：`revwalk` `push(source_oid)` 后 `hide(target_oid)`（等价 `git log target..source`），只列 source 上、target 还没有的提交，按拓扑 + 时间倒序。
- **累积 diff** `GET /api/pulls/:id/diff`：`diff_tree_to_tree(Some(base_tree), Some(source_tree), opts)`（等价 `git diff base..source`），只反映 source 引入的净变更（与 GitHub PR Changes 一致）。返回结构对齐 4.2.3，大文件/二进制沿用 4.3 约定。

### 5.3 行内评论与审批

#### 行内评论 — `pr_comments`

- `GET /api/pulls/:id/comments`：按 `pr_id` + `deleted_at IS NULL` 取全部，前端按 `(file_path, line_number)` 聚合到 Changes 视图对应行，`file_path IS NULL` 的归概览块。
- `POST /api/pulls/:id/comments`：请求体 `{ body, file_path?, line_number?, commit_sha? }`。行内评论传 `file_path + line_number`（+ 可选 `commit_sha` 锚定）；概览评论三者皆空。**权限：项目任意成员可评论**。fire-and-forget 通知 PR author（自己评论自己不通知）。

#### 整体审批 — `pr_reviews`

`POST /api/pulls/:id/reviews`，请求体 `{ state, body? }`，`state ∈ {"approved","changes_requested","commented"}`（常量 `STATE_APPROVED` / `STATE_CHANGES_REQUESTED` / `STATE_COMMENTED`，位于 `entity::pr_review`，**独立于** `work_items.review_status`）。

- **权限：项目任意成员可提审批意见**。
- 每次插一条新 `pr_reviews`（保留历史，不 upsert）；概览块展示「每 reviewer 取其最新一条」的汇总。
- 不可对 `merged`/`closed` 的 PR 再提交审批 → `Conflict`。
- `changes_requested` / `approved` 均 fire-and-forget 通知 PR author。

> **`pr_reviews` 只做展示 / 前端提示，不参与任何后端可合并计算**（见 5.4 合并门槛）。本期不做 required reviewers、不按 approve 计数设门槛。`changes_requested` 不硬阻断合并，仅前端高亮警示。

### 5.4 合并流程 — `POST /api/pulls/:id/merge`

**合并门槛 = `status == "open"` && 操作者 `ROLE_DEV` 及以上**（`ensure_role_in(&db, project_id, &user, &[ROLE_OWNER, ROLE_PM, ROLE_DEV])`，super_admin 放行）。`status != "open"` → `Conflict`。`pr_reviews` 状态**不参与**该判定。

合并全程在**裸仓库**内用系统 git plumbing 完成，**无需工作树 / worktree**。三步均不碰工作目录（git ≥ 2.38；部署机 2.43 已实测）：

#### 第一步：冲突试探 `git merge-tree --write-tree`

```bash
git -C {disk_path} merge-tree --write-tree --name-only \
    refs/heads/{target_branch} refs/heads/{source_branch}
```

**以退出码判定**（不可用「冲突文件列表为空」判断——官方明确警告存在无法用冲突标记表示的冲突类型）：

- **exit 0**（clean）：stdout 第一行即合并后 toplevel tree OID（记 `$MERGED_TREE`），进入第二步。
- **exit 1**（conflict）：stdout 第一行是 tree OID，其后到首个空行之间的每一行即冲突文件路径（`--name-only` 让冲突段只输出文件名、去重），再后为 `CONFLICT (...)` 信息行。解析「OID 行之后、空行之前」的路径段 → `ApiError::MergeConflict { files }` → HTTP **409**。前端提示「请本地解决冲突后 push 到 source 分支再合并」，本期不支持在线解冲突。non-content 冲突（如目录/文件冲突）仍以 exit 1 拦截，清单条目可能为目录名，前端文案需容错。
- **其它非 0/1 退出码**：`Internal`（500，stderr 摘要入日志）。

#### 第二步：造 merge commit（no-ff，双父）

本期合并策略仅 merge commit（no-ff），不做 squash/rebase。用 `$MERGED_TREE` 造提交，两父先 target 后 source（保证 target 为第一父，符合主线语义）：

```bash
TARGET_SHA=$(git -C {disk_path} rev-parse refs/heads/{target_branch})
SOURCE_SHA=$(git -C {disk_path} rev-parse refs/heads/{source_branch})
MERGE_SHA=$(git -C {disk_path} commit-tree $MERGED_TREE \
    -p $TARGET_SHA -p $SOURCE_SHA -m "Merge pull request #{number} from {source_branch}" -m "{title}")
```

> commit message 用**多个 `-m`** 拼段落（或 `-F` 传文件），**不要**在 Rust 侧字面写 `\n\n` 转义字符。

**author / committer 身份（已核实）**：`CurrentUser` 只有 `{id, username, system_role, org_id}`，**无 display_name / email**。须在 handler 内用 `CurrentUser.id` **反查 `users` 表**取真实 `display_name` + `email`（`users.email` NOT NULL，**不要**伪造 `{...}@worksy.local`），通过环境变量注入：`GIT_AUTHOR_NAME` / `GIT_AUTHOR_EMAIL` / `GIT_COMMITTER_NAME` / `GIT_COMMITTER_EMAIL` = 反查得到的 `display_name` / `email`；`GIT_AUTHOR_DATE` / `GIT_COMMITTER_DATE` 用 `time::now()`。

#### 第三步：推进目标分支（CAS 防并发）

```bash
git -C {disk_path} update-ref refs/heads/{target_branch} $MERGE_SHA $TARGET_SHA
```

`update-ref <ref> <new> <old>` 带 old-value 做 compare-and-swap：若 target 在试探后被其它 push 改动（`$TARGET_SHA` 不再匹配），失败 → `Conflict`（target 已变更，请重试）→ 409。

#### 第四步：落库 + 关联 + 联动（PG 事务）

git 三步成功后开 PG 事务：

1. `pull_requests`：`status = STATUS_MERGED`、`merged_by = user.id`、`merged_at = time::now()`、`merge_commit_sha = $MERGE_SHA`、`updated_at`。
2. **解析新带入提交关联工作项**：对 5.2 算出的「source 相对 target 的新提交集」复用 3.5 的解析函数（正则 `[A-Z]{2,6}-\d+` → 按 `work_items.key` 等值查 → 校验 `project_id` 一致 → 写 `commit_links` 唯一约束去重）。
3. **联动 `work_items.review_status`（CRITICAL，方案 A）**：若 `pull_requests.work_item_id` 非空，则**直接 `Set(REVIEW_APPROVED)` 强制写入**该 work_item 的 `review_status`（`REVIEW_APPROVED` 常量位于 `entity::work_item`，值 `"approved"`）。**幂等**：若当前已是 `approved` 则跳过写库。**绝不调用 `review_can_transition` 守卫** —— 已核实该守卫的合法迁移只有 `(None|approved)→pending` 与 `pending→approved`，**没有 `NULL→approved`**，而 `NULL`（从未提交评审）正是合并时工作项的**最常见态**，复用守卫会让联动对绝大多数 PR 静默失效。
   > **语义**：「代码合并 = 该工作项代码评审通过」，是**单向终态写入**，**不受工作项自助评审状态机（`review_can_transition`）约束**。`pr_reviews` 是 PR 自身评审流，与 `work_items.review_status` 互不约束，仅在合并这一刻单向推进。
4. 提交事务。

合并后 fire-and-forget：通知 PR author「已合并」、通知第 2 步关联工作项经办人「关联提交已合并」（自己合自己不通知）；审计 `audit::log(ACTION_PR_MERGE, ...)`。

#### 5.4.1 合并落库失败补偿（对账，不引入 worker）

git 三步（plumbing）在 PG 事务**之前**完成，git 副作用不可参与 DB 事务回滚。若第四步落库失败，会出现 git 已合并但 PR 仍 `open` 的极小概率不一致（落库仅纯插更新，失败概率极低）。

**对账触发点 = 读 PR 详情时（`GET /api/pulls/:id`）**：若 PR `status == "open"`，用 git2 检查目标分支是否已包含 source（即 `merge_base(target_tip, source_tip) == source_tip`，source 已并入 target），若是则判定「git 已合并但 DB 未落库」，**就地回填** `status = "merged"` + `merge_commit_sha`（取 target 当前 tip 或定位到那次 merge commit 的 sha）+ `merged_at`。此为最小可操作方案，不引入常驻 worker、不需定时任务。`review_status` 联动与 `commit_links` 在该补偿路径可一并补做（同 5.4 第 2、3 步逻辑），失败 fire-and-forget 不阻断读详情。

### 5.5 受保护分支与边界

- 受保护分支本期**不强制**：直接 `git push` 与 PR 合并并存，default_branch 可被直接 push。
- 合并策略仅 merge commit（no-ff）；不提供 squash/rebase/fast-forward。
- 不支持在线解冲突；冲突一律 409 退回本地解决。
- 不支持 reopen 已关闭 PR；不开放删除 PR（软删 `deleted_at` 预留不开放 UI）。
- 不做 required reviewers / 必须 approve 才能合并的硬门槛（前端仅提示）。

### 5.6 前端要点（「代码」Tab 下 PR 子视图）

- **PR 列表**：仓库详情页内的 Pulls 子页，状态筛选 chip（open/merged/closed），列表项展示 number/title/分支对（lucide `git-pull-request` 图标）/author/审批状态徽标。
- **新建 PR**：分支选择器（source/target，target 默认 default_branch，二者不可相同）、标题/描述、关联工作项选择（复用工作项搜索下拉，可空）。
- **PR 详情四 Tab**：
  - 概览：标题/描述/分支对/状态/关联工作项链接 + 审批汇总（每 reviewer 最新 state 徽标）+ 概览评论列表与输入框 + 合并按钮（仅 ROLE_DEV+ 可见可点；存在 `changes_requested` 时按钮旁黄色警示但不禁用）。
  - Commits：提交列表（短 sha + message + author + 相对时间）。
  - Changes：累积 diff（`@git-diff-view/vue`），每行可点出行内评论输入（带 `file_path` + `line_number`），已有评论内联展示；二进制/超限文件只显示下载提示。
  - 评审区：整体审批表单（approve / request changes / comment + 可选 body）。
- **合并交互**：点合并 → 后端先试探，409 时弹冲突文件清单对话框并给本地解决指引（`git fetch && git merge && git push`）；成功后状态切 merged、显示 `merge_commit_sha`，若关联工作项则提示「工作项 {key} 已标记代码评审通过」。

---

## 六、错误处理 + 测试策略 + 实现分期 + 技术依赖

### 6.1 错误处理

#### 6.1.1 ApiError 映射总表（仅 `/api/*` JSON 接口）

git 相关 handler 用现有 `error::ApiError`（`IntoResponse` 输出 `{ code, message, details }`）：

| 场景 | ApiError 变体 | HTTP | code |
|---|---|---|---|
| 仓库 / PR / commit / blob 不存在 | `NotFound(&'static str)` | 404 | `NOT_FOUND` |
| JWT 缺失/失效（`/api/*`） | `Unauthorized` | 401 | `UNAUTHORIZED` |
| 非项目成员读、非 ROLE_DEV+ 写/合并 | `Forbidden` | 403 | `FORBIDDEN` |
| slug 重复、source==target、PR 已 merged/closed 再操作、ref 非法 | `BadRequest(String)` | 400 | `BAD_REQUEST` |
| **合并冲突** | **新增** `MergeConflict { files }` | 409 | `MERGE_CONFLICT` |
| git 子进程非零退出 / git2 失败 | `Internal(anyhow::Error)` | 500 | `INTERNAL_ERROR` |

> `/git/*` 传输路径不套 JSON ApiError，错误返回裸 StatusCode / pkt-line（见 3.6）。

#### 6.1.2 扩展 `MergeConflict` 变体

现有 `ApiError::Conflict(&'static str)` 只能带静态串，**无法携带冲突文件清单**。需在 `error.rs` 新增一个携带 details 的变体（不破坏现有 `Conflict`）：

```rust
// error.rs 追加
#[error("merge conflict")]
MergeConflict { files: Vec<String> },
// IntoResponse 分支：
ApiError::MergeConflict { files } => (
    StatusCode::CONFLICT, "MERGE_CONFLICT",
    Some(json!({ "conflict_files": files })),
),
```

`POST /api/pulls/:id/merge` 探测到冲突返回：

```json
{ "code": "MERGE_CONFLICT",
  "message": "存在合并冲突，请在本地解决后 push",
  "details": { "conflict_files": ["src/a.rs", "README.md"] } }
```

冲突文件清单来源见 5.4 第一步。

#### 6.1.3 git 子进程失败 → 500（stderr 摘要策略）

子进程非零退出时捕获 stderr，**截断前 ~512 字节写 `tracing::error!`**，对外仅 `Internal`（固定文案，不回显 stderr，避免泄露磁盘路径）。

#### 6.1.4 大文件 / 二进制

沿用 4.3：blob 先判 5MB 上限再判 `Blob::is_binary()`，超限/二进制不返回内容只给下载入口；diff 单文件二进制 / 超 2000 行标 `is_binary` / `truncated`。下载走流式不进 JSON 全量。

### 6.2 测试策略

#### 6.2.1 单元测试

| 用例 | 被测点 |
|---|---|
| commit message key 解析 | 正则 `[A-Z]{2,6}-\d+` 提取 `ABC-1`；多 key、无 key、小写不中、长度边界（1 位/7 位字母不中）、`-` 后非数字不中 |
| PAT 校验 | `wsy_<prefix>_<secret>` 解析、12 位 prefix 截取、`token_hash` 比对、`expires_at` 过期判定 |
| 权限判断 | 读=任意成员、写/合并=`ensure_role_in(&[ROLE_OWNER, ROLE_PM, ROLE_DEV])`、super_admin 放行 |
| 冲突探测解析 | 喂 `git merge-tree` 真实/夹具 stdout，断言冲突文件清单解析（退出码 0/1 两路） |
| slug / 取号 | `repositories.slug` 项目内唯一、`next_pr_number` 事务自增 |
| review_status 联动 | NULL→approved 强制写入；已 approved 幂等跳过（验证**不**走 `review_can_transition`） |

#### 6.2.2 集成测试（真实 git，临时仓库，需 PG）

测试入口起 in-process Axum app，用 `tempfile::TempDir` 作 `storage/repos` 根，表由 `bootstrap::ensure_schema` 幂等建出：

1. **smart HTTP 往返冒烟**（核心）：程序内 `git init --bare` 落临时目录并入 `repositories` 表 → 真实系统 git 子进程 `git clone http://<user>:<PAT>@127.0.0.1:<port>/git/<project_key>/<repo_slug>.git` → `git push`（带 `[MSG-1]` commit）→ 再 clone，断言全程成功。
2. **认证/权限**：错误 PAT → 401；只读成员 push → 403；非成员 clone → 403。
3. **push 钩子**：push 带 `ABC-1` 的 commit 后，断言 `commit_links` 写入对应三元组。
4. **浏览 API**：对种好的裸仓库调 `branches / commits / tree / blob / commits/:sha(diff)`。
5. **PR 生命周期**：建两分支 → `POST /pulls`（`number` 自增）→ `GET .../diff` → `POST .../reviews`（approved）→ `POST .../comments`（行内）→ `POST .../merge`：
   - 干净路径：断言 `status=merged`、`merge_commit_sha` 落库、关联 `work_item.review_status` 推进到 `approved`（含 review_status **初始为 NULL** 的用例，验证 CRITICAL 联动生效）；
   - 冲突路径：构造冲突分支，断言 409 + `conflict_files` 非空、PR `status` 仍 `open`。

> CI 无系统 git 时用 feature/env 守卫跳过传输/合并类用例，避免误红。

#### 6.2.3 前端

`pnpm type-check`（vue-tsc）必过；`pnpm lint` / `pnpm build` 不破；headless 截图（沿用画板 Tab 套路）：文件浏览器（树 + blob 高亮）、commit diff、PR 详情四块、合并冲突 409 提示态。

### 6.3 实现分期（M1–M5，串行依赖）

**M1 传输（地基）** — 依赖：无
- `error.rs` 加 `MergeConflict` 变体；`audit.rs` 加 `ACTION_PR_CREATE` / `ACTION_PR_MERGE` / `ACTION_PR_CLOSE`（一次性补齐，后续章节用）；
- bootstrap `apply_migrations` 末尾追加 6 张表幂等 SQL；`ensure_upload_dir` 加建 `storage/repos`；
- entity 6 个文件（`DeriveEntityModel`）；
- PAT：`GET/POST /api/git-tokens`、`DELETE /api/git-tokens/:id`（生成 `wsy_<prefix>_<secret>` 明文一次性返回，存 `token_hash` + 12 位 prefix）；
- 仓库 CRUD：`GET/POST /api/projects/:id/repos`、`GET/PATCH/DELETE /api/repos/:id`；POST 时 `git init --bare` 落 `disk_path`；
- smart HTTP 路由 `/git/{project_key}/{repo_slug}.git/...`：PAT basic auth → 权限（读=成员/写=ROLE_DEV+）→ spawn `git upload-pack` / `git receive-pack --stateless-rpc`，stdin/stdout 与 HTTP body 流式对接（含 gzip 解压、`DefaultBodyLimit::disable()`）；
- 验收：真实 `git clone` / `git push` 跑通 + 401/403 断言。

**M2 浏览** — 依赖：M1（仓库表 + 裸仓库存在）
- 引入 `git2` crate；浏览 API：`branches` / `commits?ref=&page=` / `commits/:sha`(含 diff) / `tree?ref=&path=` / `blob?ref=&path=`（含 5MB / 二进制处理）；
- 前端「代码」Tab（router child + `ProjectLayout` TAB_ITEMS，比照画板 Tab）：仓库列表 → 仓库详情（文件树 + 当前分支 + 最近 commit）→ blob 查看（highlight.js 懒加载）→ commit 列表/详情（diff 组件）→ 分支切换。

**M3 关联** — 依赖：M1（push 路径）
- `git receive-pack` 完成后 handler 用 git2 revwalk 拿新增 commit，fire-and-forget：正则提取 work_item key → 按 `work_items.key` 等值查 + 校验 `project_id` → 写 `commit_links`（唯一去重）→ 可选 `NotifyDispatcher` 通知经办人；
- 工作项详情新增「关联提交」：`GET /api/work-items/:id/commits` 反向查。

**M4 PR** — 依赖：M2（浏览/diff 能力）
- PR CRUD：`GET/POST /api/repos/:id/pulls`（`number` 走 `next_pr_number` 事务自增）、`GET/PATCH /api/pulls/:id`、`GET /api/pulls/:id/commits`、`GET /api/pulls/:id/diff`（git2 算 merge-base...source）；
- 评审：`POST /api/pulls/:id/reviews`、`GET/POST /api/pulls/:id/comments`；
- 前端 PR 详情四块视图。

**M5 合并** — 依赖：M4（PR 存在）
- `POST /api/pulls/:id/merge`：`merge-tree --write-tree --name-only` 冲突探测 → 冲突 409；无冲突 `commit-tree`（真实身份反查 users）+ `update-ref`（CAS）→ 落库（status/merged_by/merged_at/merge_commit_sha）；
- 合并联动：解析带入 commits 写 `commit_links`；若 `work_item_id` 非空，**强制 `Set(REVIEW_APPROVED)`**（幂等，不走守卫）；`NotifyDispatcher` 通知 + `audit::log(ACTION_PR_MERGE)`；
- 读 PR 详情对账补偿（5.4.1）。

### 6.4 技术依赖清单

#### 6.4.1 后端 Cargo 新增

```toml
# git2：直读裸仓库（branches/commits/tree/blob/diff/merge-base/revwalk）。
# 启用 vendored-libgit2 静态编译（部署机无 libgit2/pkg-config，免运维额外装库）。
# 关闭默认 ssh/https 特性（传输走系统 git CLI，不用 git2 网络层，免 openssl-sys/libssh2 原生编译）。
git2 = { version = "0.21", default-features = false, features = ["vendored-libgit2"] }

# commit message key 解析
regex = "1"

# push 请求体 Content-Encoding: gzip 流式解压（与 spawn_blocking 配合）
flate2 = "1"
```

- `git2` 当前 0.21.x（绑定 libgit2 1.9）。`vendored-libgit2` 走 `libgit2-sys` 用 `cc`/可能 `cmake` 从 C 源码编译 libgit2 —— **构建机需 C 工具链 + libz**；会拉长 backend 首次编译时间、二进制变大，但免在部署机预装 libgit2。
- 复用现有依赖：PAT hash 复用 `bcrypt`（`auth::password`）；子进程用 `tokio::process::Command`（`tokio` 已在）；流式对接用已有 `tokio-util` / `futures` / `bytes`。
- 通知复用 `NotifyDispatcher`，无需新增 SMTP/SSE 依赖。
- gzip 解压亦可改用 `async-compression`（`GzipDecoder` 套 body stream），M1 实现时二选一；本 spec 主推 `flate2 + spawn_blocking`。

#### 6.4.2 前端 pnpm 新增

```bash
pnpm add highlight.js          # 语法高亮，按需懒加载语言包
pnpm add @git-diff-view/vue    # Vue 3 git diff 渲染（split/unified），首选
# 备选：pnpm add diff2html      # 若 @git-diff-view/vue 集成成本高则退而用之
```

- highlight.js：`import hljs/lib/core` + 动态 `import('highlight.js/lib/languages/xxx')`，避免全量语言包进 bundle。
- `@git-diff-view/vue` 精确版本号 `pnpm add` 后回填 lock（其确切组件/数据模型见 4.5，M4 对齐 README）。
- 复用现有：axios 单例 `client`、`@/ui`、Tailwind v4、`lucide-vue-next`。

### 6.5 部署注意

- **部署机必须预装系统 git**（≥ 2.38 支持 `git merge-tree --write-tree`；目标机 2.43 已验证）。git 二进制及 `git-core`（含 `git-upload-pack` / `git-receive-pack`，路径如 `/usr/lib/git-core/`）随 git 包安装，调用即退，非常驻中间件。
- **`storage/repos` 目录**：`ensure_upload_dir` 启动时建出，需对 Worksy 进程可读写（`git init --bare` + 接收 push 写入），与 `storage/uploads` 同卷管理、纳入备份。
- **构建依赖**：`vendored-libgit2` 需构建机 C 工具链（`cc` / 可能 `cmake`）+ `libz`；生产用 `cargo build --release`。
- **PAT 安全**：明文仅创建时一次性返回，库内只存 `token_hash` + `token_prefix`；basic auth 用户名段仅展示，鉴权只看 PAT。

---

## 关键决策与遗留

### 已拍板决策（覆盖各 draft 旧表述）

| # | 决策 | 要点 |
|---|---|---|
| **CRITICAL 方案A** | 合并联动 `review_status` = **直接 `Set(REVIEW_APPROVED)` 强制写入** | handler 内 PR 合并成功后若关联 `work_item`，直接强制写 `approved`（已是 approved 则幂等跳过）；**绝不调 `review_can_transition`**（该守卫无 `NULL→approved`，而 NULL 是最常见态，复用会让联动静默失效）。语义：代码合并=代码评审通过，单向终态写入，不受工作项自助评审状态机约束。`REVIEW_APPROVED` 常量在 `entity::work_item`。 |
| **MAJOR1** | 合并身份反查 users 表 | `CurrentUser` 仅 `{id, username, system_role, org_id}`，无 display_name/email。用 `CurrentUser.id` 反查 `users` 取真实 `display_name` + `email`（NOT NULL，不伪造 `@worksy.local`）。全文统一 `username`，`account` 仅登录入参。 |
| **MAJOR2** | gzip 解压 | push 带 `Content-Encoding: gzip` 时喂 git stdin 前**流式解压**（`flate2 + spawn_blocking` 主推 / `async-compression` 备选），不全量 collect；否则原样透传。依赖补 `flate2`。 |
| **MAJOR3** | body limit 纪律 | `/git/*` 三端点（尤其两 POST）必须 `.layer(DefaultBodyLimit::disable())`；`/git` nest 不被 `/api` 的 limit 覆盖、不套任何 buffer 中间件，用 `Body::into_data_stream` 真流式。 |
| **MAJOR4** | 传输选型写死 | 直接 spawn `upload-pack` / `receive-pack --stateless-rpc`（本机 git 2.43.0 均实测可行）为主线；仅保留一句备注「若环境 git 不支持则回退 `git http-backend` CGI」，不展开。 |
| MINOR | audit 常量 | 新增 `ACTION_PR_CREATE` / `ACTION_PR_MERGE` / `ACTION_PR_CLOSE`（`"pr.create"` 风格），列入 M1。 |
| MINOR | commit_links 解析简化 | `work_items.key` 全局 UNIQUE，正则提取候选 key 后**直接按 `Column::Key` 等值查** + 校验 `project_id` 一致，失败静默跳过；删除「反查 projects.key + seq」迂回。 |
| MINOR | 合并门槛去悬空 | 合并门槛 = `status=="open"` && 操作者 ROLE_DEV+；`pr_reviews` 只做展示/前端提示，不参与后端可合并计算（删除「仅 DEV+ approved 计入判定」悬空表述）。 |
| MINOR | 创建 PR 权限 | 用 `ensure_member`（任意成员可创建），非 `ensure_role_in`。 |
| MINOR | commit 时区口径 | commit 时间按 +08:00 展示是产品选择（丢弃原始 offset），与 `utils::time::now()` 的业务时间戳不同性质（commit 时间是外部既有事实）。 |
| MINOR | pr_reviews 索引 | 本期「追加流水 + 取每人最新」，不加 `(pr_id,reviewer_id)` 唯一约束；可选补 `(pr_id,reviewer_id,created_at DESC)` 索引，不强制。 |
| OPEN_Q 决策 | git2 构建 | 启用 `vendored-libgit2` 静态编译。 |
| OPEN_Q 决策 | merge 命令链 | `git merge-tree --write-tree`（探冲突，退出码判定）→ `git commit-tree`（双父，真实身份）→ `git update-ref`（CAS）；冲突 409 + 文件清单。 |
| OPEN_Q 决策 | PAT 格式 | 明文 `wsy_<prefix>_<secret>`，`token_prefix` 固定 12 位，`token_hash` 用 `auth::password` 同款 hash。 |
| MISSING 补充 | 合并落库失败补偿 | 读 PR 详情时若 `status=="open"` 但 git 已合并（`merge_base(target,source)==source`），就地回填 `status="merged"` + `merge_commit_sha`（+ 可补 review_status/commit_links），不引入 worker。 |

### 仍需用户拍板的遗留点

本期所有结构性 open question 均已在上表拍板，落地无阻断。以下两项属**实现期细节**（不影响 spec 定稿与单个实施计划成形），列出备忘：

1. `@git-diff-view/vue` 的确切组件名（`DiffView`）与 `DiffFile` 入参模型 —— M4 实现时按其 README 二选一定稿：直接转 `DiffFile`，或后端额外提供 `git2 Diff::print(Patch)` unified 原文让前端工具解析。其精确小版本号 `pnpm add` 后回填 lock。
2. gzip 解压库在 `flate2 + spawn_blocking`（主推）与 `async-compression GzipDecoder`（备选）之间 M1 落地时二选一 —— 两者均可流式，不影响协议正确性。
