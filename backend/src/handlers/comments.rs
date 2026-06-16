use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, load_role},
    },
    entity::{
        comment::{self, is_valid_target_type, TARGET_DOCUMENT, TARGET_WORK_ITEM},
        document, notification, project_member, user, work_item,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct ListCommentsQuery {
    pub target_type: String,
    pub target_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateCommentPayload {
    pub target_type: String,
    pub target_id: i64,
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCommentPayload {
    pub content: String,
}

#[derive(Debug, Serialize)]
pub struct CommentView {
    pub id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub project_id: i64,
    pub author_id: i64,
    pub author_name: String,
    pub author_username: String,
    pub author_avatar: Option<String>,
    pub content: String,
    pub mentioned_user_ids: Vec<i64>,
    pub created_at: String,
    pub updated_at: String,
}

// ============ helpers ============

async fn resolve_project_id(state: &AppState, target_type: &str, target_id: i64) -> ApiResult<i64> {
    match target_type {
        TARGET_WORK_ITEM => {
            let wi = work_item::Entity::find_by_id(target_id)
                .filter(work_item::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("工作项"))?;
            Ok(wi.project_id)
        }
        TARGET_DOCUMENT => {
            let doc = document::Entity::find_by_id(target_id)
                .filter(document::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("文档"))?;
            Ok(doc.project_id)
        }
        _ => Err(ApiError::BadRequest("非法的 target_type".into())),
    }
}

/// 从 content 里抽 @username 串（只匹配 ascii 字母数字下划线）
fn extract_mentions(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            // 必须前面不是 ASCII 字母数字下划线（避免 email 里的 @）
            // 兼容中文标点 / 多字节字符（任何非 ASCII 字节都允许）
            let before_ok = i == 0 || {
                let prev = bytes[i - 1];
                !(prev.is_ascii_alphanumeric() || prev == b'_')
            };
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() {
                let c = bytes[end];
                if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' {
                    end += 1;
                } else {
                    break;
                }
            }
            if before_ok && end > start {
                if let Ok(name) = std::str::from_utf8(&bytes[start..end]) {
                    if !name.is_empty() {
                        out.push(name.to_string());
                    }
                }
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 用 username 列表换 user_id（限项目成员）
async fn lookup_mentioned_user_ids(
    state: &AppState,
    project_id: i64,
    usernames: &[String],
) -> ApiResult<Vec<i64>> {
    if usernames.is_empty() {
        return Ok(vec![]);
    }
    // 项目成员的 user_ids
    let member_ids: Vec<i64> = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(project_id))
        .all(&state.db)
        .await?
        .into_iter()
        .map(|m| m.user_id)
        .collect();
    if member_ids.is_empty() {
        return Ok(vec![]);
    }
    // 在成员里按 username 命中
    let users = user::Entity::find()
        .filter(user::Column::Id.is_in(member_ids))
        .filter(user::Column::Username.is_in(usernames.to_vec()))
        .all(&state.db)
        .await?;
    Ok(users.into_iter().map(|u| u.id).collect())
}

async fn build_view(state: &AppState, c: comment::Model) -> ApiResult<CommentView> {
    let author = user::Entity::find_by_id(c.author_id).one(&state.db).await?;
    let (name, username, avatar) = match author {
        Some(u) => (u.display_name, u.username, u.avatar_url),
        None => ("(未知)".to_string(), "unknown".to_string(), None),
    };
    let mentioned: Vec<i64> =
        serde_json::from_value(c.mentioned_user_ids.clone()).unwrap_or_default();
    Ok(CommentView {
        id: c.id,
        target_type: c.target_type,
        target_id: c.target_id,
        project_id: c.project_id,
        author_id: c.author_id,
        author_name: name,
        author_username: username,
        author_avatar: avatar,
        content: c.content,
        mentioned_user_ids: mentioned,
        created_at: c.created_at.to_rfc3339(),
        updated_at: c.updated_at.to_rfc3339(),
    })
}

// ============ Handlers ============

pub async fn list_comments(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ListCommentsQuery>,
) -> ApiResult<Json<Vec<CommentView>>> {
    if !is_valid_target_type(&q.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    let project_id = resolve_project_id(&state, &q.target_type, q.target_id).await?;
    ensure_member(&state.db, project_id, &user).await?;

    let rows = comment::Entity::find()
        .filter(comment::Column::TargetType.eq(q.target_type))
        .filter(comment::Column::TargetId.eq(q.target_id))
        .filter(comment::Column::DeletedAt.is_null())
        .order_by_asc(comment::Column::CreatedAt)
        .all(&state.db)
        .await?;

    let mut views = Vec::with_capacity(rows.len());
    for c in rows {
        views.push(build_view(&state, c).await?);
    }
    Ok(Json(views))
}

pub async fn create_comment(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(payload): Json<CreateCommentPayload>,
) -> ApiResult<Json<CommentView>> {
    if !is_valid_target_type(&payload.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    let content = payload.content.trim().to_string();
    if content.is_empty() {
        return Err(ApiError::BadRequest("评论不能为空".into()));
    }
    if content.len() > 5000 {
        return Err(ApiError::BadRequest("评论过长（5000 字限制）".into()));
    }

    let project_id = resolve_project_id(&state, &payload.target_type, payload.target_id).await?;
    ensure_member(&state.db, project_id, &user).await?;

    let mentions = extract_mentions(&content);
    let mentioned_user_ids = lookup_mentioned_user_ids(&state, project_id, &mentions).await?;

    // 拿 target 的 key/title 用于通知文案
    let (target_key, target_title) =
        describe_target(&state, &payload.target_type, payload.target_id).await?;

    let now = time::now();
    let am = comment::ActiveModel {
        target_type: Set(payload.target_type.clone()),
        target_id: Set(payload.target_id),
        project_id: Set(project_id),
        author_id: Set(user.id),
        content: Set(content.clone()),
        mentioned_user_ids: Set(serde_json::json!(mentioned_user_ids)),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // 触发 @ 提及通知（排除自己）
    for uid in &mentioned_user_ids {
        if *uid == user.id {
            continue;
        }
        let email = lookup_email(&state.db, *uid).await;
        let payload_json = serde_json::json!({
            "project_id": project_id,
            "target_type": payload.target_type,
            "target_id": payload.target_id,
            "target_key": target_key,
            "comment_id": inserted.id,
            "actor_id": user.id,
            "actor_name": user.username,
        });
        let _ = state
            .notifier
            .emit(
                &state.db,
                *uid,
                notification::KIND_COMMENT_MENTIONED,
                &format!("{} 在 {} 提及了你", user.username, target_key),
                Some(&content),
                payload_json,
                email.as_deref(),
            )
            .await;
    }

    // 触发"我经办的工作项有新评论"通知（仅 work_item，且 assignee != 自己 + 未在 mentioned 里）
    if payload.target_type == TARGET_WORK_ITEM {
        if let Some(wi) = work_item::Entity::find_by_id(payload.target_id)
            .one(&state.db)
            .await?
        {
            if let Some(assignee_id) = wi.assignee_id {
                let mentioned_set: HashSet<i64> = mentioned_user_ids.iter().copied().collect();
                if assignee_id != user.id && !mentioned_set.contains(&assignee_id) {
                    let email = lookup_email(&state.db, assignee_id).await;
                    let payload_json = serde_json::json!({
                        "project_id": project_id,
                        "target_type": payload.target_type,
                        "target_id": payload.target_id,
                        "target_key": target_key,
                        "comment_id": inserted.id,
                        "actor_id": user.id,
                        "actor_name": user.username,
                    });
                    let _ = state
                        .notifier
                        .emit(
                            &state.db,
                            assignee_id,
                            notification::KIND_COMMENT_REPLIED,
                            &format!("{} 在 {} 留了评论", user.username, target_key),
                            Some(&content),
                            payload_json,
                            email.as_deref(),
                        )
                        .await;
                }
            }
        }
    }

    // 静音掉未使用警告
    let _ = target_title;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_COMMENT_CREATE,
            target_type: audit::TARGET_COMMENT,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!("在 {} 发表了评论", target_key),
            before: None,
            after: Some(serde_json::json!({
                "target_type": payload.target_type,
                "target_id": payload.target_id,
                "mentioned": mentioned_user_ids,
            })),
        },
    )
    .await;

    // 统一 @ 引用：评论正文里的 worksy: token 同步入库并通知
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        project_id,
        crate::entity::entity_reference::SOURCE_COMMENT,
        inserted.id,
        &target_key,
        &content,
    )
    .await;

    let view = build_view(&state, inserted).await?;
    Ok(Json(view))
}

pub async fn update_comment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateCommentPayload>,
) -> ApiResult<Json<CommentView>> {
    let row = comment::Entity::find_by_id(id)
        .filter(comment::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("评论"))?;

    if row.author_id != user.id {
        return Err(ApiError::Forbidden);
    }

    let content = payload.content.trim().to_string();
    if content.is_empty() {
        return Err(ApiError::BadRequest("评论不能为空".into()));
    }
    if content.len() > 5000 {
        return Err(ApiError::BadRequest("评论过长（5000 字限制）".into()));
    }

    let project_id = row.project_id;
    let prev_mentions: Vec<i64> =
        serde_json::from_value(row.mentioned_user_ids.clone()).unwrap_or_default();
    let prev_set: HashSet<i64> = prev_mentions.into_iter().collect();

    let mentions = extract_mentions(&content);
    let new_mentioned = lookup_mentioned_user_ids(&state, project_id, &mentions).await?;
    let new_set: HashSet<i64> = new_mentioned.iter().copied().collect();

    let mut am: comment::ActiveModel = row.clone().into();
    am.content = Set(content.clone());
    am.mentioned_user_ids = Set(serde_json::json!(new_mentioned));
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    // 仅对"新增"的提及发通知
    let (target_key, _) = describe_target(&state, &row.target_type, row.target_id).await?;
    for uid in new_set.difference(&prev_set) {
        if *uid == user.id {
            continue;
        }
        let email = lookup_email(&state.db, *uid).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                *uid,
                notification::KIND_COMMENT_MENTIONED,
                &format!("{} 在 {} 提及了你", user.username, target_key),
                Some(&content),
                serde_json::json!({
                    "project_id": project_id,
                    "target_type": row.target_type,
                    "target_id": row.target_id,
                    "target_key": target_key,
                    "comment_id": id,
                    "actor_id": user.id,
                    "actor_name": user.username,
                }),
                email.as_deref(),
            )
            .await;
    }

    // 统一 @ 引用：评论正文里的 worksy: token 同步入库并通知
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        project_id,
        crate::entity::entity_reference::SOURCE_COMMENT,
        updated.id,
        &target_key,
        &content,
    )
    .await;

    let view = build_view(&state, updated).await?;
    Ok(Json(view))
}

pub async fn delete_comment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = comment::Entity::find_by_id(id)
        .filter(comment::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("评论"))?;

    let is_author = row.author_id == user.id;
    let is_super = user.is_super_admin();
    let role = load_role(&state.db, row.project_id, user.id).await?;
    let is_manager = matches!(role.as_deref(), Some("owner") | Some("pm"));

    if !(is_author || is_super || is_manager) {
        return Err(ApiError::Forbidden);
    }

    let mut am: comment::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// 取 target 的"展示名"——工作项是 KEY，文档是 标题
async fn describe_target(
    state: &AppState,
    target_type: &str,
    target_id: i64,
) -> ApiResult<(String, String)> {
    match target_type {
        TARGET_WORK_ITEM => {
            let wi = work_item::Entity::find_by_id(target_id)
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("工作项"))?;
            Ok((wi.key, wi.title))
        }
        TARGET_DOCUMENT => {
            let doc = document::Entity::find_by_id(target_id)
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("文档"))?;
            Ok((format!("文档「{}」", doc.title), doc.title))
        }
        _ => Err(ApiError::BadRequest("非法的 target_type".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mentions() {
        assert_eq!(
            extract_mentions("hi @alice and @bob, also @alice again"),
            vec!["alice".to_string(), "bob".to_string()]
        );
        assert_eq!(
            extract_mentions("email@example.com is not a mention"),
            Vec::<String>::new()
        );
        assert_eq!(
            extract_mentions("@evan and (@dev01)"),
            vec!["dev01".to_string(), "evan".to_string()]
        );
    }
}
