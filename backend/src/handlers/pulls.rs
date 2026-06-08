use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{pull_request, repository, work_item},
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_pull,
        notify::lookup_email,
    },
    state::AppState,
};

const PER_PAGE: u64 = 30;

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreatePrPayload {
    pub title: String,
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: Option<String>,
    pub work_item_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ListPrQuery {
    pub status: Option<String>,
    pub page: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct PrListItem {
    pub id: i64,
    pub number: i64,
    pub title: String,
    pub status: String,
    pub source_branch: String,
    pub target_branch: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<pull_request::Model> for PrListItem {
    fn from(m: pull_request::Model) -> Self {
        Self {
            id: m.id,
            number: m.number,
            title: m.title,
            status: m.status,
            source_branch: m.source_branch,
            target_branch: m.target_branch,
            author_id: m.author_id,
            work_item_id: m.work_item_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PrListResponse {
    pub page: u64,
    pub per_page: u64,
    pub has_more: bool,
    pub items: Vec<PrListItem>,
}

// ============ 内部辅助 ============

/// 定位未软删仓库 + 校验成员，返回 repo。
async fn load_repo_as_member(
    state: &AppState,
    repo_id: i64,
    user: &CurrentUser,
) -> ApiResult<repository::Model> {
    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok(repo)
}

/// 定位 PR（未软删）+ 其 repo + 校验成员，返回 (pr, repo)。供详情/子资源复用。
pub(crate) async fn load_pr_as_member(
    state: &AppState,
    pr_id: i64,
    user: &CurrentUser,
) -> ApiResult<(pull_request::Model, repository::Model)> {
    let pr = pull_request::Entity::find_by_id(pr_id)
        .filter(pull_request::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("pull_request"))?;
    let repo = repository::Entity::find_by_id(pr.repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok((pr, repo))
}

// ============ 创建 PR ============
// POST /api/repos/:id/pulls
pub async fn create_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Json(payload): Json<CreatePrPayload>,
) -> ApiResult<Json<PrListItem>> {
    let repo = load_repo_as_member(&state, repo_id, &user).await?;

    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    let source = payload.source_branch.trim().to_string();
    let target = payload
        .target_branch
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| repo.default_branch.clone());
    if source.is_empty() {
        return Err(ApiError::BadRequest("源分支不能为空".into()));
    }
    if source == target {
        return Err(ApiError::BadRequest("源分支与目标分支不能相同".into()));
    }

    // 两分支必须存在（git2 只读校验，spawn_blocking）。
    let disk_path = repo.disk_path.clone();
    let (s, t) = (source.clone(), target.clone());
    let exists = tokio::task::spawn_blocking(move || -> anyhow::Result<(bool, bool)> {
        let g = git2::Repository::open(&disk_path)?;
        let se = g.revparse_single(&format!("refs/heads/{s}")).is_ok();
        let te = g.revparse_single(&format!("refs/heads/{t}")).is_ok();
        Ok((se, te))
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
    .map_err(ApiError::Internal)?;
    if !exists.0 {
        return Err(ApiError::BadRequest("源分支不存在".into()));
    }
    if !exists.1 {
        return Err(ApiError::BadRequest("目标分支不存在".into()));
    }

    // work_item_id 校验属于同项目。
    if let Some(wid) = payload.work_item_id {
        let wi = work_item::Entity::find_by_id(wid)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .ok_or_else(|| ApiError::BadRequest("关联工作项不存在".into()))?;
        if wi.project_id != repo.project_id {
            return Err(ApiError::BadRequest("关联工作项不属于本项目".into()));
        }
    }

    let pr = git_pull::create_pull_request(
        &state.db,
        user.org_id,
        repo.id,
        title.clone(),
        payload.description,
        source.clone(),
        target.clone(),
        user.id,
        payload.work_item_id,
    )
    .await?;

    // 审计 fire-and-forget。
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_PR_CREATE,
            target_type: audit::TARGET_PULL_REQUEST,
            target_id: pr.id,
            project_id: Some(repo.project_id),
            summary: format!("创建 PR #{} {}", pr.number, title),
            before: None,
            after: Some(serde_json::json!({
                "repo_id": repo.id, "source": source, "target": target,
            })),
        },
    )
    .await;

    // 通知 reviewer 候选（ROLE_OWNER/PM），自己不通知。fire-and-forget。
    notify_reviewers_pr_created(&state, &repo, &pr, &user).await;

    Ok(Json(pr.into()))
}

/// 通知项目内 owner/pm 有新 PR（不含作者本人）。失败静默。
async fn notify_reviewers_pr_created(
    state: &AppState,
    repo: &repository::Model,
    pr: &pull_request::Model,
    actor: &CurrentUser,
) {
    use crate::entity::project_member::{self, ROLE_OWNER, ROLE_PM};
    let Ok(members) = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(repo.project_id))
        .filter(project_member::Column::Role.is_in([ROLE_OWNER, ROLE_PM]))
        .all(&state.db)
        .await
    else {
        return;
    };
    for m in members {
        if m.user_id == actor.id {
            continue;
        }
        let email = lookup_email(&state.db, m.user_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                m.user_id,
                "pr_created",
                &format!("新 PR #{}: {}", pr.number, pr.title),
                Some(&format!(
                    "{} 发起了从 {} 到 {} 的 PR",
                    actor.username, pr.source_branch, pr.target_branch
                )),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                }),
                email.as_deref(),
            )
            .await;
    }
}

// ============ PR 列表 ============
// GET /api/repos/:id/pulls?status=&page=
pub async fn list_pulls(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Query(q): Query<ListPrQuery>,
) -> ApiResult<Json<PrListResponse>> {
    let repo = load_repo_as_member(&state, repo_id, &user).await?;
    let page = q.page.unwrap_or(1).max(1);

    let mut query = pull_request::Entity::find()
        .filter(pull_request::Column::RepoId.eq(repo.id))
        .filter(pull_request::Column::DeletedAt.is_null());
    if let Some(st) = q.status.as_deref().filter(|s| !s.is_empty()) {
        if !pull_request::is_valid_status(st) {
            return Err(ApiError::BadRequest("status 非法".into()));
        }
        query = query.filter(pull_request::Column::Status.eq(st));
    }
    let rows = query
        .order_by_desc(pull_request::Column::CreatedAt)
        .offset((page - 1) * PER_PAGE)
        .limit(PER_PAGE + 1)
        .all(&state.db)
        .await?;
    let has_more = rows.len() as u64 > PER_PAGE;
    let items: Vec<PrListItem> = rows
        .into_iter()
        .take(PER_PAGE as usize)
        .map(Into::into)
        .collect();
    Ok(Json(PrListResponse {
        page,
        per_page: PER_PAGE,
        has_more,
        items,
    }))
}
