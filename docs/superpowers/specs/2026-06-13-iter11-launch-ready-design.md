# iter/11 设计：上线就绪（账号生命周期 + 安全收口 + 文档追平）

> 2026-06-13 · 由 21-agent 竣工验收（26 条确认发现）驱动立项，三个产品决策已由用户拍板。

## 背景与目标

v0.6.0 后系统功能面完整、代码硬信号全绿，但验收确认三块缺口集中在"上线就绪"维度：

1. **账号生命周期空白**：无用户管理、无改密码链路、注册无开关、资料不可改、avatar_url 死字段
2. **安全收口 4 件**：CORS permissive、SVG 存储型 XSS 链、JWT 弱占位值无检测、首位注册者自动超管的抢注窗口
3. **文档落后**：CLAUDE.md/README 停在 iter/9 之前的多处事实错误，部署/备份文档为零

iter/11 目标：补齐以上三块，完工后 ff 回 dev 封 **v0.7.0**。

## 已拍板的产品决策

| 决策点 | 结论 |
|---|---|
| 密码链路 | 自助改密（验旧密码）+ 超管重置；**不做**忘记密码邮件链（不依赖 SMTP） |
| 个人资料 | display_name / email / 头像 全开放编辑；头像复用 `POST /uploads/image` 基建 |
| 注册开关 | `registration_enabled` 落 system_settings，**默认开**；生产文档提醒关闭；用户管理页提供「新建用户」兜底 |

## 1. 账号生命周期

### 1.1 后端接口（5 个新增）

| 接口 | 权限 | 说明 |
|---|---|---|
| `PATCH /auth/me` | 登录用户 | 改 display_name / email / avatar_url；email 改动时查重（复用注册查重逻辑，排除自身）；字段全部可选，至少传一个 |
| `POST /auth/me/password` | 登录用户 | `{ old_password, new_password }`；验旧密码失败 401，新密码长度 ≥6（对齐注册校验）；成功后重哈希落库 |
| `GET /admin/users` | super_admin | 分页（page/per_page，默认 20）+ `q` 模糊搜索（username/display_name/email）+ `is_active` 过滤；返回不含 password_hash |
| `POST /admin/users` | super_admin | 建用户：username/email/display_name/password/system_role；查重与校验对齐注册；注册关闭时超管仍可拉人 |
| `PATCH /admin/users/:id` | super_admin | 三合一：`is_active`（禁用/启用）、`system_role`（member/super_admin）、`new_password`（管理员重置）；字段全可选 |

**防呆规则**（在 `PATCH /admin/users/:id` 强制）：
- 超管不能禁用自己、不能给自己降级（按 token 里的 user_id 对比目标 id）
- 任何操作后系统必须仍有 ≥1 个 `is_active=true` 且未软删的 super_admin，否则 409

**配套改动**：
- 移除 [auth.rs](../../../backend/src/handlers/auth.rs) "首位用户自动 super_admin" 逻辑（bootstrap 已种 boss 超管，该逻辑只剩抢注风险），注册一律 member
- 注册 handler 头部读取 `registration_enabled`（无记录时默认 true），为 false 时返回 403 `REGISTRATION_DISABLED`
- [system_settings.rs](../../../backend/src/handlers/system_settings.rs) 白名单新增 `registration_enabled`（"true"/"false" 字符串，校验仅允许这两个值）
- **不做删除用户**：软删会让工作项/评论归属悬空，禁用即等效

### 1.2 前端

| 页面/组件 | 路由 | 说明 |
|---|---|---|
| 个人设置页 | `/settings/profile`（所有登录用户） | 三卡片：头像（上传预览，复用 uploads/image）、基本资料（display_name/email）、修改密码（旧+新+确认）；顶栏用户下拉「退出登录」上方加「个人设置」入口 |
| 用户管理页 | `/settings/users`（requiresSuperAdmin） | 表格列：头像/用户名/显示名/邮箱/系统角色/状态/最后登录；工具栏：搜索框 + 「新建用户」按钮；行操作：禁用/启用、设为超管/取消超管、重置密码（弹窗输新密码）；组件放 `views/admin/UserManagement.vue`（填上现有空目录） |
| 注册开关卡片 | 参数设置页 `/settings/system` 内 | 对齐现有 AI 限流卡片模式：开关 + 说明 + dirty 才可保存 |
| UserAvatar 组件 | `@/ui` 共享组件 | props: `name` / `avatarUrl` / `size`；有图显图、无图首字母圆圈（保留现有配色逻辑）；替换顶栏、成员列表、评论区、项目概览等处的散装首字母写法 |

侧栏「系统配置」children 增第四项「用户管理」→ `/settings/users`。

## 2. 安全收口

| 项 | 方案 |
|---|---|
| CORS | `Config` 增 `allowed_origins: Option<Vec<String>>`（env `ALLOWED_ORIGINS` 逗号分隔）；未设置 → 维持 `CorsLayer::permissive()`（开发体验）；设置 → 白名单 origin + 常规方法/头。部署文档列为生产必设项 |
| SVG XSS | `serve_inline_image` / `preview_attachment` 响应统一加 `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'` + `X-Content-Type-Options: nosniff`；保留 SVG 上传白名单（`<img>` 引用本不执行脚本，直开 URL 的脚本被 CSP 拦截） |
| JWT 占位值 | 启动时（Config::from_env）检测 `JWT_SECRET` 等于 `please-change-me-in-production` 或长度 <32 字节：**release 构建（`#[cfg(not(debug_assertions))]`）直接报错拒启；debug 构建打 error 级大字警告**继续跑 |
| 抢注窗口 | 随 1.1 的"移除首位超管逻辑 + 注册开关"自然关闭，无独立改动 |

## 3. 文档追平

| 文件 | 改动 |
|---|---|
| CLAUDE.md | 26→27 张表补 `system_settings` 条目；接口表修 PR 路径（实际 `/repos/:id/pulls`）、补 Repos 的 PATCH；补漏记接口（`/system-settings`、`/search`、`/admin/outbound-emails`、`/uploads/*` 三件套、本轮 `/auth/me` 系与 `/admin/users` 系）；关键视图补参数设置/用户管理/个人设置/git-tokens；里程碑加 v0.7.0（iter/10 限流 + iter/11 本轮） |
| README.md | "11 张表"→27、"7 Tab"→11、AI 行补需求拆解+限流、修"M5 通过 18 项"与正文 11 条的矛盾、加 DEPLOYMENT.md 链接 |
| docs/DEPLOYMENT.md（新增） | 生产 .env 清单（JWT_SECRET 强随机 / ALLOWED_ORIGINS / SMTP 可选）；前端 `pnpm build` + 反代或 STATIC_DIR 同域部署；**三处持久化数据备份恢复**：pg_dump + `storage/uploads/` + `storage/repos/`（含 cron 示例与恢复步骤）；上线检查清单（关闭注册、改 boss 密码、设 CORS、确认 JWT_SECRET） |

## 4. 测试

- 新接口全部带单测：profile 更新（email 查重/排除自身）、改密（旧密码错/新密码弱）、admin users 防呆矩阵（动自己/最后一个超管）、注册开关门控（关→403、超管建用户不受限）
- 现有 71 个测试保持绿；验证用 `cargo test --lib`（避免 git_smart_http 经 dotenv 连 dev 库）
- 前端 `pnpm type-check` + `pnpm lint` 全绿；浏览器手测路径列入收尾验收

## 5. 明确不做（本轮边界）

忘记密码邮件链、通知偏好开关、删除用户、邀请码、llm_providers.api_key 落库加密（DEPLOYMENT.md 备份章节注明明文风险）、前端测试基建（与 api_key 加密同列下轮候选）。

## 6. 施工流程

1. 工作区现存的侧栏动画改动（验收确认成品）先在 dev 单独 commit
2. `git checkout -b iter/11 dev`，小步提交（feat/fix/docs(iter/11) 前缀）
3. 顺序：后端（注册开关→auth/me 系→admin/users 系→安全收口）→ 前端（UserAvatar→个人设置→用户管理→开关卡片）→ 文档 → 双 reviewer（rust-axum-reviewer / vue-ui-reviewer）审查 → 硬信号全量验绿
4. 完工后浏览器验收，ff 回 dev 封 v0.7.0
