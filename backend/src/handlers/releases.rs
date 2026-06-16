use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        attachment,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        release, repository,
    },
    error::{ApiError, ApiResult},
    handlers::attachments::AttachmentView,
    services::{
        audit::{self, AuditEntry},
        git_identity::{self, ResolvedUser},
        repo_browse, repo_watch,
    },
    state::AppState,
    utils::time,
};

const WRITE_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV];

#[derive(Debug, Deserialize)]
pub struct CreateReleasePayload {
    pub tag_name: String,
    pub name: String,
    pub body: Option<String>,
    #[serde(default)]
    pub is_prerelease: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateReleasePayload {
    pub name: Option<String>,
    pub body: Option<String>,
    pub is_prerelease: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ReleaseItem {
    pub id: i64,
    pub repo_id: i64,
    pub tag_name: String,
    pub name: String,
    pub body: Option<String>,
    pub is_prerelease: bool,
    pub created_by: i64,
    pub author: Option<ResolvedUser>,
    pub asset_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

impl ReleaseItem {
    fn from_model(m: release::Model, author: Option<ResolvedUser>, asset_count: usize) -> Self {
        Self {
            id: m.id,
            repo_id: m.repo_id,
            tag_name: m.tag_name,
            name: m.name,
            body: m.body,
            is_prerelease: m.is_prerelease,
            created_by: m.created_by,
            author,
            asset_count,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ReleaseDetail {
    #[serde(flatten)]
    pub release: ReleaseItem,
    pub assets: Vec<AttachmentView>,
}

async fn load_repo(state: &AppState, id: i64) -> ApiResult<repository::Model> {
    repository::Entity::find_by_id(id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("仓库"))
}

async fn load_release(state: &AppState, id: i64) -> ApiResult<release::Model> {
    release::Entity::find_by_id(id)
        .filter(release::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("发布"))
}

/// 统计某些 release 各自挂了多少产物附件。
async fn asset_counts(
    state: &AppState,
    release_ids: &[i64],
) -> ApiResult<std::collections::HashMap<i64, usize>> {
    let mut map = std::collections::HashMap::new();
    if release_ids.is_empty() {
        return Ok(map);
    }
    let rows = attachment::Entity::find()
        .filter(attachment::Column::TargetType.eq(attachment::TARGET_RELEASE))
        .filter(attachment::Column::TargetId.is_in(release_ids.to_vec()))
        .all(&state.db)
        .await?;
    for r in rows {
        *map.entry(r.target_id).or_insert(0) += 1;
    }
    Ok(map)
}

/// GET /repos/:id/releases —— 仓库的发布列表（成员可读，按时间倒序）。
pub async fn list_releases(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
) -> ApiResult<Json<Vec<ReleaseItem>>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;

    let rows = release::Entity::find()
        .filter(release::Column::RepoId.eq(repo_id))
        .filter(release::Column::DeletedAt.is_null())
        .order_by_desc(release::Column::CreatedAt)
        .all(&state.db)
        .await?;

    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let author_ids: Vec<i64> = rows.iter().map(|r| r.created_by).collect();
    let authors = git_identity::resolve_by_ids(&state.db, &author_ids).await?;
    let counts = asset_counts(&state, &ids).await?;

    let out = rows
        .into_iter()
        .map(|m| {
            let author = authors.get(&m.created_by).cloned();
            let cnt = counts.get(&m.id).copied().unwrap_or(0);
            ReleaseItem::from_model(m, author, cnt)
        })
        .collect();
    Ok(Json(out))
}

/// GET /releases/:id —— 发布详情（含产物附件列表）。
pub async fn get_release(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<ReleaseDetail>> {
    let rel = load_release(&state, id).await?;
    let repo = load_repo(&state, rel.repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;

    let author = git_identity::resolve_by_ids(&state.db, &[rel.created_by])
        .await?
        .get(&rel.created_by)
        .cloned();

    let assets: Vec<AttachmentView> = attachment::Entity::find()
        .filter(attachment::Column::TargetType.eq(attachment::TARGET_RELEASE))
        .filter(attachment::Column::TargetId.eq(id))
        .order_by_desc(attachment::Column::CreatedAt)
        .all(&state.db)
        .await?
        .into_iter()
        .map(AttachmentView::from)
        .collect();

    let item = ReleaseItem::from_model(rel, author, assets.len());
    Ok(Json(ReleaseDetail {
        release: item,
        assets,
    }))
}

/// POST /repos/:id/releases —— 建发布（owner/pm/dev）。tag 必须已存在，(repo,tag) 唯一。
pub async fn create_release(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Json(payload): Json<CreateReleasePayload>,
) -> ApiResult<Json<ReleaseItem>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;

    let tag_name = payload.tag_name.trim().to_string();
    let name = payload.name.trim().to_string();
    if tag_name.is_empty() {
        return Err(ApiError::BadRequest("tag 不能为空".into()));
    }
    if name.is_empty() {
        return Err(ApiError::BadRequest("发布标题不能为空".into()));
    }

    // 校验 tag 在仓库里真实存在
    let dp = repo.disk_path.clone();
    let tags = tokio::task::spawn_blocking(move || repo_browse::list_tags(&dp))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e.to_string())))?;
    if !tags.iter().any(|t| t.name == tag_name) {
        return Err(ApiError::BadRequest(format!("tag「{tag_name}」不存在")));
    }

    // (repo, tag) 唯一
    let dup = release::Entity::find()
        .filter(release::Column::RepoId.eq(repo_id))
        .filter(release::Column::TagName.eq(tag_name.clone()))
        .filter(release::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?;
    if dup.is_some() {
        return Err(ApiError::Conflict("该 tag 已发布".into()));
    }

    let now = time::now();
    let am = release::ActiveModel {
        org_id: Set(repo.org_id),
        repo_id: Set(repo_id),
        tag_name: Set(tag_name.clone()),
        name: Set(name.clone()),
        body: Set(payload.body.clone()),
        is_prerelease: Set(payload.is_prerelease),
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
            org_id: repo.org_id,
            actor_id: user.id,
            action: "release.create",
            target_type: "release",
            target_id: inserted.id,
            project_id: Some(repo.project_id),
            summary: format!("发布了「{}」（tag {}）", inserted.name, inserted.tag_name),
            before: None,
            after: Some(serde_json::json!({
                "tag_name": inserted.tag_name, "name": inserted.name,
            })),
        },
    )
    .await;

    // 通知仓库订阅者（fire-and-forget）
    repo_watch::notify_watchers(
        &state,
        repo_id,
        user.id,
        "repo_release",
        &format!("新发布 {}：{}", inserted.tag_name, inserted.name),
        Some(&format!("{} 发布了 {}", user.username, inserted.tag_name)),
        serde_json::json!({
            "repo_id": repo_id, "release_id": inserted.id, "tag_name": inserted.tag_name,
            "actor_id": user.id, "actor_name": user.username,
        }),
    )
    .await;

    let author = git_identity::resolve_by_ids(&state.db, &[user.id])
        .await?
        .get(&user.id)
        .cloned();
    Ok(Json(ReleaseItem::from_model(inserted, author, 0)))
}

/// PATCH /releases/:id —— 改发布标题/说明/预发布标记（owner/pm/dev）。
pub async fn update_release(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateReleasePayload>,
) -> ApiResult<Json<ReleaseItem>> {
    let rel = load_release(&state, id).await?;
    let repo = load_repo(&state, rel.repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;

    let mut am: release::ActiveModel = rel.into();
    if let Some(name) = payload.name {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(ApiError::BadRequest("发布标题不能为空".into()));
        }
        am.name = Set(name);
    }
    if let Some(body) = payload.body {
        am.body = Set(Some(body));
    }
    if let Some(pre) = payload.is_prerelease {
        am.is_prerelease = Set(pre);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    let author = git_identity::resolve_by_ids(&state.db, &[updated.created_by])
        .await?
        .get(&updated.created_by)
        .cloned();
    let cnt = asset_counts(&state, &[updated.id])
        .await?
        .get(&updated.id)
        .copied()
        .unwrap_or(0);
    Ok(Json(ReleaseItem::from_model(updated, author, cnt)))
}

/// DELETE /releases/:id —— 软删发布（owner/pm/dev）。产物附件保留可追溯。
pub async fn delete_release(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let rel = load_release(&state, id).await?;
    let repo = load_repo(&state, rel.repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;

    let summary = format!("删除了发布「{}」（tag {}）", rel.name, rel.tag_name);
    let mut am: release::ActiveModel = rel.into();
    am.deleted_at = Set(Some(time::now()));
    am.updated_at = Set(time::now());
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: repo.org_id,
            actor_id: user.id,
            action: "release.delete",
            target_type: "release",
            target_id: id,
            project_id: Some(repo.project_id),
            summary,
            before: None,
            after: None,
        },
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}
