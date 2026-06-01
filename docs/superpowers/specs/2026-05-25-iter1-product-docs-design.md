# iter/1 设计稿 — 产品文档能力增强

**版本**: v0.1 · **日期**: 2026-05-25 · **分支**: `iter/1` · **范围**: v0.1.0 之后的第一期迭代

---

## 0. 背景

v0.1.0 已封版,后续路线图共 6 条方向。第一期 (iter/1) 聚焦 **#1 产品文档能力增强**,#2 测试端推到 iter/2(原因见 §6 节奏共识)。

边界明确:**不在 documents / RichEditor 上深耕**,而是另起一套产品文档子系统,与现有 documents 共存。

## 1. 范围

iter/1 交付以下四件套(均围绕"产品文档"):

| # | 模块 | 一句话 |
|---|---|---|
| 1.1 | 「产品需求」实体 | 独立于 Story 的产品需求实体,5 态状态机,与 Story 多对多软耦合 |
| 1.2 | 项目级「产品 Wiki」 | 固定骨架 5 页,顺序不可变,只编辑内容 |
| 1.3 | 评审/审批流 | 围绕需求实体的评审动作时间线 + 决议(批准/驳回) |
| 1.4 | 文件上传 + 浏览器原生预览 | 图片/PDF/视频/音频/文本 5 类格式,Office 仅上传不预览 |

**不在本期**: Story 自身字段升级 / Bug 状态机改造 / 测试用例 / Office 文档转换 / 多人会签 / 自定义 Wiki 模板

## 2. 数据模型

### 2.1 新建表

#### `requirements` — 产品需求实体

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| org_id | BIGINT NOT NULL DEFAULT 1 | 多租户预留 |
| project_id | BIGINT NOT NULL | FK projects |
| key | VARCHAR UNIQUE NOT NULL | `REQ-N`,事务内 `projects.next_requirement_seq` +1 |
| title | VARCHAR NOT NULL | |
| content | TEXT | Markdown 正文 |
| status | VARCHAR NOT NULL DEFAULT 'draft' | `draft \| reviewing \| approved \| rejected \| archived` |
| priority | VARCHAR | `p0 \| p1 \| p2 \| p3`,默认 p2 |
| author_id | BIGINT NOT NULL | FK users |
| extras | JSONB | 预留,例如收益/影响范围 |
| created_at / updated_at / deleted_at | TIMESTAMPTZ | 标准三件套 |

索引: `(project_id, status, deleted_at)`、`key` unique

`projects` 表加列 `next_requirement_seq BIGINT NOT NULL DEFAULT 1`,事务原子 +1(对齐既有 `next_work_item_seq` 模式)。

#### `requirement_reviews` — 评审动作时间线

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| requirement_id | BIGINT NOT NULL | FK requirements |
| actor_id | BIGINT NOT NULL | FK users |
| action | VARCHAR NOT NULL | `submit \| approve \| reject \| archive \| reopen` |
| reason | TEXT | reject/reopen 时建议填写 |
| created_at | TIMESTAMPTZ NOT NULL | |

索引: `(requirement_id, created_at)`

#### `requirement_revisions` — 版本快照(可选预留)

仿 `document_revisions`,本期只建表 + 提供"显式快照"接口,UI 不强提示,留给 iter/N 再丰富。

#### `requirement_story_links` — 需求 ↔ Story 多对多

| 列 | 类型 | 说明 |
|---|---|---|
| requirement_id | BIGINT NOT NULL | FK requirements |
| work_item_id | BIGINT NOT NULL | FK work_items,**仅允许 type='story'** |
| linked_by | BIGINT NOT NULL | |
| created_at | TIMESTAMPTZ NOT NULL | |

复合主键 `(requirement_id, work_item_id)`,索引 `(work_item_id)` 便于反向查询。
插入时后端校验 `work_items.type='story'`,否则 400。

#### `wiki_pages` — 项目级产品 Wiki 固定 5 页

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGSERIAL PK | |
| project_id | BIGINT NOT NULL | FK projects |
| slug | VARCHAR NOT NULL | 5 种枚举:`vision / personas / feature-matrix / roadmap / competitive` |
| title | VARCHAR NOT NULL | UI 默认显示中文,可改 |
| content | TEXT | Markdown |
| updated_by | BIGINT | |
| updated_at | TIMESTAMPTZ NOT NULL | |
| created_at | TIMESTAMPTZ NOT NULL | |

复合 unique `(project_id, slug)`。无软删 — 这 5 页是项目级单例,只编辑不删除。

**lazy-init 策略**:首次访问项目 wiki 时,后端检查这 5 个 slug,缺失的按骨架插入空内容。

### 2.2 复用扩展

#### `attachments` — 通用附件表扩展

现有 `target_type` 是 `work_item | document`。本期增加 `requirement | wiki_page` 两种取值。附件物理存储路径继续走当前的本地分层目录(`storage/uploads/yyyy/mm/{uuid}-{name}`)。

### 2.3 迁移策略

- 全部走 `bootstrap::ensure_schema` 的 `IF NOT EXISTS` 风格,**不需要破坏性 ALTER**
- 不涉及现有数据迁移(纯新增)
- bootstrap 自动为已存在的项目按需 lazy-init wiki_pages(可选,也可惰性在 API 调用时按需建)

## 3. 状态机

```
              ┌──────────────────────────────────────────┐
              │                                          │
              ▼                                          │
       ┌──────────┐    submit       ┌──────────────┐    │
       │  draft   │ ───────────────▶│  reviewing   │    │
       └──────────┘                 └──────────────┘    │
              ▲                       │         │       │
              │                  approve     reject     │
              │                       │         │       │
              │                       ▼         ▼       │
              │             ┌────────────┐  ┌──────────┐│
              │             │  approved  │  │ rejected ││
              │             └────────────┘  └──────────┘│
              │                   │              │      │
              │                archive        reopen    │
              │                   │              │      │
              │                   ▼              │      │
              │             ┌────────────┐       │      │
              │             │  archived  │       │      │
              │             └────────────┘       │      │
              │                   │              │      │
              └────── reopen ─────┴──────────────┘      │
                                                        │
                       (reopen 把 rejected / archived 都拉回 draft)
```

非法迁移由后端统一拒绝并返回 `ApiError::Conflict` `{"code":"invalid_transition", ...}`。

## 4. 权限

延续既有 `auth::project_role::ensure_role_in(...)` 风格。`super_admin` 自动放行。

| 动作 | 允许角色 |
|---|---|
| 创建/编辑需求(draft 阶段) | `owner` / `pm` / `po` |
| 编辑需求(reviewing 之后) | `owner` / `pm`(po 不能改正文,但可评论;approved/archived 状态下默认锁正文) |
| 删除(软删) | `owner` / `pm` |
| `submit` / `reopen` | `owner` / `pm` / `po` |
| `approve` / `reject` | **仅 `owner` / `pm`** —— PO 是写需求的人,不当自己的评审人 |
| `archive` | `owner` / `pm` |
| 创建/解除 Story 关联 | `owner` / `pm` / `po`(谁负责需求谁挂) |
| 编辑 Wiki 页 | `owner` / `pm` / `po` |
| 读取(列表/详情/Wiki) | 项目所有成员 |
| 通用文件上传 | 项目所有成员(写权限的页面才暴露入口) |

## 5. API 蓝图

前缀统一 `/api`。响应均沿用现有 `ApiError` 统一错误格式。

```
# 需求 CRUD
POST   /projects/:id/requirements                  创建(默认 draft)
GET    /projects/:id/requirements?status=&q=&page= 列表筛选(状态/关键字/分页)
GET    /requirements/:id                           详情(含 reviews 列表 + links 列表 + attachments)
PATCH  /requirements/:id                           改字段(title / content / priority / extras)
DELETE /requirements/:id                           软删

# 状态机迁移
POST   /requirements/:id/submit                    draft → reviewing
POST   /requirements/:id/approve                   reviewing → approved
POST   /requirements/:id/reject                    reviewing → rejected     body: { reason }
POST   /requirements/:id/archive                   approved → archived
POST   /requirements/:id/reopen                    rejected | archived → draft

# 关联 Story(多对多)
POST   /requirements/:id/links                     body: { work_item_id }   仅允许 work_item.type='story'
DELETE /requirements/:id/links/:work_item_id

# 评审时间线(GET 已在详情里;独立 endpoint 备用)
GET    /requirements/:id/reviews

# 项目 Wiki
GET    /projects/:id/wiki/pages                    拿 5 页(缺失按骨架 lazy-init)
PATCH  /projects/:id/wiki/pages/:slug              改单页 (body: { title?, content })

# 文件预览(上传统一复用既有 attachments 通道,不另起 endpoint)
GET    /uploads/preview/:attachment_id             流式返回原始文件(供 <img>/<embed>/<video>/<audio> 直接吃)
                                                   响应头: Content-Type=<原 MIME>, X-Frame-Options=SAMEORIGIN, Cache-Control=private

# 现有附件通道扩展(不新增 endpoint,内部行为升级)
POST   /attachments?target_type=&target_id=        target_type 新增允许 `requirement | wiki_page` 两种取值
                                                   内部统一加: MIME 嗅探(magic bytes) + 后缀黑名单 + 单文件 ≤ 50MB
                                                   现有图片 inline 通道 POST /uploads/image 保留不变(供 RichEditor 粘贴用)
```

**MIME 黑名单**(上传时拒绝): `application/x-msdownload`, `application/x-sh`, `text/javascript`, `application/javascript`, `application/x-executable`, `*.exe / *.sh / *.bat / *.ps1 / *.dll / *.so` 后缀

**单文件大小上限**: 默认 50 MB,通过环境变量 `WORKSY_UPLOAD_MAX_MB` 覆盖

## 6. 前端蓝图

### 6.1 路由

```
/projects/:id/requirements           (新 Tab) 产品需求列表
/projects/:id/requirements/:reqId    (新 子路由)产品需求详情
/projects/:id/wiki                   (新 Tab)项目 Wiki(默认 vision 页)
/projects/:id/wiki/:slug             (新 子路由)某一页 Wiki
```

### 6.2 产品需求模块

- **列表页**:筛选(status 多选 / 关键字 / 优先级)/ 状态徽章 / 关联 Story 数 / 作者头像 / 更新时间
- **详情页**(分三段):
  - 正文(RichEditor 编辑模式,根据权限 + 状态自动只读)
  - 评审时间线(submit/approve/reject/archive/reopen 全列,带 actor、时间、reason)
  - 关联 Story 区段(可搜索本项目 Story 一键挂载/解除)
  - 附件区段(走 PreviewDialog)
- **状态操作栏**:根据当前 status + 当前用户权限,智能渲染按钮("提交评审" / "批准" / "驳回" / "归档" / "重启")
- **新建对话框**:`RequirementDialog.vue`,与既有 `WorkItemDialog` 风格对齐

### 6.3 Wiki 模块

- 左侧固定 5 页导航(图标 + 中文标题 + "最近编辑于...")
- 右侧 RichEditor 即编即存(失焦或显式保存按钮触发 PATCH)
- 顶部条:页面标题(可改)+ updated_by + updated_at
- 无搜索 / 无目录树 — 故意刻意保持轻

### 6.4 PreviewDialog 通用组件

`apps/admin/src/components/preview/PreviewDialog.vue`:

| MIME | 渲染策略 |
|---|---|
| image/* | `<img>` 居中 + 适应窗口 + 缩放 |
| application/pdf | `<embed type=application/pdf>` 或 `<iframe>` 兜底 |
| video/* | `<video controls>` |
| audio/* | `<audio controls>` |
| text/* / application/json / application/x-yaml | `<pre>` + 简单 mono 字体 |
| 其它 | 显示"该格式暂不预览,点击下载"按钮 |

Safari 上 PDF `<embed>` 可能失败,降级为"下载"按钮。

### 6.5 既有视图小改

- `WorkItemDialog`(Story 类型):新增"被需求关联"只读区段(列出哪些 REQ-N 挂着该 Story)
- 顶部 NotificationBell:产品需求评审动作触发通知(submit/approve/reject 三种)

## 7. 通知

复用现有 `NotifyDispatcher`,新增事件类型:

| 事件 | 触发 | 接收人 |
|---|---|---|
| `requirement.submitted` | POST /submit | 项目所有 `owner` + `pm`(评审人) |
| `requirement.approved` | POST /approve | 需求作者 + 已关联 Story 的负责人 |
| `requirement.rejected` | POST /reject | 需求作者 |
| `requirement.archived` | POST /archive | 需求作者 + Story 负责人 |
| `requirement.story_linked` | POST /links | 被挂 Story 的负责人 |

遵守既有"自己改自己不通知"规则。

## 8. 测试要点

- **状态机迁移**: 每个 transition 正/反路径(包含非法迁移返回 409)
- **多对多关联**: Story 软删时,后端查询应过滤掉死链;非 story 类型挂载应 400
- **Wiki lazy-init**: 已有项目首次访问应"恰好建 5 行";后续访问不重复插入
- **附件 MIME 黑名单**: 上传 `.sh` / `.exe` 应被拒(test 用魔数 + 扩展名双重验)
- **大文件上限**: > 50MB 应被拒
- **权限**: po 调 `/approve` 应 403;非项目成员调任何接口应 403
- **删除级联(软删)**: requirement 软删后,reviews/links/attachments 都应不可见,但物理记录保留

## 9. iter/2 预告与"接口预留"

iter/2 做测试端三件套(测试用例 / 测试 run / Bug 状态机改造),iter/1 在数据/接口/UI 层留好"无破坏接口":

| iter/2 项 | iter/1 留的接口 |
|---|---|
| 测试用例与 Story 关联 | requirement_story_links 表结构是模板,iter/2 加 test_case_story_links 仿照即可 |
| Bug 专属状态机 | iter/1 不动 work_items 的 status 字段;Bug 仍走通用 status,iter/2 引入 bug-only status 列 |
| 测试用例附件 | attachments target_type 已是开放枚举,iter/2 加 `test_case` 即可 |
| 测试 run 失败 → 创 Bug | iter/1 不做,但 attachments 与 work_items 都已可挂接 |

## 10. 风险与权衡

| 风险 | 处理 |
|---|---|
| `requirements` 与 `documents` 概念冲突 | UI 各起入口,语义明确隔离;documents 是"通用知识库",requirements 是"产品需求实体" |
| Wiki 固定 5 页过死 | 接受 — 想加第 6 页需改代码常量,YAGNI 原则,本期不做扩展点 |
| PDF/视频跨浏览器兼容差 | 接受 — Safari 上 PDF 用 `<iframe>` 兜底,失败提示"下载" |
| 评审并发 | 不加锁,最后写入为准。实际并发概率极低 |
| 通用文件上传安全 | MIME 嗅探(magic bytes) + 后缀黑名单 + 大小上限三道闸 |

## 11. 验收清单(M1 ready 标准)

- [ ] 11 张表 → 16 张表(+5),`bootstrap::ensure_schema` 一次启动建齐
- [ ] 全套 5 态状态机,正反路径都测过
- [ ] 至少 2 个 demo 需求 + 5 页 Wiki 内容由 `scripts/seed-demo.py` 填出
- [ ] 前端 2 个新 Tab(requirements / wiki)路由 + 子路由全通
- [ ] PreviewDialog 通过 5 类 MIME 实测(各上传一个样本验证)
- [ ] 通知中心能收到 5 种 requirement.* 事件
- [ ] `cargo check` & `pnpm type-check` 全绿
- [ ] 验收路径手测 11 条(对齐 v0.1.0 既有验收节奏)

---

**审阅状态**: 待用户验收 spec 文件后,进入 writing-plans 阶段拆步骤实施。
