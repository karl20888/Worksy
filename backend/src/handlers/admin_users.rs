//! 超管用户管理：列表/新建/禁用·调角·重置密码。
//! 防呆：不能动自己（禁用/降级）；系统须始终保有 ≥1 个启用超管。

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, Statement, TransactionTrait,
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

/// 管理视图的用户行：比 PublicUser 多 last_login_at / created_at。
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

/// GET /admin/users —— 分页 + q 模糊（用户名/显示名/邮箱）+ 状态过滤。
pub async fn list_users(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<ListResp>> {
    ensure_admin(&current)?;
    let page = query.page.unwrap_or(1).max(1);
    let per_page = query.per_page.unwrap_or(20).clamp(1, 100);

    let mut find = user::Entity::find().filter(user::Column::DeletedAt.is_null());
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        find = find.filter(
            user::Column::Username
                .contains(q)
                .or(user::Column::DisplayName.contains(q))
                .or(user::Column::Email.contains(q)),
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
    Ok(Json(ListResp {
        items,
        total,
        page,
        per_page,
    }))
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
    // email 小写归一，对齐 auth::register
    let email = payload.email.trim().to_lowercase();
    let dup_username = user::Entity::find()
        .filter(user::Column::Username.eq(&payload.username))
        .count(&state.db)
        .await?;
    if dup_username > 0 {
        return Err(ApiError::Conflict("用户名已被占用"));
    }
    let dup_email = user::Entity::find()
        .filter(user::Column::Email.eq(&email))
        .count(&state.db)
        .await?;
    if dup_email > 0 {
        return Err(ApiError::Conflict("邮箱已被注册"));
    }
    let hash =
        hash_password(&payload.password).map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?;
    let now = time::now();
    let inserted = user::ActiveModel {
        org_id: Set(current.org_id),
        username: Set(payload.username.clone()),
        email: Set(email.clone()),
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
    // 事务 + 锁全部启用超管行：把并发的"互相降级/禁用"串行化，杜绝超管清零（TOCTOU）
    let txn = state.db.begin().await?;
    txn.query_all(Statement::from_string(
        DbBackend::Postgres,
        "SELECT id FROM users WHERE system_role = 'super_admin' AND is_active = TRUE AND deleted_at IS NULL FOR UPDATE".to_string(),
    ))
    .await?;

    let target = user::Entity::find_by_id(id)
        .filter(user::Column::DeletedAt.is_null())
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("用户"))?;

    let deactivating = payload.is_active == Some(false) && target.is_active;
    let demoting = payload.system_role.as_deref() == Some(ROLE_MEMBER)
        && target.system_role == ROLE_SUPER_ADMIN;
    guard_not_self(target.id, current.id, deactivating, demoting)?;

    // 保底：禁用/降级一个超管前，确认还有别的启用超管（行锁内计数，提前 return 即回滚）
    if target.system_role == ROLE_SUPER_ADMIN && (deactivating || demoting) {
        let other_admins = user::Entity::find()
            .filter(user::Column::SystemRole.eq(ROLE_SUPER_ADMIN))
            .filter(user::Column::IsActive.eq(true))
            .filter(user::Column::DeletedAt.is_null())
            .filter(user::Column::Id.ne(target.id))
            .count(&txn)
            .await?;
        if other_admins == 0 {
            return Err(ApiError::Conflict(
                "系统至少需要保留一名启用状态的超级管理员",
            ));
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
    let updated = am.update(&txn).await?;
    txn.commit().await?;
    Ok(Json(AdminUser::from(updated)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_blocks_self_deactivate_and_demote() {
        assert!(guard_not_self(1, 1, true, false).is_err());
        assert!(guard_not_self(1, 1, false, true).is_err());
        // 对自己的无害操作（如重置自己密码）放行
        assert!(guard_not_self(1, 1, false, false).is_ok());
        // 动别人随意（最后超管保底由 DB 计数兜，另行覆盖）
        assert!(guard_not_self(2, 1, true, true).is_ok());
    }
}
