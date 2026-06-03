use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        repository,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_repo_admin,
    },
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateRepoPayload {
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub default_branch: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateRepoPayload {
    pub name: Option<String>,
    pub description: Option<String>,
    pub default_branch: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RepoView {
    pub id: i64,
    pub project_id: i64,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
    pub default_branch: String,
    pub created_by: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl RepoView {
    fn from_model(m: repository::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            slug: m.slug,
            name: m.name,
            description: m.description,
            default_branch: m.default_branch,
            created_by: m.created_by,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

const WRITE_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV];

pub async fn list_repos(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<RepoView>>> {
    ensure_member(&state.db, project_id, &user).await?;
    let rows = repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(project_id))
        .filter(repository::Column::DeletedAt.is_null())
        .order_by_desc(repository::Column::UpdatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(RepoView::from_model).collect()))
}

pub async fn create_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateRepoPayload>,
) -> ApiResult<Json<RepoView>> {
    ensure_role_in(&state.db, project_id, &user, WRITE_ROLES).await?;

    let proj = project::Entity::find_by_id(project_id)
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    if !git_repo_admin::is_valid_slug(&payload.slug) {
        return Err(ApiError::BadRequest(
            "slug 必须是 1-64 位小写字母/数字/连字符，且不以连字符首尾".into(),
        ));
    }
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 255 {
        return Err(ApiError::BadRequest("仓库名称长度需在 1-255".into()));
    }
    let default_branch = payload
        .default_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("main")
        .to_string();

    if !git_repo_admin::is_valid_branch_name(&default_branch) {
        return Err(ApiError::BadRequest(
            "default_branch 含非法字符或格式".into(),
        ));
    }

    let dup = repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(project_id))
        .filter(repository::Column::Slug.eq(&payload.slug))
        .filter(repository::Column::DeletedAt.is_null())
        .count(&state.db)
        .await?;
    if dup > 0 {
        return Err(ApiError::Conflict("仓库 slug 已存在"));
    }

    let disk_path =
        git_repo_admin::disk_path_for(&state.config.upload_dir, &proj.key, &payload.slug);
    let disk_path_str = disk_path.to_string_lossy().to_string();

    // git init --bare（同步阻塞，丢 spawn_blocking）。
    let dp = disk_path.clone();
    let branch_for_init = default_branch.clone();
    tokio::task::spawn_blocking(move || git_repo_admin::init_bare(&dp, &branch_for_init))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;

    let now = time::now();
    let am = repository::ActiveModel {
        org_id: Set(user.org_id),
        project_id: Set(project_id),
        slug: Set(payload.slug.clone()),
        name: Set(name.to_string()),
        description: Set(payload.description.clone()),
        default_branch: Set(default_branch),
        disk_path: Set(disk_path_str),
        next_pr_number: Set(1),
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
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REPO_CREATE,
            target_type: audit::TARGET_REPOSITORY,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!("创建了仓库「{}」({})", inserted.name, inserted.slug),
            before: None,
            after: Some(serde_json::json!({ "slug": inserted.slug, "name": inserted.name })),
        },
    )
    .await;

    Ok(Json(RepoView::from_model(inserted)))
}

async fn load_repo(state: &AppState, id: i64) -> ApiResult<repository::Model> {
    repository::Entity::find_by_id(id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))
}

pub async fn get_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<RepoView>> {
    let repo = load_repo(&state, id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;
    Ok(Json(RepoView::from_model(repo)))
}

pub async fn update_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateRepoPayload>,
) -> ApiResult<Json<RepoView>> {
    let repo = load_repo(&state, id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let mut am: repository::ActiveModel = repo.into();
    if let Some(name) = payload.name {
        let n = name.trim();
        if n.is_empty() || n.chars().count() > 255 {
            return Err(ApiError::BadRequest("仓库名称长度需在 1-255".into()));
        }
        am.name = Set(n.to_string());
    }
    if let Some(desc) = payload.description {
        am.description = Set(Some(desc));
    }
    if let Some(branch) = payload.default_branch {
        let b = branch.trim();
        if !git_repo_admin::is_valid_branch_name(b) {
            return Err(ApiError::BadRequest(
                "default_branch 含非法字符或格式".into(),
            ));
        }
        am.default_branch = Set(b.to_string());
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(RepoView::from_model(updated)))
}

pub async fn delete_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = load_repo(&state, id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let project_id = repo.project_id;
    let slug = repo.slug.clone();
    let name = repo.name.clone();
    let mut am: repository::ActiveModel = repo.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REPO_DELETE,
            target_type: audit::TARGET_REPOSITORY,
            target_id: id,
            project_id: Some(project_id),
            summary: format!("删除了仓库「{}」({})", name, slug),
            before: Some(serde_json::json!({ "slug": slug, "name": name })),
            after: None,
        },
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}
