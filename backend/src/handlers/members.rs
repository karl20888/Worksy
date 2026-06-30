use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification, project,
        project_member::{self, is_valid_role, ROLE_OWNER, ROLE_PM},
        role_definition,
        user,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
    state::AppState,
    utils::time,
};

#[derive(Debug, Serialize)]
pub struct MemberView {
    pub user_id: i64,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub avatar_url: Option<String>,
    pub role: String,
    pub role_definition_id: Option<i64>,
    pub joined_at: String,
}

#[derive(Debug, Deserialize)]
pub struct AddMemberPayload {
    pub user_id: i64,
    pub role: String,
    /// 自定义角色定义 ID（设置后权限走该角色定义的模板+项目覆盖；向后兼容：不传则沿用 role 字符串的默认权限）
    #[serde(default)]
    pub role_definition_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateMemberPayload {
    /// 角色字符串（向后兼容；与 role_definition_id 至少传一个）
    #[serde(default)]
    pub role: Option<String>,
    /// 自定义角色定义 ID
    #[serde(default)]
    pub role_definition_id: Option<i64>,
}

pub async fn list_members(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<MemberView>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let members = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .order_by_asc(project_member::Column::JoinedAt)
        .all(&state.db)
        .await?;

    let user_ids: Vec<i64> = members.iter().map(|m| m.user_id).collect();
    let users = user::Entity::find()
        .filter(user::Column::Id.is_in(user_ids))
        .all(&state.db)
        .await?;
    let user_map: std::collections::HashMap<i64, user::Model> =
        users.into_iter().map(|u| (u.id, u)).collect();

    let result = members
        .into_iter()
        .filter_map(|m| {
            user_map.get(&m.user_id).map(|u| MemberView {
                user_id: m.user_id,
                username: u.username.clone(),
                display_name: u.display_name.clone(),
                email: u.email.clone(),
                avatar_url: u.avatar_url.clone(),
                role: m.role,
                role_definition_id: m.role_definition_id,
                joined_at: m.joined_at.to_rfc3339(),
            })
        })
        .collect();
    Ok(Json(result))
}

pub async fn add_member(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<AddMemberPayload>,
) -> ApiResult<Json<MemberView>> {
    let proj = project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    // 确定角色：若指定了 role_definition_id，以它为准并自动推导 role 字符串
    let (role_str, role_def_id) = if let Some(rd_id) = payload.role_definition_id {
        let rd = role_definition::Entity::find_by_id(rd_id)
            .one(&state.db)
            .await?
            .filter(|r| r.deleted_at.is_none())
            .ok_or_else(|| ApiError::NotFound("角色定义不存在"))?;
        (rd.name.clone(), Some(rd_id))
    } else {
        if !is_valid_role(&payload.role) {
            return Err(ApiError::BadRequest("非法的项目角色".into()));
        }
        (payload.role.clone(), None)
    };

    if role_str == ROLE_OWNER && !user.is_super_admin() {
        // 防止 PM 把自己抬成 owner；owner 转让走另一个接口（M1 不做，留 super_admin 兜底）
        return Err(ApiError::Forbidden);
    }

    let target = user::Entity::find_by_id(payload.user_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("用户"))?;
    if !target.is_active || target.deleted_at.is_some() {
        return Err(ApiError::BadRequest("目标用户不可用".into()));
    }

    let exists = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(payload.user_id))
        .count(&state.db)
        .await?;
    if exists > 0 {
        return Err(ApiError::Conflict("该用户已是项目成员"));
    }

    let now = time::now();
    let am = project_member::ActiveModel {
        project_id: Set(project_id),
        user_id: Set(payload.user_id),
        role: Set(role_str.clone()),
        role_definition_id: Set(role_def_id),
        joined_at: Set(now),
        ..Default::default()
    };
    am.insert(&state.db).await?;

    // 通知：被加入的用户收到 member.invited（不通知自己加自己）
    if target.id != user.id {
        let email = lookup_email(&state.db, target.id).await;
        let payload_json = serde_json::json!({
            "project_id": project_id,
            "project_key": proj.key,
            "project_name": proj.name,
            "role": role_str,
            "role_definition_id": role_def_id,
            "actor_id": user.id,
            "actor_name": user.username,
        });
        let _ = state
            .notifier
            .emit(
                &state.db,
                target.id,
                notification::KIND_MEMBER_INVITED,
                &format!("{} 邀请你加入项目「{}」", user.username, proj.name),
                Some(&format!("你的角色：{}", role_str)),
                payload_json,
                email.as_deref(),
            )
            .await;
    }

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_MEMBER_ADD,
            target_type: audit::TARGET_MEMBER,
            target_id: target.id,
            project_id: Some(project_id),
            summary: format!(
                "把 {} 加入项目作为「{}」",
                target.display_name, role_str
            ),
            before: None,
            after: Some(serde_json::json!({ "role": role_str, "role_definition_id": role_def_id })),
        },
    )
    .await;

    Ok(Json(MemberView {
        user_id: target.id,
        username: target.username,
        display_name: target.display_name,
        email: target.email,
        avatar_url: target.avatar_url,
        role: role_str,
        role_definition_id: role_def_id,
        joined_at: now.to_rfc3339(),
    }))
}

pub async fn update_member(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((project_id, target_user_id)): Path<(i64, i64)>,
    Json(payload): Json<UpdateMemberPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER]).await?;

    // 至少传一个字段
    if payload.role.is_none() && payload.role_definition_id.is_none() {
        return Err(ApiError::BadRequest("role 或 role_definition_id 至少需要传一个".into()));
    }

    // 确定新角色：若指定了 role_definition_id，以它为准并自动推导 role 字符串
    let (new_role_str, new_role_def_id) = if let Some(rd_id) = payload.role_definition_id {
        let rd = role_definition::Entity::find_by_id(rd_id)
            .one(&state.db)
            .await?
            .filter(|r| r.deleted_at.is_none())
            .ok_or_else(|| ApiError::NotFound("角色定义不存在"))?;
        (rd.name.clone(), Some(rd_id))
    } else if let Some(ref r) = payload.role {
        if !is_valid_role(r) {
            return Err(ApiError::BadRequest("非法的项目角色".into()));
        }
        (r.clone(), None)
    } else {
        unreachable!()
    };

    let row = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(target_user_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("成员"))?;

    // 不允许把唯一的 owner 改掉
    let effective_old_role = row.role.clone();
    if effective_old_role == ROLE_OWNER && new_role_str != ROLE_OWNER {
        let owner_count = project_member::Entity::find()
            .filter(project_member::Column::ProjectId.eq(project_id))
            .filter(project_member::Column::Role.eq(ROLE_OWNER))
            .count(&state.db)
            .await?;
        if owner_count <= 1 {
            return Err(ApiError::BadRequest("项目必须至少保留一个 Owner".into()));
        }
    }

    let old_role = row.role.clone();
    let old_role_def_id = row.role_definition_id;
    let mut am: project_member::ActiveModel = row.into();
    am.role = Set(new_role_str.clone());
    am.role_definition_id = Set(new_role_def_id);
    am.update(&state.db).await?;

    let target_label = user::Entity::find_by_id(target_user_id)
        .one(&state.db)
        .await?
        .map(|u| u.display_name)
        .unwrap_or_else(|| format!("#{target_user_id}"));
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_MEMBER_ROLE_CHANGE,
            target_type: audit::TARGET_MEMBER,
            target_id: target_user_id,
            project_id: Some(project_id),
            summary: format!(
                "把 {} 的角色从「{}」改为「{}」",
                target_label, old_role, new_role_str
            ),
            before: Some(serde_json::json!({ "role": old_role, "role_definition_id": old_role_def_id })),
            after: Some(serde_json::json!({ "role": new_role_str, "role_definition_id": new_role_def_id })),
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn remove_member(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((project_id, target_user_id)): Path<(i64, i64)>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_role_in(&state.db, project_id, &user, &[ROLE_OWNER]).await?;

    let row = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(target_user_id))
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("成员"))?;

    if row.role == ROLE_OWNER {
        let owner_count = project_member::Entity::find()
            .filter(project_member::Column::ProjectId.eq(project_id))
            .filter(project_member::Column::Role.eq(ROLE_OWNER))
            .count(&state.db)
            .await?;
        if owner_count <= 1 {
            return Err(ApiError::BadRequest("项目必须至少保留一个 Owner".into()));
        }
    }

    let removed_role = row.role.clone();
    project_member::Entity::delete_many()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .filter(project_member::Column::UserId.eq(target_user_id))
        .exec(&state.db)
        .await?;

    let target_label = user::Entity::find_by_id(target_user_id)
        .one(&state.db)
        .await?
        .map(|u| u.display_name)
        .unwrap_or_else(|| format!("#{target_user_id}"));
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_MEMBER_REMOVE,
            target_type: audit::TARGET_MEMBER,
            target_id: target_user_id,
            project_id: Some(project_id),
            summary: format!(
                "把 {} (原角色「{}」) 移出了项目",
                target_label, removed_role
            ),
            before: Some(serde_json::json!({ "role": removed_role })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// 搜索可加入的用户（按用户名 / 邮箱 / 显示名模糊匹配）
#[derive(Debug, Deserialize)]
pub struct UserSearchQuery {
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UserBrief {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub avatar_url: Option<String>,
}

pub async fn search_users(
    State(state): State<AppState>,
    _user: CurrentUser,
    axum::extract::Query(query): axum::extract::Query<UserSearchQuery>,
) -> ApiResult<Json<Vec<UserBrief>>> {
    let mut find = user::Entity::find()
        .filter(user::Column::DeletedAt.is_null())
        .filter(user::Column::IsActive.eq(true));

    if let Some(q) = query.q.as_ref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", q.trim());
        find = find.filter(
            user::Column::Username
                .like(&like)
                .or(user::Column::Email.like(&like))
                .or(user::Column::DisplayName.like(&like)),
        );
    }

    let rows = find.limit(50).all(&state.db).await?;
    let result = rows
        .into_iter()
        .map(|u| UserBrief {
            id: u.id,
            username: u.username,
            display_name: u.display_name,
            email: u.email,
            avatar_url: u.avatar_url,
        })
        .collect();
    Ok(Json(result))
}
