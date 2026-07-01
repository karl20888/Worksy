# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 项目概述

**Worksy** — 面向小团队的敏捷协作工作台。
**项目 → 迭代 → 需求/任务/Bug → 文档 → 通知/邮件 → 老板驾驶舱** 一站搞定。零外部中间件：单 Rust 进程 + 单 PostgreSQL 即可跑通。

```
working/
├── backend/         Rust + Axum + SeaORM + PostgreSQL
├── apps/admin/      Vue 3 + Vite + reka-ui/Tailwind v4 管理后台（@/ui 自封装）
├── apps/excalidraw/ 画板编辑器子应用（React + Vite，dev 跑 :5274，被 admin 代理 /excalidraw）
└── docker-compose.yml  本地 PostgreSQL (端口 5434)
```

完整设计计划：`/home/karl/.claude/plans/bug-toasty-iverson.md`

## 常用命令

> **本地开发栈共 4 个进程**：PostgreSQL(5434) + backend(18090) + admin(5273) + **excalidraw 画板(5274)**。
> 强烈建议用一键脚本拉起，免得漏掉某个——尤其画板子应用，漏了它画板就报 500、整块"失效"。

### 一键启停（推荐）

```bash
./scripts/start-services.sh          # 起全栈（PG + backend + admin + excalidraw）
./scripts/start-services.sh status   # 看 4 端口 + 健康探测
./scripts/start-services.sh restart  # 改完代码重启（按需 cargo build）
./scripts/start-services.sh stop     # 停（PG 默认保留）
./scripts/start-services.sh logs excalidraw   # tail 画板日志（backend / admin / all 同理）
./scripts/start-services.sh check    # 启动前体检（依赖 / 端口 / 二进制）
```

也可按下面分节手动单独启动，但需自己保证这 4 个进程都在跑。

### 数据库

```bash
docker compose up -d            # 启动 PostgreSQL（端口 5434）
docker compose down             # 停止
docker compose down -v          # 停止并清数据卷（销毁所有数据）
```

### Backend (Rust)

```bash
cd backend
cp .env.example .env            # 首次准备环境变量（默认对齐 docker-compose）
cargo check                     # 快速语法/类型检查
cargo run                       # 开发服务器（默认 :8080；本项目 .env 设 PORT=18090，与 vite 代理对齐）
cargo build --release           # 生产构建

RUST_LOG=worksy_backend=debug,sea_orm=warn cargo run   # 业务 debug
```

### Admin Dashboard (Vue)

```bash
cd apps/admin
pnpm install                    # 装依赖（首次）
pnpm dev                        # 开发服务器 http://localhost:5273
pnpm type-check                 # vue-tsc 类型检查
pnpm build                      # 生产构建（输出 dist/）
pnpm lint                       # ESLint 检查
```

Vite 已配置 `/api/*` 代理到 `localhost:18090`（后端，含 SSE 长连接）、`/excalidraw` 代理到 `localhost:5274`（画板子应用），前后端各跑各端口即可联调。

### Excalidraw 画板子应用

画板（项目空间 `code`/`drawings` 里的编辑器）是个**独立的 React + Vite 子应用** `apps/excalidraw`，dev 跑在 **5274**（`vite.config.ts` strictPort）。admin 的 vite 把 `/excalidraw` 代理过去，`DrawingDetail.vue` 用 `<iframe src="/excalidraw/index.html?id=&token=">` 嵌入。

```bash
cd apps/excalidraw
pnpm install                    # 装依赖（首次）
pnpm dev                        # 开发服务器 :5274（predev 自动复制字体/语言包到 public，自托管不依赖外网 CDN）
pnpm build                      # 生产构建（输出 dist/）
```

> ⚠️ **漏启动它，画板必失效**：admin 代理 `/excalidraw` 连不上 5274 → 返回 **HTTP 500**，前端表现为"画板功能失效"。一键脚本 `start-services.sh` 已含它；手动启动务必记得这"第 4 个进程"。
> 生产单端口（`--prod`）下画板需 backend 托管 `apps/excalidraw/dist`——`build-prod.sh` 会产出该 dist，但 backend 目前只用 `STATIC_DIR` 托管 admin dist、尚未挂 `/excalidraw`，故 prod 模式画板暂不可用（待后续补后端路由）。

## Demo 账号

启动后端会自动建一个超管：

| 角色 | 用户名 | 密码 |
|---|---|---|
| 超级管理员（system_role=super_admin） | `boss` | `boss123` |

跑 `python3 scripts/seed-demo.py` 会额外注册 7 个 demo 用户（已存在会跳过）并把他们分配到 FE/BE/MOB/DSGN/OPS 5 个项目里：

| 角色 | 用户名 | 密码 | 显示名 |
|---|---|---|---|
| PM | `evan` | `evanpwd` | PM 大叔 |
| 产品（PO） | `grace` | `gracepwd` | 产品 Grace |
| 设计 | `alice` | `alicepwd` | 设计师 Alice |
| 前端 | `bob` | `bobpwd` | 前端 Bob |
| 后端 | `charlie` | `charliepwd` | 后端 Charlie |
| 测试 | `diana` | `dianapwd` | 测试 Diana |
| 移动端 | `frank` | `frankpwd` | 移动端 Frank |

> 仅本地/演示用，**不要**用作生产凭据。完整 seed 定义见 [scripts/seed-demo.py](scripts/seed-demo.py)。

## 架构概览

### Backend

**入口** [`src/main.rs`](backend/src/main.rs)：加载 `.env`、连接 PG、自动建表（`bootstrap::ensure_schema`）、种子默认组织、确认上传目录、启动 mailer worker、挂载 `/api/*` 路由。

**关键模块**：
- `config.rs` — 环境变量 → `Config`（`SmtpConfig` / `MailerConfig` 嵌套）
- `db.rs` — SeaORM `DatabaseConnection` 池
- `state.rs` — `AppState { db, config, notifier }`，注入所有 handler
- `error.rs` — 统一 `ApiError → IntoResponse`：`{ code, message, details }` JSON
- `bootstrap.rs` — 启动时建 32 张表（实体 create_table + PR/git 迁移）+ 种子 + 上传目录
- `services/notify.rs` — `NotifyDispatcher`（DB 入库 + 出站邮件 + 内存 broadcast 三合一）
- `workers/mailer.rs` — Tokio 后台扫表 + lettre SMTP + 指数退避

**目录约定**：
- `entity/` — SeaORM `DeriveEntityModel` 实体（一表一文件）
- `handlers/` — HTTP 处理器（薄，调 services 编排）
- `services/` — 业务编排层（notify / audit / commit_link / git_*：仓库·PAT·传输·浏览·合并）
- `workers/` — Tokio 后台任务（mailer + 后续可加更多）
- `auth/` — `jwt.rs` + `password.rs` + `middleware.rs`（`CurrentUser` 提取器）+ `project_role.rs`（成员/角色门槛）
- `utils/` — 通用工具（`time::now()` 默认 Asia/Shanghai 时区）

**已实现实体（32 张表，一表一文件）**：

核心（M0~M5）：
- `organizations` — 多租户预留（MVP 仅 1 条）
- `users` — `system_role: super_admin | member`
- `projects` — `key (unique 2-6 大写字母) / next_work_item_seq`（事务原子 +1）
- `project_members` — 复合主键 `(project_id, user_id)`，6 种项目角色
- `iterations` — 项目下的迭代/Sprint
- `work_items` — 单表 + `type (story/task/bug)` + `extras` JSONB（Bug 装 severity 等）；父子层级 Epic→Story→Task/Bug
- `documents` / `document_revisions` — 目录树 + Markdown（`kind: doc | folder`）+ 显式版本快照
- `attachments` — 工作项 / 文档附件，本地文件存储
- `notifications` — 站内通知，`payload` JSONB
- `outbound_emails` — 出站邮件队列，`status: pending|sent|failed|dead`

协作扩展（iter/1~5，v0.2.0）：
- `work_item_links` — 工作项关系（blocks/relates_to/parent_of/duplicates）
- `comments` — 多态评论（work_item/document）+ `mentioned_user_ids` @ 提及（JSONB）
- `test_cases` — 测试用例，1:N 必挂 `story_id` + `review_status` 用例评审
- `audit_logs` — 操作审计（actor/action/target_type/target_id）

画板（iter/6，v0.3.0）：
- `drawings` / `drawing_revisions` / `drawing_links` — Excalidraw 画板 + 快照 + 多态关联（仅放行 work_item）

Git Server（iter/7，v0.4.0）：
- `repositories` — 仓库元数据，裸仓库 `storage/repos/{key}/{slug}.git` + `next_pr_number`
- `git_access_tokens` — PAT（推拉 basic auth + 过期）
- `commit_links` — commit↔工作项关联（push 钩子 revwalk 写入）
- `pull_requests` / `pr_reviews` / `pr_comments` — PR + 审批 + 行内/概览评论

AI 能力（iter/8~9，v0.5.0~v0.6.0）：
- `llm_providers` — LLM 供应商（openai/anthropic 双协议，api_key 永不回传仅打码 hint，preferred_model 默认模型）
- `model_configs` — task_type → 供应商+模型绑定，槽位语义（每 task_type 最多 1 条激活，partial unique index 兜底）

系统配置（iter/10~11，v0.7.0）：
- `system_settings` — 通用 KV（org 内 key 唯一 + 白名单校验）；现有键：`ai_rate_limit_per_minute`（AI 限流）、`registration_enabled`（注册开关）

Git 增强（iter/12~17，v0.8.0，对标 GitHub/GitLab/Gitee）：
- `branch_protection_rules` — 分支保护规则（PR 合并门禁）
- `releases` — 版本发布（关联 tag + Markdown 说明 + 预发布标记 + 产物附件复用 attachments）
- `repo_watchers` — 仓库订阅（复合主键 `(repo_id, user_id)`，PR/Release 通知 watchers）

设计（iter/18，v1.0.0）：
- `designs` — 内置 OpenPencil 高保真设计稿（`content_json` 落库 + 缩略图回写）

引用（iter/19，v1.0.0）：
- `entity_references` — 统一 @ 引用索引（多态 source→target，token `[label](worksy:type:id)`，双向反查 + 被引用通知）

**主要接口（前缀 `/api`）**：

| 模块 | 路径 |
|---|---|
| Auth | `POST /auth/register`（受注册开关控制）、`POST /auth/login`、`GET/PATCH /auth/me`（资料/头像自助编辑）、`POST /auth/me/password`（自助改密） |
| Users | `GET /users?q=` 模糊搜索 |
| Admin | `GET/POST /admin/users`、`PATCH /admin/users/:id`（超管用户管理：禁用/调角/重置密码，防呆保底超管）、`GET /admin/outbound-emails{,/summary}`（邮件队列） |
| System Settings | `GET/PUT /system-settings`（super_admin，KV 白名单：AI 限流 / 注册开关） |
| Search | `GET /search?q=`（跨项目/工作项/文档/用户全局搜索，带可见性过滤） |
| Uploads | `POST /uploads/image`（Markdown 内联图床）、`GET /uploads/inline/*path`（公开半隐藏）、`GET /uploads/preview/:attachment_id`（附件内联预览） |
| Projects | `GET/POST /projects`、`GET/PATCH/DELETE /projects/:id` |
| Members | `GET/POST /projects/:id/members`、`PATCH/DELETE /projects/:id/members/:user_id` |
| Iterations | `GET/POST /projects/:id/iterations`、`GET/PATCH/DELETE /iterations/:id` |
| Work Items | `GET/POST /projects/:id/work-items`、`GET/PATCH/DELETE /work-items/:id` |
| Documents | `GET/POST /projects/:id/documents`、`GET/PATCH/DELETE /documents/:id`、`GET /documents/:id/revisions`、`GET /document-revisions/:id` |
| Attachments | `GET/POST /attachments?target_type=&target_id=`、`DELETE /attachments/:id`、`GET /attachments/:id/download` |
| Notifications | `GET /notifications`、`GET /notifications/unread-count`、`POST /notifications/read`、`GET /notifications/stream` (SSE) |
| Comments | `GET/POST /comments?target_type=&target_id=`、`PATCH/DELETE /comments/:id`（多态评论 + @ 提及） |
| Test Cases | `GET/POST /projects/:id/test-cases`、`GET/PATCH/DELETE /test-cases/:id` |
| Drawings | `GET/POST /projects/:id/drawings`、`GET/PATCH/DELETE /drawings/:id`、`GET /drawings/:id/revisions` |
| Repos | `GET/POST /projects/:id/repos`、`GET/PATCH/DELETE /repos/:id`、浏览 `/repos/:id/{branches,commits,commits/:sha,tree,blob}` |
| Git Smart HTTP | `/git/:project_key/:repo_slug/{info/refs,git-upload-pack,git-receive-pack}`（PAT basic auth） |
| Git Tokens | `GET/POST /git-tokens`、`DELETE /git-tokens/:id`（PAT 签发/吊销） |
| Pull Requests | `GET/POST /repos/:id/pulls`（PR 挂在仓库下，非项目）、`GET/PATCH /pulls/:id`、`/pulls/:id/{commits,diff,reviews,comments,merge}` |
| AI | `POST /ai/work-item-draft`、`POST /ai/work-item-breakdown`（SSE 流式）、`POST /work-items/batch`（拆解结果批量建子项，上限 50） |
| LLM Admin | `GET/POST /llm/providers`、`PATCH/DELETE /llm/providers/:id`、`POST /llm/providers/:id/test`（免填模型探活）、`GET /llm/providers/:id/models`（拉模型列表）、`GET/POST /llm/models`、`PATCH/DELETE /llm/models/:id`（均 super_admin） |
| Audit | `GET /audit-logs`（操作审计，按 actor/action/target 过滤） |
| Dashboard | `GET /dashboard/{overview,gantt,burndown,bug-trend,velocity}`（带 scope/iteration_id/project_id 参数） |
| Designs | `GET/POST /projects/:id/designs`、`GET/PATCH/DELETE /designs/:id`、`POST/GET /designs/:id/thumbnail`（内置 OpenPencil 设计稿 + 缩略图） |
| References | `GET /projects/:id/mention-search`、`GET /references/resolve`、`GET /references/backlinks`（统一 @ 引用：搜索 / 批量解析 / 反链） |
| AI Proxy | `GET /ai/design-config`、`POST /ai/llm-proxy/*`（设计 AI 透明双协议 LLM 代理网关，配置注入 + 砸 BYO-key） |
| Health | `GET /health` |

### Admin Dashboard

- `src/main.ts` — 挂载 `@/ui`(reka-ui + Tailwind v4 自封装组件库) + Pinia + router
- `src/router/index.ts` — `/auth/*` 公开，其余强制登录；项目内嵌 7 个子路由
- `src/stores/auth.ts` — token 持久化 localStorage(`worksy_token`)
- `src/stores/project.ts` — 当前项目 + 成员 + 迭代缓存
- `src/stores/notification.ts` — SSE 连接（`@microsoft/fetch-event-source` 带 Bearer），未读列表
- `src/api/client.ts` — axios 单例 + 401 自动跳登录

**关键视图**：
- 工作台 `/` — 三大数字 + 分配给我（未完成）+ 最近通知
- 项目 `/projects` — 项目卡片列表 + 新建对话框
- 项目空间 `/projects/:id/{overview,board,list,iterations,test-cases,docs,designs,drawings,code,gantt,members,activity}` — 12 Tab（含代码托管 / 设计 / 画板 / 测试用例 / 审计活动）
- 老板驾驶舱 `/dashboard/{overview,gantt,burndown}` — 跨项目卡片 + 全公司/我经办甘特 + 燃尽与 Bug 趋势
- 系统配置 `/settings/{llm-providers,llm-models,system,users}` — 超管侧栏一级菜单+二级四项：供应商管理 / 模型配置（槽位卡片）/ 参数设置（AI 限流 + 注册开关）/ 用户管理（启停·调角·重置密码·新建）
- 个人设置 `/settings/profile` — 所有用户：头像上传 / 资料编辑 / 自助改密（顶栏头像下拉进入）
- Git 令牌 `/settings/git-tokens` — PAT 签发/吊销（顶栏头像下拉进入）

**通用组件**：
- `WorkItemDialog.vue` — 工作项创建/编辑统一弹窗，Bug 类型自动出 severity / 复现步骤区段，编辑模式自带附件管理
- `NotificationBell.vue` — 顶栏铃铛，未读角标 + 连接状态绿点 + 下拉列表 + 点击跳转

## 设计约定

- 所有业务表统一加 `org_id`（默认 1，多租户预留）+ `created_at` + `updated_at` + `deleted_at`（软删）
- 所有时间字段类型：`DateTime<FixedOffset>`，由 `utils::time::now()` 统一产出（+08:00）
- 状态机一律硬编码字符串（如 `backlog / doing / reviewing / done`），不引入数据库 enum 类型
- 权限分层做在后端：`auth::project_role::ensure_role_in(&db, project_id, &user, &[ROLE_OWNER, ROLE_PM])`，super_admin 自动放行
- 通知事件以"自己改自己不通知"为基本规则；emit 是 fire-and-forget（DB 失败也不影响业务路径）
- 附件物理文件按 `storage/uploads/{yyyy}/{mm}/{uuid}-{filename}` 落盘
- 邮件发送：业务层只往 `outbound_emails` 插数据，Tokio worker 异步扫表（SMTP 未配置时停 pending）
- 全局配置走 `system_settings` KV（key 白名单硬编码）：AI 限流超限返回 429 `TOO_MANY_REQUESTS`；注册开关关闭时 `/auth/register` 返回 403
- 安全基线：CORS 白名单 `ALLOWED_ORIGINS`（生产必设）；inline/preview 响应带 CSP+nosniff；release 构建检测到弱 JWT_SECRET（占位值或 <32 字节）拒绝启动

## 里程碑状态

- ✅ **M0 脚手架** — 目录、依赖、auth、自动建表、登录注册 UI
- ✅ **M1 项目骨架** — projects/members/iterations/work_items/拖拽看板（vuedraggable）
- ✅ **M2 文档与附件** — documents 目录树/revisions/md-editor-v3/multipart 上传下载
- ✅ **M3 通知 + 邮件** — NotifyDispatcher/SSE/outbound_emails/mailer worker/前端铃铛
- ✅ **M4 甘特图 + 驾驶舱** — vue-ganttastic/chart.js/4 个聚合接口/3 个老板视图 + 项目内甘特 Tab
- ✅ **M5 打磨与验收** — 11 条必测路径全过（详见 README）

> 以上 M0~M5 构成首个封版 **v0.1.0**；其后按版本迭代：
> - ✅ **v0.2.0**（iter/1~5）— 测试端建设 + 轻量评审流 + 工作流层级化
> - ✅ **v0.3.0**（iter/6）— Excalidraw 画板集成
> - ✅ **v0.4.0**（iter/7）— 内置 Git Server：仓库托管 + 提交关联 + PR 评审合并
> - ✅ **v0.5.0**（iter/8）— AI 工作项起草（SSE 流式）+ LLM 供应商/模型配置管理
> - ✅ **v0.6.0**（iter/9）— AI 需求拆解（Story→子任务流式拆解+批量创建）+ 系统配置中心（侧栏二级菜单/槽位式模型配置，对齐 amis-ai）
> - ✅ **v0.7.0**（iter/10~11）— AI 限流可配置（system_settings KV）+ 上线就绪：账号生命周期（用户管理/自助改密/头像/注册开关）+ 安全收口（CORS 白名单/SVG-XSS CSP/JWT 弱密钥拒启）+ 部署备份文档
> - ✅ **v0.8.0**（iter/12~17）— 内置 Git Server 对标 GitHub/GitLab/Gitee：UI 可达性收口 + 门面浏览（README/clone/blame/文件历史/行锚点/代码查找）+ PR 改造 + 分支保护治理 + 差异化（compare/导入外部仓库/PR AI 摘要）+ 便利（Release 发布/仓库 watch/单仓代码搜索）
> - ✅ **v1.0.0**（iter/18~19）— 首个正式版：内置 OpenPencil 高保真 AI 设计工具（设计 Tab + 透明双协议 LLM 代理网关 + 持久化桥）+ 文档资料库（多类型文件上传/在线预览）+ 统一 @ 引用系统（需求/任务/Bug/文档/画板/设计/代码/人用 @ 串联，引用索引 + 双向反链 + 被引用通知）
> - ✅ **v1.1.0**（iter/20）— 多租户基础：多组织支持 + 组织成员角色管理（提升/降级）+ 邀请链接替换邀请码 + 注册流程三合一（个人/创建/加入）+ 开放组织发现与加入 + 邀请确认页 + 项目 Key 放宽（支持大小写/数字/减号，2→20 位）+ 表单失焦即时验证 + 密码确认与可见切换

## MVP 显式不做

实时多人协作编辑、工作流可配置、自定义字段、SSO/LDAP、钉钉/飞书集成、多租户 UI、移动端 App、报表导出。

## 生产服务器

| 项目 | 详情 |
|------|------|
| **IP** | `192.168.110.70` |
| **SSH 端口** | `22` |
| **用户名** | `tighnari` |
| **密码** | `qwer1234` |
| **Web 地址** | `http://192.168.110.70:8090` |
| **部署目录** | `~/worksy/` |
| **日志** | `/tmp/worksy.log` |

服务器环境：Ubuntu 22.04 LTS (GLIBC 2.35)，需用 **musl 静态编译** 解决 GLIBC 版本差异。

### 依赖工具

本地需安装 `sshpass` + `musl-tools`，并添加 Rust musl target：

```bash
sudo apt-get install -y sshpass musl-tools
rustup target add x86_64-unknown-linux-musl
```

### 部署流程（三步走）

部署前需先完成发版流程（在 `release` 分支提交并三分支同步 + 打 tag）。

#### 1. 构建三件套

```bash
# Backend（musl 静态链接，适配服务器 GLIBC 2.35）
cd backend
cargo build --release --target x86_64-unknown-linux-musl

# Admin 前端
cd apps/admin
pnpm build

# Excalidraw 画板子应用（依赖很少变动，无改动可跳过）
cd apps/excalidraw
pnpm build
```

#### 2. 上传

```bash
# 停旧服务
sshpass -p 'qwer1234' ssh -o StrictHostKeyChecking=no tighnari@192.168.110.70 \
  'pkill worksy-backend 2>/dev/null; sleep 1'

# 上传二进制（仅 backend 改动时）
sshpass -p 'qwer1234' scp -o StrictHostKeyChecking=no \
  backend/target/x86_64-unknown-linux-musl/release/worksy-backend \
  tighnari@192.168.110.70:~/worksy/

# 上传 admin dist
sshpass -p 'qwer1234' scp -o StrictHostKeyChecking=no -r \
  apps/admin/dist/* tighnari@192.168.110.70:~/worksy/admin-dist/

# 上传 excalidraw dist（有改动时）
sshpass -p 'qwer1234' scp -o StrictHostKeyChecking=no -r \
  apps/excalidraw/dist/* tighnari@192.168.110.70:~/worksy/excalidraw-dist/
```

#### 3. 启动 + 验证

```bash
# 启动
sshpass -p 'qwer1234' ssh -o StrictHostKeyChecking=no tighnari@192.168.110.70 \
  'cd ~/worksy && chmod +x worksy-backend && nohup ./worksy-backend > /tmp/worksy.log 2>&1 &'

# 等待启动（约 8-10s），验证
sleep 10
curl http://192.168.110.70:8090/api/health
# 预期: {"service":"worksy-backend","status":"ok"}
```

### 首次部署注意事项

- 服务器上需提前 `docker compose up -d` 启动 PostgreSQL（端口 5434）
- 首次需手动创建 `.env`（hook 拦截 `.env` 操作）——内容可参照本地 `.env.example`，关键差异：`STATIC_DIR=./admin-dist`、`EXCALIDRAW_STATIC_DIR=./excalidraw-dist`
- 首次需注册 boss 超管并通过 SQL 提权：`docker exec worksy-postgres psql -U worksy -d worksy -c "UPDATE users SET system_role = 'super_admin' WHERE username = 'boss'"`
- 服务器 GLIBC 2.35，**必须用 musl 静态编译**，否则启动报 `GLIBC_2.39 not found`

### 常用运维命令

```bash
# 看日志
sshpass -p 'qwer1234' ssh tighnari@192.168.110.70 'tail -30 /tmp/worksy.log'

# 查看服务状态
sshpass -p 'qwer1234' ssh tighnari@192.168.110.70 'ps aux | grep worksy-backend | grep -v grep'

# 查看 PG 状态
sshpass -p 'qwer1234' ssh tighnari@192.168.110.70 'docker ps --filter name=worksy-postgres'

# 数据库直连
sshpass -p 'qwer1234' ssh tighnari@192.168.110.70 'docker exec -it worksy-postgres psql -U worksy -d worksy'

# 重启服务
sshpass -p 'qwer1234' ssh tighnari@192.168.110.70 'pkill worksy-backend; sleep 2; cd ~/worksy && nohup ./worksy-backend > /tmp/worksy.log 2>&1 &'
```
