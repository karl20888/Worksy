# Worksy

> 给小团队的敏捷协作工作台 · 项目 / 迭代 / 需求 / 任务 / Bug / 知识库 / 通知 / 甘特图 / 代码托管 一站搞定

零外部中间件依赖：单 Rust 进程 + 单 PostgreSQL 即可跑通。

## 技术栈

| 层 | 技术 |
|---|---|
| 后端 | Rust 1.80+ · Axum 0.7 · SeaORM 0.12 · PostgreSQL 16 |
| 后台任务 | Tokio（无独立 worker 进程） |
| 通知 | SSE 长连接 + DB 持久化（`broadcast::Sender` 内存广播） |
| 邮件 | `outbound_emails` 出站表 + Tokio 扫表 worker + lettre SMTP + 指数退避 |
| 前端 | Vue 3.5 · Vite 5 · reka-ui + Tailwind v4（@/ui 自封装） · Pinia 2 · vue-router 4 · TypeScript 5 |
| 富文本 | md-editor-v3 |
| 甘特图 | vue-ganttastic 2 |
| 图表 | chart.js 4 + vue-chartjs 5 |
| SSE 客户端 | @microsoft/fetch-event-source（支持 Bearer 头） |
| 拖拽看板 | vuedraggable 4 |

## 功能模块

| 模块 | 主要能力 |
|---|---|
| 👤 账号与权限 | 注册（超管可关闭开关）/ JWT 登录 / 个人设置（头像·资料·自助改密）/ 超管用户管理（启停·调角·重置密码·新建）；项目角色 Owner / PM / Dev / QA / PO / Guest |
| 📋 项目管理 | 项目 CRUD（key 唯一）/ 成员管理 / 迭代 CRUD / 工作项（需求/任务/Bug）/ 拖拽看板 / 列表筛选 |
| 📚 文档与附件 | 文档目录树 + Markdown 编辑 / 显式版本快照 / 历史预览与回灌 / 工作项与文档附件上传下载 |
| 🔔 通知与邮件 | SSE 实时推送 / 站内通知中心 / 出站邮件队列（pending / sent / failed / dead）/ 指数退避重试 |
| 📊 老板驾驶舱 | 跨项目卡片 / 全公司或个人甘特图 / 迭代燃尽 / 30 天 Bug 趋势 / 项目内甘特 Tab / 审计时间线 |
| 🤖 AI 辅助 | 工作项智能起草（一句话→流式生成结构化草稿填表）/ 需求拆解（Story→子任务流式拆解+批量创建）/ 每用户限流可配置；LLM 供应商/模型可配置（双协议 openai/anthropic，可纯本地 Ollama） |
| 🔀 代码托管 | 内置 Git 仓库（HTTP smart protocol + PAT 鉴权）/ 代码浏览（分支·提交·diff）/ 提交关联工作项 / Pull Request 评审与合并 |

## 快速开始

### 环境要求

- Rust 1.80+
- Node.js 20+ / pnpm 9+
- Docker（用于跑本地 PostgreSQL；也可换成已有 PG）

### 1. 启动 PostgreSQL

```bash
docker compose up -d
```

监听本机 `5434` 端口（避开常见的 5432/5433 冲突），用户名/密码/库名都是 `worksy`。

### 2. 启动后端

```bash
cd backend
cp .env.example .env       # 默认配置已对齐 docker-compose
cargo run
```

期望输出：
```
worksy backend booting on 0.0.0.0:8080
mailer worker started: interval=5s batch=20 max_attempts=5 smtp_enabled=false
listening on http://0.0.0.0:8080
```

`GET /api/health` → `{"service":"worksy-backend","status":"ok"}` 即就绪。

### 3. 启动前端

```bash
cd apps/admin
pnpm install               # 首次
pnpm dev
```

打开 [http://localhost:5173](http://localhost:5173)：

- 后端启动时已自动创建超管 **boss / boss123**（仅本地演示，生产请第一时间改密）
- 用 boss 登录，或点"立即注册"自助注册成普通成员（超管可在参数设置里关闭注册）
- 登录成功后进入工作台

## 目录速览

```
working/
├── backend/                          后端
│   ├── Cargo.toml
│   ├── .env.example
│   └── src/
│       ├── main.rs                   入口（启动 worker + 挂载路由）
│       ├── config.rs                 env → Config
│       ├── db.rs                     SeaORM 连接池
│       ├── state.rs                  AppState
│       ├── error.rs                  统一 ApiError
│       ├── bootstrap.rs              建表 + 种子 + 上传目录
│       ├── auth/                     JWT / bcrypt / 中间件 / 项目角色
│       ├── entity/                   SeaORM 实体 (27 张表)
│       ├── handlers/                 HTTP 处理器
│       ├── services/                 notify / audit / git_* / rate_limit / llm_client
│       ├── workers/mailer.rs         邮件 worker
│       └── utils/time.rs             时区工具
├── apps/admin/                       管理后台
│   └── src/
│       ├── main.ts
│       ├── router/                   路由 + 守卫
│       ├── stores/                   Pinia (auth / project / notification)
│       ├── api/                      axios + 端点封装
│       ├── components/
│       │   ├── WorkItemDialog.vue    工作项创建/编辑（含附件）
│       │   └── NotificationBell.vue  顶栏铃铛
│       ├── layouts/                  AuthLayout / DefaultLayout
│       └── views/
│           ├── auth/                 Login / Register
│           ├── workspace/Index.vue   工作台
│           ├── project/              11 Tab（概览/看板/列表/迭代/测试用例/文档/画板/代码/甘特/成员/活动）
│           ├── dashboard/            老板驾驶舱（概览/甘特/燃尽/速率/审计/邮件队列）
│           ├── settings/             个人设置 / Git 令牌 / LLM 供应商 / 模型配置 / 参数设置
│           └── admin/                用户管理（super_admin）
├── docker-compose.yml                PostgreSQL 5434
├── CLAUDE.md                         给 Claude Code 的项目说明
└── README.md
```

## 端到端验收（M5 时代 11 条必测路径）

启动后端 + 前端，按以下脚本式手动流程逐项触摸（写于 v0.1.0，注册逻辑已按 v0.7.0 更新）：

1. 用 bootstrap 超管 `boss / boss123` 登录
2. 注册一位新账号 → 普通 `member`
3. boss 创建项目（key 如 `TEST`），邀请新账号为 `Dev`
4. 项目下新建迭代（5 天）
5. 在迭代里建 3 条工作项：需求 / 任务 / Bug，全分配给 `Dev`
6. 切换 `Dev`：工作台首页应看到 3 条 / 铃铛角标 +3
7. 后端 `outbound_emails` 应有 3 条 `pending`（无 SMTP 时停在 pending 即可）
8. `Dev` 把任务拖到 `doing`，再到 `done`（看板拖拽）
9. 进入"老板驾驶舱"：项目卡显示 1/3 完成、甘特图显示 3 条、燃尽图显示折线
10. 在文档目录新建文件夹 → 子文档 → 写 Markdown → 另存为 v2
11. 在工作项编辑窗 → 滚到「附件」→ 拖文件上去 → 下载验证

详细自动化脚本会同时校验 `notifications` / `outbound_emails` / `documents` / `attachments` 表的最终状态。

## 里程碑节奏

| 里程碑 | 状态 | 范围 |
|---|---|---|
| M0 脚手架 | ✅ | 目录、依赖、auth、自动建表、登录/注册 UI |
| M1 项目骨架 | ✅ | 项目 / 成员 / 迭代 / 工作项 / 看板拖拽 |
| M2 文档与附件 | ✅ | 文档树 + Markdown 编辑器 + 附件上传 + 版本快照 |
| M3 通知 + 邮件 | ✅ | NotifyDispatcher + SSE + outbound_emails + mailer worker |
| M4 甘特图 + 驾驶舱 | ✅ | vue-ganttastic + 老板视图 + 燃尽图 + 项目甘特 |
| M5 打磨 + 端到端验证 | ✅ | 11 条必测路径全过 + 文档收口 |
| **v0.1.0 封版** | ✅ | 以上 M0~M5 构成首个正式版本 |
| v0.2.0 | ✅ | 测试端建设 + 轻量评审流 + 工作流层级化（iter/1~5） |
| v0.3.0 | ✅ | Excalidraw 画板集成（iter/6） |
| v0.4.0 | ✅ | 内置 Git Server：仓库托管 + 提交关联 + PR 评审合并（iter/7） |
| v0.5.0 | ✅ | AI 工作项起草 + LLM 供应商/模型配置管理（iter/8） |
| v0.6.0 | ✅ | AI 需求拆解 + 批量建子项 + 系统配置中心（iter/9） |
| v0.7.0 | ✅ | AI 限流可配置 + 账号生命周期（用户管理/改密/头像/注册开关）+ 安全收口 + 部署文档（iter/10~11） |

详细设计：`/home/karl/.claude/plans/bug-toasty-iverson.md`

## 生产部署

生产环境的 .env 清单（JWT_SECRET / ALLOWED_ORIGINS 等）、两种部署形态（单进程 STATIC_DIR / nginx 反代）、**三处持久化数据**（PostgreSQL + `storage/uploads/` + `storage/repos/` 裸仓库）的备份恢复与上线检查清单，见 **[docs/DEPLOYMENT.md](docs/DEPLOYMENT.md)**。

## 显式不做（MVP 边界）

- 实时多人协作编辑（OT/CRDT）
- 工作流自定义（状态机硬编码）
- 自定义字段 / 自定义工作项类型
- 钉钉/飞书/企微集成
- 多租户管理 UI（DB 预留 `org_id`，但不暴露切换）
- 移动端 App（仅响应式 Web）
- 报表导出（Excel / PDF）
- SSO / LDAP
- 忘记密码邮件自助重置（自助改密 + 超管重置已覆盖；邮件链路留待需要时再加）

## 设计要点 cheatsheet

- 工作项编号原子：事务内 `UPDATE projects SET next_work_item_seq = +1` + 拼 `KEY-N`
- 拖拽看板：vuedraggable 乐观更新，PATCH 失败时整张刷新回滚
- SSE 客户端：原生 `EventSource` 不支持 Authorization 头，所以选 `@microsoft/fetch-event-source`
- 邮件 worker：扫 `pending AND next_retry_at <= now()`，失败时 `status=failed` 然后回写 `pending` 等下一轮调度
- 通知三件套：`emit()` 一次性完成 DB 入库 + 邮件出站 + 内存广播；无订阅者时静默丢
- 甘特行分组动态化：org/project scope 按经办人分行；user scope 按项目分行
- 燃尽近似算法：`status=done` 的工作项以 `updated_at` 为完成时间累加（事件日志缺位下的折中）

## License

MIT
