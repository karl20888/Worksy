use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{pr_comment, pr_review, pull_request, repository, work_item},
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_pull,
        notify::lookup_email,
    },
    state::AppState,
    utils::time,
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

// ============ 详情 DTO ============

#[derive(Debug, Serialize)]
pub struct ReviewSummaryItem {
    pub reviewer_id: i64,
    pub state: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct PrCommentView {
    pub id: i64,
    pub author_id: i64,
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    pub commit_sha: Option<String>,
    pub body: String,
    pub created_at: String,
}

impl From<pr_comment::Model> for PrCommentView {
    fn from(m: pr_comment::Model) -> Self {
        Self {
            id: m.id,
            author_id: m.author_id,
            file_path: m.file_path,
            line_number: m.line_number,
            commit_sha: m.commit_sha,
            body: m.body,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct PrDetail {
    pub id: i64,
    pub repo_id: i64,
    pub project_id: i64,
    pub number: i64,
    pub title: String,
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: String,
    pub status: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub work_item_key: Option<String>,
    pub merged_by: Option<i64>,
    pub merged_at: Option<String>,
    pub merge_commit_sha: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub reviews: Vec<ReviewSummaryItem>,
    pub overview_comments: Vec<PrCommentView>,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePrPayload {
    pub title: Option<String>,
    pub description: Option<Option<String>>,
    pub target_branch: Option<String>,
    pub status: Option<String>,
}

/// 纯逻辑：输入按 created_at DESC 排好的 (reviewer_id, state, created_at_rfc3339)，
/// 每个 reviewer 仅保留首次出现（即最新）。保留遇到顺序。
pub(crate) fn latest_review_per_reviewer(
    rows: Vec<(i64, String, String)>,
) -> Vec<ReviewSummaryItem> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (reviewer_id, state, created_at) in rows {
        if seen.insert(reviewer_id) {
            out.push(ReviewSummaryItem {
                reviewer_id,
                state,
                created_at,
            });
        }
    }
    out
}

// ============ 详情 ============
// GET /api/pulls/:id
pub async fn get_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrDetail>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;

    // 关联工作项 key（若有）。
    let work_item_key = match pr.work_item_id {
        Some(wid) => work_item::Entity::find_by_id(wid)
            .one(&state.db)
            .await?
            .map(|w| w.key),
        None => None,
    };

    // 审批聚合：按 created_at DESC 查，纯函数取每 reviewer 最新。
    let review_rows = pr_review::Entity::find()
        .filter(pr_review::Column::PrId.eq(pr.id))
        .filter(pr_review::Column::DeletedAt.is_null())
        .order_by_desc(pr_review::Column::CreatedAt)
        .all(&state.db)
        .await?;
    let reviews = latest_review_per_reviewer(
        review_rows
            .into_iter()
            .map(|r| (r.reviewer_id, r.state, r.created_at.to_rfc3339()))
            .collect(),
    );

    // 概览评论：file_path IS NULL。
    let overview_comments: Vec<PrCommentView> = pr_comment::Entity::find()
        .filter(pr_comment::Column::PrId.eq(pr.id))
        .filter(pr_comment::Column::DeletedAt.is_null())
        .filter(pr_comment::Column::FilePath.is_null())
        .order_by_asc(pr_comment::Column::CreatedAt)
        .all(&state.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect();

    Ok(Json(PrDetail {
        id: pr.id,
        repo_id: pr.repo_id,
        project_id: repo.project_id,
        number: pr.number,
        title: pr.title,
        description: pr.description,
        source_branch: pr.source_branch,
        target_branch: pr.target_branch,
        status: pr.status,
        author_id: pr.author_id,
        work_item_id: pr.work_item_id,
        work_item_key,
        merged_by: pr.merged_by,
        merged_at: pr.merged_at.map(|t| t.to_rfc3339()),
        merge_commit_sha: pr.merge_commit_sha,
        created_at: pr.created_at.to_rfc3339(),
        updated_at: pr.updated_at.to_rfc3339(),
        reviews,
        overview_comments,
    }))
}

// ============ 更新 / 关闭 ============
// PATCH /api/pulls/:id
pub async fn update_pull(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<UpdatePrPayload>,
) -> ApiResult<Json<PrListItem>> {
    use crate::entity::project_member::{ROLE_OWNER, ROLE_PM};
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;

    // 关闭走特殊权限/状态校验。
    let closing = matches!(payload.status.as_deref(), Some(pull_request::STATUS_CLOSED));
    if let Some(st) = payload.status.as_deref() {
        if st != pull_request::STATUS_CLOSED {
            return Err(ApiError::BadRequest("仅支持把 status 改为 closed".into()));
        }
        if pr.status != pull_request::STATUS_OPEN {
            return Err(ApiError::Conflict("PR 非 open 态，不能关闭"));
        }
        // 关闭权限：作者本人 或 ROLE_OWNER/PM，super_admin 放行。
        let is_author = pr.author_id == user.id;
        if !is_author && !user.is_super_admin() {
            crate::auth::project_role::ensure_role_in(
                &state.db,
                repo.project_id,
                &user,
                &[ROLE_OWNER, ROLE_PM],
            )
            .await?;
        }
    }

    let now = time::now();
    let pr_id_v = pr.id;
    let pr_number = pr.number;
    let project_id = repo.project_id;
    let mut am: pull_request::ActiveModel = pr.into();
    if let Some(t) = payload.title {
        let t = t.trim().to_string();
        if t.is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
        am.title = Set(t);
    }
    if let Some(d) = payload.description {
        am.description = Set(d);
    }
    if let Some(tb) = payload.target_branch {
        let tb = tb.trim().to_string();
        if tb.is_empty() {
            return Err(ApiError::BadRequest("目标分支不能为空".into()));
        }
        am.target_branch = Set(tb);
    }
    if closing {
        am.status = Set(pull_request::STATUS_CLOSED.to_string());
    }
    am.updated_at = Set(now);
    let updated = am.update(&state.db).await?;

    if closing {
        audit::log(
            &state.db,
            AuditEntry {
                org_id: user.org_id,
                actor_id: user.id,
                action: audit::ACTION_PR_CLOSE,
                target_type: audit::TARGET_PULL_REQUEST,
                target_id: pr_id_v,
                project_id: Some(project_id),
                summary: format!("关闭 PR #{pr_number}"),
                before: None,
                after: None,
            },
        )
        .await;
    }

    Ok(Json(updated.into()))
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
#[cfg(test)]
mod tests {
    use super::latest_review_per_reviewer;
    use super::normalize_comment_anchor;

    #[test]
    fn reviews_keep_latest_per_reviewer() {
        // 入参按 created_at DESC 排好（handler 用 order_by_desc 查出）。
        let rows = vec![
            (10_i64, "approved".to_string(), "2026-06-02T12:00:00+08:00".to_string()),
            (10, "commented".to_string(), "2026-06-02T11:00:00+08:00".to_string()),
            (20, "changes_requested".to_string(), "2026-06-02T10:30:00+08:00".to_string()),
        ];
        let agg = latest_review_per_reviewer(rows);
        let r10 = agg.iter().find(|r| r.reviewer_id == 10).unwrap();
        assert_eq!(r10.state, "approved");
        let r20 = agg.iter().find(|r| r.reviewer_id == 20).unwrap();
        assert_eq!(r20.state, "changes_requested");
        assert_eq!(agg.len(), 2);
    }

    #[test]
    fn comment_anchor_rules() {
        // 概览评论：都为空 → Ok(None)
        assert!(matches!(normalize_comment_anchor(None, None), Ok(None)));
        // 行内：file_path + line_number 齐 → Ok(Some)
        assert!(matches!(
            normalize_comment_anchor(Some("a.rs".into()), Some(3)),
            Ok(Some((_, 3)))
        ));
        // 只给 file_path 缺 line → Err
        assert!(normalize_comment_anchor(Some("a.rs".into()), None).is_err());
        // 只给 line 缺 file_path → Err
        assert!(normalize_comment_anchor(None, Some(3)).is_err());
    }
}

// ===== commits / diff =====

#[derive(Debug, Serialize)]
pub struct PrCommitsResponse {
    pub commits: Vec<crate::services::repo_browse::CommitSummary>,
}

#[derive(Debug, Serialize)]
pub struct PrDiffResponse {
    pub source_branch: String,
    pub target_branch: String,
    pub files: Vec<crate::services::repo_browse::FileDiff>,
}

// GET /api/pulls/:id/commits
pub async fn pull_commits(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrCommitsResponse>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let disk = repo.disk_path.clone();
    let (s, t) = (pr.source_branch.clone(), pr.target_branch.clone());
    let commits = tokio::task::spawn_blocking(move || git_pull::pr_commits(&disk, &s, &t))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(ApiError::Internal)?;
    Ok(Json(PrCommitsResponse { commits }))
}

// GET /api/pulls/:id/diff
pub async fn pull_diff(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<PrDiffResponse>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let disk = repo.disk_path.clone();
    let (s, t) = (pr.source_branch.clone(), pr.target_branch.clone());
    let (s2, t2) = (s.clone(), t.clone());
    let files = tokio::task::spawn_blocking(move || git_pull::pr_cumulative_diff(&disk, &s2, &t2))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(ApiError::Internal)?;
    Ok(Json(PrDiffResponse {
        source_branch: s,
        target_branch: t,
        files,
    }))
}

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

// ===== normalize_comment_anchor =====

/// 行内锚点规则：file_path 与 line_number 必须同时给或同时不给。
/// 返回 Ok(None)=概览评论；Ok(Some((file_path,line)))=行内；Err=非法组合。
pub(crate) fn normalize_comment_anchor(
    file_path: Option<String>,
    line_number: Option<i32>,
) -> ApiResult<Option<(String, i32)>> {
    match (file_path, line_number) {
        (None, None) => Ok(None),
        (Some(f), Some(l)) => Ok(Some((f, l))),
        _ => Err(ApiError::BadRequest(
            "行内评论须同时提供 file_path 与 line_number".into(),
        )),
    }
}

// ===== reviews =====

#[derive(Debug, Deserialize)]
pub struct CreateReviewPayload {
    pub state: String,
    pub body: Option<String>,
}

// POST /api/pulls/:id/reviews
pub async fn create_review(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<CreateReviewPayload>,
) -> ApiResult<Json<ReviewSummaryItem>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    if !pr_review::is_valid_state(&payload.state) {
        return Err(ApiError::BadRequest("审批态非法".into()));
    }
    // merged/closed 的 PR 不可再审批。
    if pr.status != pull_request::STATUS_OPEN {
        return Err(ApiError::Conflict("PR 非 open 态，不能提交审批"));
    }
    let now = time::now();
    let am = pr_review::ActiveModel {
        org_id: Set(user.org_id),
        pr_id: Set(pr.id),
        reviewer_id: Set(user.id),
        state: Set(payload.state.clone()),
        body: Set(payload.body.clone()),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // 通知 PR author（自己审自己不通知）。fire-and-forget。
    if pr.author_id != user.id {
        let email = lookup_email(&state.db, pr.author_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                pr.author_id,
                "pr_reviewed",
                &format!("PR #{} 收到审批: {}", pr.number, payload.state),
                payload.body.as_deref(),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                    "state": payload.state,
                }),
                email.as_deref(),
            )
            .await;
    }

    Ok(Json(ReviewSummaryItem {
        reviewer_id: inserted.reviewer_id,
        state: inserted.state,
        created_at: inserted.created_at.to_rfc3339(),
    }))
}

// ===== comments =====

#[derive(Debug, Deserialize)]
pub struct CreateCommentPayload {
    pub body: String,
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    pub commit_sha: Option<String>,
}

// GET /api/pulls/:id/comments
pub async fn list_comments(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
) -> ApiResult<Json<Vec<PrCommentView>>> {
    let (pr, _repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let rows = pr_comment::Entity::find()
        .filter(pr_comment::Column::PrId.eq(pr.id))
        .filter(pr_comment::Column::DeletedAt.is_null())
        .order_by_asc(pr_comment::Column::CreatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

// POST /api/pulls/:id/comments
pub async fn create_comment(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(pr_id): Path<i64>,
    Json(payload): Json<CreateCommentPayload>,
) -> ApiResult<Json<PrCommentView>> {
    let (pr, repo) = load_pr_as_member(&state, pr_id, &user).await?;
    let body = payload.body.trim().to_string();
    if body.is_empty() {
        return Err(ApiError::BadRequest("评论内容不能为空".into()));
    }
    let anchor = normalize_comment_anchor(payload.file_path, payload.line_number)?;
    let (file_path, line_number) = match anchor {
        Some((f, l)) => (Some(f), Some(l)),
        None => (None, None),
    };
    let now = time::now();
    let am = pr_comment::ActiveModel {
        org_id: Set(user.org_id),
        pr_id: Set(pr.id),
        author_id: Set(user.id),
        file_path: Set(file_path),
        line_number: Set(line_number),
        commit_sha: Set(payload.commit_sha),
        body: Set(body.clone()),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    // 通知 PR author（自己评论自己不通知）。fire-and-forget。
    if pr.author_id != user.id {
        let email = lookup_email(&state.db, pr.author_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                pr.author_id,
                "pr_commented",
                &format!("PR #{} 有新评论", pr.number),
                Some(&body),
                serde_json::json!({
                    "repo_id": repo.id, "pr_id": pr.id, "pr_number": pr.number,
                }),
                email.as_deref(),
            )
            .await;
    }

    Ok(Json(inserted.into()))
}
