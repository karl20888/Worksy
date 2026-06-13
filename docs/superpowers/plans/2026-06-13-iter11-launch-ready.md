# iter/11 上线就绪 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 账号生命周期（注册开关/自助改密+资料/超管用户管理）+ 安全收口 4 件 + 文档追平，完工封 v0.7.0。

**Architecture:** 后端零新表——注册开关复用 system_settings KV；用户管理走 `/admin/users` 命名空间（先例：/admin/outbound-emails）；自助接口挂 `/auth/me` 下。前端复用 UiAvatar（已支持 src 图片）、SystemSettings 卡片模式、LlmProviders 列表+对话框模式。

**Tech Stack:** Rust + Axum + SeaORM；Vue3 + @/ui (reka-ui+Tailwind v4)；validator derive 校验。

**关键既有事实**（已亲核，写计划代码的依据）：
- `ApiError`：`Conflict(&'static str)` / `BadRequest(String)` / `Forbidden`(无参) / `Validation(Vec<(String,String)>)`；本计划新增 `ForbiddenMsg(String)`
- `CurrentUser { id, username, system_role, org_id }` + `.is_super_admin()`；`ensure_admin` 是 handler 内局部 fn 模式（见 system_settings.rs:16）
- 注册校验：username 3-32 / email / password 6-64 / display_name 1-64；`validate()` 私有辅助在 auth.rs:172（需改 `pub(crate)`）
- `system_setting::ALLOWED_KEYS` 白名单 + `is_allowed_key`；设置读取模式抄 services/rate_limit.rs:41-47
- CORS 在 lib.rs:364 `CorsLayer::permissive()`；inline 图片响应头构建在 uploads.rs:161-176
- UiAvatar（ui/Avatar.vue）**已支持 `src` prop 显图**，无需新组件，只需各处传参
- 前端设置页路由 meta `requiresSuperAdmin`；侧栏 NAV 的系统配置项 children + activePrefixes 在 DefaultLayout.vue:60-77

---

## Task 1: 注册开关 + 拔首位超管（后端）

**Files:** Modify `backend/src/entity/system_setting.rs`、`backend/src/handlers/system_settings.rs`、`backend/src/error.rs`、`backend/src/handlers/auth.rs`

- [ ] **1.1 entity 白名单加 key + 测试**

```rust
// system_setting.rs：KEY_AI_RATE_LIMIT_PER_MINUTE 下方追加
/// 注册开关：false 时 /auth/register 拒绝新注册（超管仍可经 /admin/users 建用户）；未设置 = 开。
pub const KEY_REGISTRATION_ENABLED: &str = "registration_enabled";

pub const ALLOWED_KEYS: &[&str] = &[KEY_AI_RATE_LIMIT_PER_MINUTE, KEY_REGISTRATION_ENABLED];
```

测试 `key_whitelist` 中追加 `assert!(is_allowed_key("registration_enabled"));`

- [ ] **1.2 system_settings.rs validate 加分支 + 测试**

```rust
system_setting::KEY_REGISTRATION_ENABLED => {
    if !value.is_boolean() {
        return Err(ApiError::BadRequest("registration_enabled 须为布尔值".into()));
    }
}
```

新增测试 `registration_enabled_value_validation`：`json!(true)`/`json!(false)` ok，`json!(1)`/`json!("true")` err。

- [ ] **1.3 error.rs 加 ForbiddenMsg 变体**

```rust
#[error("{0}")]
ForbiddenMsg(String),
```

`parts()` 加 `ApiError::ForbiddenMsg(_) => (StatusCode::FORBIDDEN, "FORBIDDEN", None),`

- [ ] **1.4 auth.rs：门控 + 拔首位超管**

```rust
/// 注册开关（org=1，MVP 单租户）：未设置默认开。读取模式对齐 services/rate_limit.rs。
async fn registration_enabled(state: &AppState) -> Result<bool, ApiError> {
    use crate::entity::system_setting;
    Ok(system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(1))
        .filter(system_setting::Column::Key.eq(system_setting::KEY_REGISTRATION_ENABLED))
        .one(&state.db)
        .await?
        .and_then(|s| s.value.as_bool())
        .unwrap_or(true))
}
```

register() 在 `validate(&payload)?` 后插入：

```rust
if !registration_enabled(&state).await? {
    return Err(ApiError::ForbiddenMsg("注册功能已关闭，请联系管理员开通账号".into()));
}
```

删除 73-79 行"首位用户自动 super_admin"块，改 `system_role: Set(ROLE_MEMBER.to_string())`，imports 去掉 `ROLE_SUPER_ADMIN`。

- [ ] **1.5 验证 + 提交**：`cargo check` 0 警告 + `cargo test --lib` 全绿 → `git commit -m "feat(iter/11): 注册开关 registration_enabled(KV白名单+布尔校验+register 403门控,默认开)+拔除首位注册者自动super_admin(bootstrap已种boss,该逻辑只剩抢注风险)"`

## Task 2: PATCH /auth/me + POST /auth/me/password（后端）

**Files:** Modify `backend/src/handlers/auth.rs`、`backend/src/lib.rs`

- [ ] **2.1 auth.rs 加两 handler + 纯函数 + 测试**

```rust
#[derive(Debug, Deserialize, Validate)]
pub struct UpdateMePayload {
    #[validate(length(min = 1, max = 64))]
    pub display_name: Option<String>,
    #[validate(email)]
    pub email: Option<String>,
    /// 空字符串 = 清除头像；仅接受本站 /api/uploads/inline/ 前缀，杜绝外链注入
    pub avatar_url: Option<String>,
}

/// 头像地址规范化：空串清除；只放行本站 inline 上传产物。
fn normalize_avatar_url(input: &str) -> Result<Option<String>, ApiError> {
    if input.is_empty() {
        return Ok(None);
    }
    if input.starts_with("/api/uploads/inline/") && !input.contains("..") {
        Ok(Some(input.to_string()))
    } else {
        Err(ApiError::BadRequest("头像地址必须是本站上传的图片".into()))
    }
}

pub async fn update_me(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<UpdateMePayload>,
) -> ApiResult<Json<PublicUser>> {
    validate(&payload)?;
    if payload.display_name.is_none() && payload.email.is_none() && payload.avatar_url.is_none() {
        return Err(ApiError::BadRequest("至少提供一个要修改的字段".into()));
    }
    let row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    if let Some(email) = &payload.email {
        if email != &row.email {
            let dup = user::Entity::find()
                .filter(user::Column::Email.eq(email))
                .filter(user::Column::Id.ne(current.id))
                .count(&state.db)
                .await?;
            if dup > 0 {
                return Err(ApiError::Conflict("邮箱已被注册"));
            }
        }
    }
    let mut am: user::ActiveModel = row.into();
    if let Some(v) = payload.display_name {
        am.display_name = Set(v);
    }
    if let Some(v) = payload.email {
        am.email = Set(v);
    }
    if let Some(v) = &payload.avatar_url {
        am.avatar_url = Set(normalize_avatar_url(v)?);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(PublicUser::from(updated)))
}

#[derive(Debug, Deserialize, Validate)]
pub struct ChangePasswordPayload {
    #[validate(length(min = 1))]
    pub old_password: String,
    #[validate(length(min = 6, max = 64))]
    pub new_password: String,
}

pub async fn change_password(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<ChangePasswordPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    validate(&payload)?;
    let row = user::Entity::find_by_id(current.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    if !verify_password(&payload.old_password, &row.password_hash) {
        return Err(ApiError::BadRequest("旧密码不正确".into()));
    }
    let hash = hash_password(&payload.new_password)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let mut am: user::ActiveModel = row.into();
    am.password_hash = Set(hash);
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
```

`validate` 辅助改 `pub(crate) fn validate`（Task 3 复用）。`#[cfg(test)]` 模块测 `normalize_avatar_url`：空串→Ok(None)、合法前缀→Ok(Some)、`https://evil.com/x.png`→Err、含 `..`→Err。

- [ ] **2.2 lib.rs 路由**：`/auth/me` 行改 `get(handlers::auth::me).patch(handlers::auth::update_me)`，下方加 `.route("/auth/me/password", post(handlers::auth::change_password))`

- [ ] **2.3 验证 + 提交**：`cargo check` + `cargo test --lib` → `git commit -m "feat(iter/11): 自助资料与改密——PATCH /auth/me(display_name/email查重排自身/avatar_url仅本站inline前缀防外链注入,空串清除)+POST /auth/me/password(验旧密码,新密6-64)"`

## Task 3: /admin/users 三接口 + 防呆（后端）

**Files:** Create `backend/src/handlers/admin_users.rs`；Modify `backend/src/handlers/mod.rs`、`backend/src/lib.rs`

- [ ] **3.1 新建 admin_users.rs**

```rust
//! 超管用户管理：列表/新建/禁用·调角·重置密码。
//! 防呆：不能动自己（禁用/降级）；系统须始终保有 ≥1 个启用超管。

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder,
};
use serde::{Deserialize, Serialize};
use validator::Validate;

use crate::{
    auth::{middleware::CurrentUser, password::hash_password},
    entity::user::{self, ROLE_MEMBER, ROLE_SUPER_ADMIN},
    error::{ApiError, ApiResult},
    handlers::auth::validate,
    state::AppState,
    utils::time,
};

fn ensure_admin(user: &CurrentUser) -> Result<(), ApiError> {
    if user.is_super_admin() {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

/// 自我保护：禁用/降级自己一律拒绝（纯函数便于单测）。
fn guard_not_self(
    target_id: i64,
    current_id: i64,
    deactivating: bool,
    demoting: bool,
) -> Result<(), ApiError> {
    if target_id == current_id && (deactivating || demoting) {
        return Err(ApiError::ForbiddenMsg("不能禁用或降级自己的账号".into()));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct AdminUser {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub system_role: String,
    pub is_active: bool,
    pub last_login_at: Option<DateTime<FixedOffset>>,
    pub created_at: DateTime<FixedOffset>,
}

impl From<user::Model> for AdminUser {
    fn from(m: user::Model) -> Self {
        AdminUser {
            id: m.id,
            username: m.username,
            email: m.email,
            display_name: m.display_name,
            avatar_url: m.avatar_url,
            system_role: m.system_role,
            is_active: m.is_active,
            last_login_at: m.last_login_at,
            created_at: m.created_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    pub q: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ListResp {
    pub items: Vec<AdminUser>,
    pub total: u64,
    pub page: u64,
    pub per_page: u64,
}

/// GET /admin/users
pub async fn list_users(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<ListResp>> {
    ensure_admin(&current)?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(20).clamp(1, 100);

    let mut find = user::Entity::find().filter(user::Column::DeletedAt.is_null());
    if let Some(q) = query.q.as_deref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", q.trim());
        find = find.filter(
            user::Column::Username
                .contains(&like[1..like.len() - 1])
                .or(user::Column::DisplayName.contains(&like[1..like.len() - 1]))
                .or(user::Column::Email.contains(&like[1..like.len() - 1])),
        );
    }
    if let Some(active) = query.is_active {
        find = find.filter(user::Column::IsActive.eq(active));
    }
    let paginator = find
        .order_by_asc(user::Column::Id)
        .paginate(&state.db, per_page);
    let total = paginator.num_items().await?;
    let items = paginator
        .fetch_page(page - 1)
        .await?
        .into_iter()
        .map(AdminUser::from)
        .collect();
    Ok(Json(ListResp { items, total, page, per_page }))
}

#[derive(Debug, Deserialize, Validate)]
pub struct CreateUserPayload {
    #[validate(length(min = 3, max = 32))]
    pub username: String,
    #[validate(email)]
    pub email: String,
    #[validate(length(min = 6, max = 64))]
    pub password: String,
    #[validate(length(min = 1, max = 64))]
    pub display_name: String,
    /// "member" | "super_admin"，缺省 member
    pub system_role: Option<String>,
}

/// POST /admin/users —— 注册关闭时超管仍可拉人。
pub async fn create_user(
    State(state): State<AppState>,
    current: CurrentUser,
    Json(payload): Json<CreateUserPayload>,
) -> ApiResult<Json<AdminUser>> {
    ensure_admin(&current)?;
    validate(&payload)?;
    let role = payload.system_role.as_deref().unwrap_or(ROLE_MEMBER);
    if role != ROLE_MEMBER && role != ROLE_SUPER_ADMIN {
        return Err(ApiError::BadRequest(format!("无效的系统角色：{role}")));
    }
    let dup_username = user::Entity::find()
        .filter(user::Column::Username.eq(&payload.username))
        .count(&state.db)
        .await?;
    if dup_username > 0 {
        return Err(ApiError::Conflict("用户名已被占用"));
    }
    let dup_email = user::Entity::find()
        .filter(user::Column::Email.eq(&payload.email))
        .count(&state.db)
        .await?;
    if dup_email > 0 {
        return Err(ApiError::Conflict("邮箱已被注册"));
    }
    let hash = hash_password(&payload.password)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();
    let inserted = user::ActiveModel {
        org_id: Set(current.org_id),
        username: Set(payload.username.clone()),
        email: Set(payload.email.clone()),
        password_hash: Set(hash),
        display_name: Set(payload.display_name.clone()),
        avatar_url: Set(None),
        system_role: Set(role.to_string()),
        is_active: Set(true),
        last_login_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;
    Ok(Json(AdminUser::from(inserted)))
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserPayload {
    pub is_active: Option<bool>,
    pub system_role: Option<String>,
    /// 管理员直接重置（无需旧密码）
    pub new_password: Option<String>,
}

/// PATCH /admin/users/:id —— 禁用/启用、调角色、重置密码三合一。
pub async fn update_user(
    State(state): State<AppState>,
    current: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateUserPayload>,
) -> ApiResult<Json<AdminUser>> {
    ensure_admin(&current)?;
    if let Some(role) = payload.system_role.as_deref() {
        if role != ROLE_MEMBER && role != ROLE_SUPER_ADMIN {
            return Err(ApiError::BadRequest(format!("无效的系统角色：{role}")));
        }
    }
    if let Some(pw) = payload.new_password.as_deref() {
        if pw.len() < 6 || pw.len() > 64 {
            return Err(ApiError::BadRequest("新密码长度须为 6~64".into()));
        }
    }
    let target = user::Entity::find_by_id(id)
        .filter(user::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("用户"))?;

    let deactivating = payload.is_active == Some(false) && target.is_active;
    let demoting = payload.system_role.as_deref() == Some(ROLE_MEMBER)
        && target.system_role == ROLE_SUPER_ADMIN;
    guard_not_self(target.id, current.id, deactivating, demoting)?;

    // 保底：禁用/降级一个超管前，确认还有别的启用超管
    if target.system_role == ROLE_SUPER_ADMIN && (deactivating || demoting) {
        let other_admins = user::Entity::find()
            .filter(user::Column::SystemRole.eq(ROLE_SUPER_ADMIN))
            .filter(user::Column::IsActive.eq(true))
            .filter(user::Column::DeletedAt.is_null())
            .filter(user::Column::Id.ne(target.id))
            .count(&state.db)
            .await?;
        if other_admins == 0 {
            return Err(ApiError::Conflict("系统至少需要保留一名启用状态的超级管理员"));
        }
    }

    let mut am: user::ActiveModel = target.into();
    if let Some(v) = payload.is_active {
        am.is_active = Set(v);
    }
    if let Some(v) = payload.system_role {
        am.system_role = Set(v);
    }
    if let Some(pw) = payload.new_password.as_deref() {
        let hash = hash_password(pw).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
        am.password_hash = Set(hash);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(AdminUser::from(updated)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_blocks_self_deactivate_and_demote() {
        assert!(guard_not_self(1, 1, true, false).is_err());
        assert!(guard_not_self(1, 1, false, true).is_err());
        // 自己改自己密码/无害操作放行
        assert!(guard_not_self(1, 1, false, false).is_ok());
        // 动别人随意
        assert!(guard_not_self(2, 1, true, true).is_ok());
    }
}
```

> 注意：`contains` 的写法以实现时 SeaORM 实际 API 为准（`contains` 自带 %%，上面 like 包装如显冗余直接 `.contains(q.trim())`）。

- [ ] **3.2 mod.rs 加 `pub mod admin_users;`；lib.rs 在 /admin/outbound-emails 旁加路由**

```rust
.route(
    "/admin/users",
    get(handlers::admin_users::list_users).post(handlers::admin_users::create_user),
)
.route("/admin/users/:id", patch(handlers::admin_users::update_user))
```

- [ ] **3.3 验证 + 提交**：`cargo check` + `cargo test --lib` → `git commit -m "feat(iter/11): 超管用户管理 /admin/users——分页搜索过滤+新建(注册关了也能拉人)+禁用调角重置密码三合一;防呆:不能动自己+系统保底一名启用超管(409)"`

## Task 4: 安全收口（后端）

**Files:** Modify `backend/src/config.rs`、`backend/src/main.rs`、`backend/src/lib.rs`、`backend/src/handlers/uploads.rs`、`backend/.env.example`

- [ ] **4.1 config.rs：ALLOWED_ORIGINS + 弱密钥检测纯函数 + 测试**

```rust
// Config 加字段
pub allowed_origins: Option<Vec<String>>,

// from_env 内
let allowed_origins = env::var("ALLOWED_ORIGINS")
    .ok()
    .map(|s| {
        s.split(',')
            .map(|o| o.trim().to_string())
            .filter(|o| !o.is_empty())
            .collect::<Vec<_>>()
    })
    .filter(|v| !v.is_empty());

// 文件底部
pub const JWT_PLACEHOLDER: &str = "please-change-me-in-production";

/// 占位值或 <32 字节视为弱密钥。
pub fn jwt_secret_is_weak(secret: &str) -> bool {
    secret == JWT_PLACEHOLDER || secret.len() < 32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weak_jwt_secret_detection() {
        assert!(jwt_secret_is_weak(JWT_PLACEHOLDER));
        assert!(jwt_secret_is_weak("short"));
        assert!(!jwt_secret_is_weak(&"x".repeat(32)));
    }
}
```

- [ ] **4.2 main.rs：tracing 初始化后、建库连接前插检测**（按 main.rs 实际结构落位）

```rust
if worksy_backend::config::jwt_secret_is_weak(&config.jwt_secret) {
    #[cfg(not(debug_assertions))]
    anyhow::bail!("JWT_SECRET 是占位值或太短(<32字节),生产构建拒绝启动;请换成强随机值(如 openssl rand -hex 32)");
    #[cfg(debug_assertions)]
    tracing::error!("⚠️ JWT_SECRET 仍是占位值或太短(<32字节)——上生产前必须换成强随机值!");
}
```

- [ ] **4.3 lib.rs：CORS 配置驱动**（替换 364 行）

```rust
use tower_http::cors::{Any, CorsLayer};

let cors = match &state.config.allowed_origins {
    None => CorsLayer::permissive(),
    Some(origins) => {
        let parsed: Vec<axum::http::HeaderValue> =
            origins.iter().filter_map(|o| o.parse().ok()).collect();
        CorsLayer::new()
            .allow_origin(parsed)
            .allow_methods(Any)
            .allow_headers(Any)
    }
};
// .layer(CorsLayer::permissive()) → .layer(cors)
```

注意 cors 构建须放在 `state` 被 move 进 with_state 之前（lib.rs 顶部先借用 config）。

- [ ] **4.4 uploads.rs：serve_inline_image 与 preview_attachment 各加两头**

```rust
headers.insert(
    header::CONTENT_SECURITY_POLICY,
    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:"),
);
headers.insert(
    header::X_CONTENT_TYPE_OPTIONS,
    HeaderValue::from_static("nosniff"),
);
```

- [ ] **4.5 .env.example 鉴权段下加**

```
# ---- CORS（生产必设；逗号分隔前端来源，留空=全放行仅限开发） ----
# ALLOWED_ORIGINS=https://worksy.example.com
```

- [ ] **4.6 验证 + 提交**：`cargo check` + `cargo test --lib` → `git commit -m "feat(iter/11): 安全收口——CORS白名单可配置(ALLOWED_ORIGINS,缺省permissive保开发体验)+inline/preview响应CSP禁脚本+nosniff(掐死SVG存储型XSS链)+JWT弱密钥启动检测(release拒启/debug大字警告)"`

## Task 5: 前端 api 层

**Files:** Modify `apps/admin/src/api/auth.ts`、`apps/admin/src/api/systemSettings.ts`；Create `apps/admin/src/api/adminUsers.ts`

- [ ] **5.1 auth.ts 追加**

```ts
export interface UpdateMePayload {
  display_name?: string
  email?: string
  /** 空串 = 清除头像 */
  avatar_url?: string
}

export async function updateMe(payload: UpdateMePayload) {
  const { data } = await client.patch<PublicUser>('/auth/me', payload)
  return data
}

export async function changePassword(oldPassword: string, newPassword: string) {
  await client.post('/auth/me/password', {
    old_password: oldPassword,
    new_password: newPassword,
  })
}
```

- [ ] **5.2 systemSettings.ts 追加** `export const KEY_REGISTRATION_ENABLED = 'registration_enabled'`

- [ ] **5.3 新建 adminUsers.ts**

```ts
import client from './client'

export interface AdminUser {
  id: number
  username: string
  email: string
  display_name: string
  avatar_url: string | null
  system_role: 'super_admin' | 'member'
  is_active: boolean
  last_login_at: string | null
  created_at: string
}

export interface ListUsersParams {
  page?: number
  per_page?: number
  q?: string
  is_active?: boolean
}

export interface ListUsersResp {
  items: AdminUser[]
  total: number
  page: number
  per_page: number
}

export async function listUsers(params: ListUsersParams = {}) {
  const { data } = await client.get<ListUsersResp>('/admin/users', { params })
  return data
}

export interface CreateUserPayload {
  username: string
  email: string
  password: string
  display_name: string
  system_role?: 'super_admin' | 'member'
}

export async function createUser(payload: CreateUserPayload) {
  const { data } = await client.post<AdminUser>('/admin/users', payload)
  return data
}

export interface UpdateUserPayload {
  is_active?: boolean
  system_role?: 'super_admin' | 'member'
  new_password?: string
}

export async function updateUser(id: number, payload: UpdateUserPayload) {
  const { data } = await client.patch<AdminUser>(`/admin/users/${id}`, payload)
  return data
}
```

- [ ] **5.4 验证**：`pnpm type-check` 绿（提交并入 Task 6/7 的功能 commit）

## Task 6: 头像点亮（前端 + 后端 DTO 补漏）

**Files:** Modify `apps/admin/src/layouts/DefaultLayout.vue` 及 grep 到的 UiAvatar/首字母圆圈使用处；可能 Modify `backend/src/handlers/members.rs`、`comments.rs`（DTO 缺 avatar_url 则补）

- [ ] **6.1** `grep -rn "UiAvatar\|initial" apps/admin/src --include='*.vue'` 列出所有头像位（已知：DefaultLayout 顶栏、ProjectMembers、CommentSection、ProjectOverview、WorkItemPage）
- [ ] **6.2** 后端核查：members list / comments list / search_users 的响应 DTO 是否带 avatar_url，缺则补字段（保持向后兼容，只加不减）
- [ ] **6.3** 各使用处给 UiAvatar 传 `:src="xxx.avatar_url"`（组件已支持，纯传参）
- [ ] **6.4 验证 + 提交**：`cargo check`（若动了后端）+ `pnpm type-check` → `git commit -m "feat(iter/11): 头像全站点亮——UiAvatar已支持src纯传参接线(顶栏/成员/评论/概览),后端DTO缺avatar_url处补齐"`

## Task 7: 个人设置页（前端）

**Files:** Create `apps/admin/src/views/settings/ProfileSettings.vue`；Modify `router/index.ts`、`DefaultLayout.vue`（下拉入口）

- [ ] **7.1 ProfileSettings.vue**：三卡片布局对齐 SystemSettings.vue 模式（`mx-auto max-w-3xl p-6 space-y-6` + UiCard）：
  - 头像卡：UiAvatar size=64 预览 + 隐藏 `<input type="file" accept="image/*">` + 「上传新头像」按钮（调 api/uploads 的 inline 上传，成功后 `updateMe({ avatar_url: url })` + `auth.fetchMe()`）+ 「移除头像」（`updateMe({ avatar_url: '' })`）
  - 资料卡：display_name / email 两输入 + dirty 才可保存（对齐 SystemSettings 的 dirty computed 模式），保存后 `auth.fetchMe()` + toast.success
  - 改密卡：旧密码/新密码/确认新密码三个 `type="password"` 输入；前端校验新密 ≥6 且两次一致；成功 toast 后清空三框
- [ ] **7.2 router**：`{ path: 'settings/profile', name: 'profile-settings', component: ProfileSettings }`（无 requiresSuperAdmin）
- [ ] **7.3 DefaultLayout 用户下拉**：「退出登录」上方加「个人设置」项（icon 用 lucide `UserRound` 或 `Settings2`，跳 `/settings/profile`）
- [ ] **7.4 验证 + 提交**：`pnpm type-check` + `pnpm lint` → `git commit -m "feat(iter/11): 个人设置页 /settings/profile——头像上传预览/移除+资料编辑(dirty才可保存)+自助改密三卡片;顶栏下拉加入口"`

## Task 8: 用户管理页（前端）

**Files:** Create `apps/admin/src/views/admin/UserManagement.vue`；Modify `router/index.ts`、`DefaultLayout.vue`（NAV children + activePrefixes）

- [ ] **8.1 UserManagement.vue**：结构对齐 LlmProviders.vue（header + 新建按钮 + 列表 + UiDialog）：
  - 工具栏：搜索框（input 防抖 300ms 或回车触发）+ 状态筛选 UiSelect（全部/启用/禁用）+「新建用户」
  - 列表行（UiCard）：UiAvatar(:src) + username/display_name/email + UiBadge 角色（超管金色/成员默认）+ UiBadge 状态（禁用灰）+ 最后登录时间
  - 行操作：「禁用/启用」（confirmDialog 确认）、「设为超管/降为成员」（confirmDialog）、「重置密码」（promptDialog 输新密码，≥6 校验）
  - 新建对话框：username/email/display_name/password + 角色 UiSelect，提交调 createUser
  - 自己那行的「禁用」「降级」按钮 disable（`row.id === auth.user?.id`），后端防呆兜底
  - 分页：底部 上一页/下一页 + 「第 x / 共 y 条」（per_page 20）
- [ ] **8.2 router**：`{ path: 'settings/users', name: 'user-management', component: UserManagement, meta: { requiresSuperAdmin: true } }`
- [ ] **8.3 DefaultLayout NAV**：系统配置 children 加 `{ path: '/settings/users', label: '用户管理' }`；activePrefixes 加 `'/settings/users'`
- [ ] **8.4 验证 + 提交**：`pnpm type-check` + `pnpm lint` → `git commit -m "feat(iter/11): 用户管理页 /settings/users——搜索/状态筛选/分页+新建用户+行操作(禁用启用/调角/重置密码,自己行禁触)+系统配置二级菜单第四项"`

## Task 9: 注册开关卡片（前端）

**Files:** Modify `apps/admin/src/views/settings/SystemSettings.vue`

- [ ] **9.1** 加载时一并读 `KEY_REGISTRATION_ENABLED`（缺省 true）；新增第二张 UiCard：「开放注册」标题 + UiBadge 状态（开放=绿/关闭=灰）+ 复选框/按钮切换 + 说明文案（"关闭后新成员只能由管理员在用户管理中创建"）+ dirty 才可保存
- [ ] **9.2 验证 + 提交**：`pnpm type-check` → `git commit -m "feat(iter/11): 参数设置页注册开关卡片——registration_enabled(默认开/徽章状态/dirty才可保存),关闭后拉人走用户管理"`

## Task 10: 文档追平

**Files:** Modify `CLAUDE.md`、`README.md`；Create `docs/DEPLOYMENT.md`

- [ ] **10.1 CLAUDE.md**：①两处"26 张表"→27 + AI 分组补 `system_settings` 条目；②接口表修 `/projects/:id/pulls`→`/repos/:id/pulls`、Repos 行补 PATCH；③补漏记行：Search(`GET /search`)、System Settings(`GET/PUT /system-settings`)、Admin(`GET /admin/outbound-emails{,/summary}`、本轮 `GET/POST /admin/users`、`PATCH /admin/users/:id`)、Uploads 三件套、Auth 行补 `PATCH /auth/me`+`POST /auth/me/password`；④关键视图补：参数设置/用户管理/个人设置/git-tokens；⑤里程碑加 `✅ v0.7.0（iter/10~11）— AI 限流 + 上线就绪（账号生命周期/安全收口/部署文档）`；⑥设计约定补一句注册开关与 429 限流行为
- [ ] **10.2 README.md**：目录速览"11 张表"→27；"7 Tab"→11；功能表 AI 行补需求拆解/AI 限流、加"用户管理/个人设置"行；"M5 通过 18 项"标题改与正文一致的 11 项；快速开始后加「生产部署」一节链接 docs/DEPLOYMENT.md
- [ ] **10.3 DEPLOYMENT.md**（新建，章节）：①生产 .env 清单表（JWT_SECRET `openssl rand -hex 32`、ALLOWED_ORIGINS、DATABASE_URL、SMTP 可选、STATIC_DIR）；②两种部署形态（A. STATIC_DIR 同域单进程；B. nginx 反代 dist + /api，附 server 配置块含 SSE `proxy_buffering off`）；③备份恢复：pg_dump cron 示例 + `storage/uploads/` + `storage/repos/`（裸仓库=团队代码，强调 pg_dump 不覆盖）+ 恢复步骤；④上线检查清单（改 boss 密码→建真实超管→关注册→设 ALLOWED_ORIGINS→确认 JWT_SECRET→备份 cron 就位）；⑤已知边界（api_key 明文落库注意备份文件保密）
- [ ] **10.4 提交**：`git commit -m "docs(iter/11): 文档追平——CLAUDE.md(27表/PR路径勘误/补漏记+本轮接口/里程碑v0.7.0)+README(11表7Tab陈年数据/18vs11矛盾)+新增DEPLOYMENT.md(env清单/两种部署形态/三处数据备份/上线清单)"`

## Task 11: 终验

- [ ] **11.1** `cargo fmt --check` + `cargo check`（0 警告）+ `cargo test --lib`（全绿，数字亲核）
- [ ] **11.2** `pnpm type-check` + `pnpm lint` + `pnpm build`（产物完整）
- [ ] **11.3** rust-axum-reviewer 审后端 diff、vue-ui-reviewer 审前端 diff，发现项修复后重跑 11.1/11.2
- [ ] **11.4** 后端起服 curl 冒烟：注册开关关→register 403→开；改密旧密错 400→正确 200→新密可登录；admin/users 禁用自己 403、动最后超管 409
- [ ] **11.5** 汇报 + 等用户浏览器验收 → ff 回 dev 封 v0.7.0

## 风险与对策

- `validate` 改 pub(crate) 影响面：仅 auth.rs 内部与 admin_users.rs 引用，无外溢
- CORS 改动动 lib.rs 尾部 layer 链：cargo check 立即暴露 borrow 顺序问题
- 头像 DTO 补字段只加不减，前端老代码不受影响
- 集成测试不跑（git_smart_http 会连 dev 库），单测 + curl 冒烟覆盖
