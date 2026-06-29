use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        repo_watcher, repository,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        git_repo_admin, repo_browse, repo_grep,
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
    /// 默认分支最后提交（仅 list_repos 填充，详情接口为 None）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_commit: Option<repo_browse::EntryLastCommit>,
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
            last_commit: None,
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
    // 每仓取默认分支最后提交（git2 同步，逐仓 spawn_blocking 串行取；单仓异常返回 None 不拖垮列表）
    let mut views: Vec<RepoView> = Vec::with_capacity(rows.len());
    let mut emails: Vec<String> = Vec::new();
    for m in rows {
        let dp = m.disk_path.clone();
        let db = m.default_branch.clone();
        let last = tokio::task::spawn_blocking(move || repo_browse::repo_last_commit(&dp, &db))
            .await
            .unwrap_or(None);
        if let Some(lc) = &last {
            emails.push(lc.author_email.clone());
        }
        let mut v = RepoView::from_model(m);
        v.last_commit = last;
        views.push(v);
    }
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for v in views.iter_mut() {
        if let Some(lc) = v.last_commit.as_mut() {
            lc.author_user = map
                .get(&crate::services::git_identity::email_key(&lc.author_email))
                .cloned();
        }
    }
    Ok(Json(views))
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

    // 装分支保护 pre-receive 钩子（新仓无规则，写空 conf；后续规则变更再重写）
    let dp_hook = disk_path_str.clone();
    if let Err(e) =
        tokio::task::spawn_blocking(move || crate::services::git_protection::sync(&dp_hook, &[]))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))?
    {
        tracing::warn!("建仓装保护钩子失败(忽略): {e}");
    }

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

#[derive(Debug, Deserialize)]
pub struct ImportRepoPayload {
    pub url: String,
    pub slug: String,
    pub name: Option<String>,
    pub description: Option<String>,
}

/// POST /projects/:id/repos/import —— 从外部 URL 克隆为裸仓库（owner/pm/dev）。
pub async fn import_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<ImportRepoPayload>,
) -> ApiResult<Json<RepoView>> {
    ensure_role_in(&state.db, project_id, &user, WRITE_ROLES).await?;
    let proj = project::Entity::find_by_id(project_id)
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    // 仅放行 http/https，降低 SSRF 面
    let url = payload.url.trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(ApiError::BadRequest("仅支持 http/https 仓库地址".into()));
    }
    if !git_repo_admin::is_valid_slug(&payload.slug) {
        return Err(ApiError::BadRequest(
            "slug 必须是 1-64 位小写字母/数字/连字符，且不以连字符首尾".into(),
        ));
    }
    let name = payload
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&payload.slug)
        .to_string();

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

    // 克隆（阻塞，丢 spawn_blocking）+ 探测默认分支
    let dp = disk_path.clone();
    let url_c = url.clone();
    tokio::task::spawn_blocking(move || git_repo_admin::clone_bare(&url_c, &dp))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;
    let dp2 = disk_path.clone();
    let default_branch =
        tokio::task::spawn_blocking(move || git_repo_admin::detect_default_branch(&dp2))
            .await
            .unwrap_or_else(|_| "main".to_string());

    let now = time::now();
    let inserted = repository::ActiveModel {
        org_id: Set(user.org_id),
        project_id: Set(project_id),
        slug: Set(payload.slug.clone()),
        name: Set(name),
        description: Set(payload.description.clone()),
        default_branch: Set(default_branch),
        disk_path: Set(disk_path_str.clone()),
        next_pr_number: Set(1),
        created_by: Set(user.id),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&state.db)
    .await?;

    // 装分支保护钩子（导入仓库同样需要）
    let dp_hook = disk_path_str.clone();
    if let Err(e) =
        tokio::task::spawn_blocking(move || crate::services::git_protection::sync(&dp_hook, &[]))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))?
    {
        tracing::warn!("导入仓库装保护钩子失败(忽略): {e}");
    }

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_REPO_CREATE,
            target_type: audit::TARGET_REPOSITORY,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!("导入了仓库「{}」({})", inserted.name, inserted.slug),
            before: None,
            after: Some(serde_json::json!({
                "slug": inserted.slug,
                "imported_from": git_repo_admin::redact_url(&url),
            })),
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

#[derive(Debug, Deserialize)]
pub struct CreateBranchPayload {
    pub name: String,
    /// 起点 ref（分支名/tag/sha），缺省用仓库默认分支
    pub from: Option<String>,
}

/// POST /repos/:id/branches —— 网页建分支（owner/pm/dev）。
pub async fn create_branch(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Json(payload): Json<CreateBranchPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let name = payload.name.trim().to_string();
    if !git_repo_admin::is_valid_branch_name(&name) {
        return Err(ApiError::BadRequest("分支名含非法字符或格式".into()));
    }
    let from = payload
        .from
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&repo.default_branch)
        .to_string();
    let dp = repo.disk_path.clone();
    let name_c = name.clone();
    let sha = tokio::task::spawn_blocking(move || {
        crate::services::git_branch::create_branch(&dp, &name_c, &from)
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;
    Ok(Json(json!({ "name": name, "sha": sha })))
}

/// DELETE /repos/:id/branches?name=xxx —— 网页删分支（owner/pm/dev）。禁删默认分支。
pub async fn delete_branch(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    let name = q
        .r#ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::BadRequest("缺少 ref（分支名）".into()))?
        .to_string();
    if name == repo.default_branch {
        return Err(ApiError::BadRequest("不能删除默认分支".into()));
    }
    let dp = repo.disk_path.clone();
    tokio::task::spawn_blocking(move || crate::services::git_branch::delete_branch(&dp, &name))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;
    Ok(Json(json!({ "ok": true })))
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

// ─── 浏览端点（M2-4） ────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct RefQuery {
    pub r#ref: Option<String>,
    pub page: Option<usize>,
    pub path: Option<String>,
    pub raw: Option<u8>,
}

impl RefQuery {
    /// 解析 ref：缺失或空白（前端常发 `ref=`）一律回落到仓库默认分支。
    /// 否则空串会被 git2 当作 revision specifier 解析，炸 `Invalid pattern ''`。
    fn resolve_ref(&self, default_branch: &str) -> String {
        match self.r#ref.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(r) => r.to_string(),
            None => default_branch.to_string(),
        }
    }
}

/// 取未软删仓库 + 成员鉴权，返回 (disk_path, default_branch)。读权限=任意项目成员。
async fn load_repo_for_read(
    state: &AppState,
    repo_id: i64,
    user: &CurrentUser,
) -> ApiResult<(String, String)> {
    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("仓库"))?;
    ensure_member(&state.db, repo.project_id, user).await?;
    Ok((repo.disk_path, repo.default_branch))
}

/// git2 错误 → ApiError：NotFound 路径/对象不存在归 404，其它归 500。
fn git_err(e: git2::Error) -> ApiError {
    match e.code() {
        git2::ErrorCode::NotFound => ApiError::NotFound("git 对象"),
        _ => ApiError::Internal(anyhow::anyhow!(e.to_string())),
    }
}

/// 批量把 commit 的 git author_email 解析成 Worksy 用户并回填 author_user。
async fn enrich_commit_authors(
    state: &AppState,
    commits: &mut [repo_browse::CommitSummary],
) -> ApiResult<()> {
    let emails: Vec<String> = commits.iter().map(|c| c.author_email.clone()).collect();
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for c in commits.iter_mut() {
        c.author_user = map
            .get(&crate::services::git_identity::email_key(&c.author_email))
            .cloned();
    }
    Ok(())
}

pub async fn list_branches(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let db_clone = default_branch.clone();
    let branches =
        tokio::task::spawn_blocking(move || repo_browse::list_branches(&disk_path, &db_clone))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    Ok(Json(
        json!({ "default_branch": default_branch, "branches": branches }),
    ))
}

pub async fn list_commits(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitPage>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let page = q.page.unwrap_or(1);
    let mut result =
        tokio::task::spawn_blocking(move || repo_browse::list_commits(&disk_path, &r#ref, page))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    enrich_commit_authors(&state, &mut result.commits).await?;
    Ok(Json(result))
}

pub async fn get_commit(
    State(state): State<AppState>,
    Path((repo_id, sha)): Path<(i64, String)>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitDetail>> {
    let (disk_path, _) = load_repo_for_read(&state, repo_id, &user).await?;
    let mut detail =
        tokio::task::spawn_blocking(move || repo_browse::commit_detail(&disk_path, &sha))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    let map = crate::services::git_identity::resolve_by_emails(
        &state.db,
        std::slice::from_ref(&detail.author_email),
    )
    .await?;
    detail.author_user = map
        .get(&crate::services::git_identity::email_key(
            &detail.author_email,
        ))
        .cloned();
    Ok(Json(detail))
}

pub async fn list_files(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::FileList>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let files =
        tokio::task::spawn_blocking(move || repo_browse::list_all_files(&disk_path, &r#ref))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    if files.truncated {
        tracing::warn!(repo_id, "文件列表超过 {} 截断", repo_browse::MAX_FILE_LIST);
    }
    Ok(Json(files))
}

pub async fn file_history(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CommitPage>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let path = q
        .path
        .ok_or_else(|| ApiError::BadRequest("缺少 path".into()))?;
    let page = q.page.unwrap_or(1);
    let mut result = tokio::task::spawn_blocking(move || {
        repo_browse::file_history(&disk_path, &r#ref, &path, page)
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
    .map_err(git_err)?;
    enrich_commit_authors(&state, &mut result.commits).await?;
    Ok(Json(result))
}

pub async fn get_blame(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::BlameResult>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let path = q
        .path
        .ok_or_else(|| ApiError::BadRequest("缺少 path".into()))?;
    let result =
        tokio::task::spawn_blocking(move || repo_browse::blame_file(&disk_path, &r#ref, &path))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    Ok(Json(result))
}

pub async fn list_tags(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<repo_browse::TagItem>>> {
    let (disk_path, _) = load_repo_for_read(&state, repo_id, &user).await?;
    let tags = tokio::task::spawn_blocking(move || repo_browse::list_tags(&disk_path))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    Ok(Json(tags))
}

pub async fn get_readme(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let found = tokio::task::spawn_blocking(move || repo_browse::get_readme(&disk_path, &r#ref))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        .map_err(git_err)?;
    match found {
        Some((path, content)) => Ok(Json(json!({ "path": path, "content": content }))),
        None => Ok(Json(serde_json::Value::Null)),
    }
}

pub async fn get_tree(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let path = q.path.unwrap_or_default();
    let ref_for_resp = r#ref.clone();
    let path_for_resp = path.clone();
    let entries =
        match tokio::task::spawn_blocking(move || repo_browse::get_tree(&disk_path, &r#ref, &path))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
        {
            Ok(v) => v,
            Err(e) if e.code() == git2::ErrorCode::NotFound => Vec::new(),
            Err(e) => return Err(git_err(e)),
        };
    Ok(Json(
        json!({ "ref": ref_for_resp, "path": path_for_resp, "entries": entries }),
    ))
}

pub async fn contributors(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<repo_browse::Contributor>>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let db_clone = default_branch.clone();
    let mut list =
        tokio::task::spawn_blocking(move || repo_browse::contributors(&disk_path, &db_clone))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    let emails: Vec<String> = list.iter().map(|c| c.author_email.clone()).collect();
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for c in list.iter_mut() {
        c.author_user = map
            .get(&crate::services::git_identity::email_key(&c.author_email))
            .cloned();
    }
    Ok(Json(list))
}

pub async fn language_stats(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<repo_browse::LanguageStat>>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let langs =
        tokio::task::spawn_blocking(move || repo_browse::language_stats(&disk_path, &r#ref))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    Ok(Json(langs))
}

pub async fn repo_overview(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::RepoOverview>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let db_clone = default_branch.clone();
    let mut ov =
        tokio::task::spawn_blocking(move || repo_browse::repo_overview(&disk_path, &db_clone))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    if let Some(lc) = ov.last_commit.as_mut() {
        let map = crate::services::git_identity::resolve_by_emails(
            &state.db,
            std::slice::from_ref(&lc.author_email),
        )
        .await?;
        lc.author_user = map
            .get(&crate::services::git_identity::email_key(&lc.author_email))
            .cloned();
    }
    Ok(Json(ov))
}

#[derive(Debug, Deserialize)]
pub struct CompareQuery {
    pub base: String,
    pub head: String,
}

/// GET /repos/:id/compare?base=&head= —— 比较任意两点 diff。
pub async fn compare(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<CompareQuery>,
    user: CurrentUser,
) -> ApiResult<Json<repo_browse::CompareResult>> {
    let (disk_path, _) = load_repo_for_read(&state, repo_id, &user).await?;
    let base = q.base.trim().to_string();
    let head = q.head.trim().to_string();
    if base.is_empty() || head.is_empty() {
        return Err(ApiError::BadRequest("base 与 head 不能为空".into()));
    }
    let result =
        tokio::task::spawn_blocking(move || repo_browse::compare(&disk_path, &base, &head))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    Ok(Json(result))
}

pub async fn get_tree_rich(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let path = q.path.unwrap_or_default();
    let ref_for_resp = r#ref.clone();
    let path_for_resp = path.clone();
    let mut entries = match tokio::task::spawn_blocking(move || {
        repo_browse::tree_with_last_commits(&disk_path, &r#ref, &path)
    })
    .await
    .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
    {
        Ok(v) => v,
        Err(e) if e.code() == git2::ErrorCode::NotFound => Vec::new(),
        Err(e) => return Err(git_err(e)),
    };
    // 批量解析每个 entry 最后提交的作者
    let emails: Vec<String> = entries
        .iter()
        .filter_map(|e| e.last_commit.as_ref().map(|c| c.author_email.clone()))
        .collect();
    let map = crate::services::git_identity::resolve_by_emails(&state.db, &emails).await?;
    for e in entries.iter_mut() {
        if let Some(lc) = e.last_commit.as_mut() {
            lc.author_user = map
                .get(&crate::services::git_identity::email_key(&lc.author_email))
                .cloned();
        }
    }
    Ok(Json(
        json!({ "ref": ref_for_resp, "path": path_for_resp, "entries": entries }),
    ))
}

pub async fn get_blob(
    State(state): State<AppState>,
    Path(repo_id): Path<i64>,
    Query(q): Query<RefQuery>,
    user: CurrentUser,
) -> ApiResult<Response> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let r#ref = q.resolve_ref(&default_branch);
    let path = q
        .path
        .ok_or_else(|| ApiError::BadRequest("缺少 path".into()))?;
    if q.raw == Some(1) {
        let r2 = r#ref.clone();
        let p2 = path.clone();
        let bytes =
            tokio::task::spawn_blocking(move || repo_browse::raw_blob_bytes(&disk_path, &r2, &p2))
                .await
                .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
                .map_err(git_err)?;
        let filename = path.rsplit('/').next().unwrap_or("file");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", filename)) {
            headers.insert(header::CONTENT_DISPOSITION, cd);
        }
        return Ok((StatusCode::OK, headers, Body::from(bytes)).into_response());
    }
    let blob =
        tokio::task::spawn_blocking(move || repo_browse::get_blob(&disk_path, &r#ref, &path))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!(e)))?
            .map_err(git_err)?;
    Ok(Json(blob).into_response())
}

// ============ iter/17 仓库订阅（watch） ============

#[derive(Debug, Serialize)]
pub struct WatchStatus {
    pub watching: bool,
    pub count: u64,
}

/// GET /repos/:id/watch —— 我是否订阅该仓库 + 订阅总数（成员可读）。
pub async fn get_watch_status(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
) -> ApiResult<Json<WatchStatus>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;

    let count = repo_watcher::Entity::find()
        .filter(repo_watcher::Column::RepoId.eq(repo_id))
        .count(&state.db)
        .await?;
    let mine = repo_watcher::Entity::find_by_id((repo_id, user.id))
        .one(&state.db)
        .await?
        .is_some();
    Ok(Json(WatchStatus {
        watching: mine,
        count,
    }))
}

/// POST /repos/:id/watch —— 订阅仓库（成员，幂等）。
pub async fn watch_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
) -> ApiResult<Json<WatchStatus>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;

    if repo_watcher::Entity::find_by_id((repo_id, user.id))
        .one(&state.db)
        .await?
        .is_none()
    {
        let am = repo_watcher::ActiveModel {
            repo_id: Set(repo_id),
            user_id: Set(user.id),
            org_id: Set(repo.org_id),
            created_at: Set(time::now()),
        };
        am.insert(&state.db).await?;
    }
    let count = repo_watcher::Entity::find()
        .filter(repo_watcher::Column::RepoId.eq(repo_id))
        .count(&state.db)
        .await?;
    Ok(Json(WatchStatus {
        watching: true,
        count,
    }))
}

/// DELETE /repos/:id/watch —— 取消订阅（成员，幂等）。
pub async fn unwatch_repo(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
) -> ApiResult<Json<WatchStatus>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;

    repo_watcher::Entity::delete_by_id((repo_id, user.id))
        .exec(&state.db)
        .await?;
    let count = repo_watcher::Entity::find()
        .filter(repo_watcher::Column::RepoId.eq(repo_id))
        .count(&state.db)
        .await?;
    Ok(Json(WatchStatus {
        watching: false,
        count,
    }))
}

// ============ iter/17 单仓代码搜索（git grep） ============

#[derive(Debug, Deserialize)]
pub struct CodeSearchQuery {
    pub q: String,
    /// 搜索的 ref（分支/tag/sha），缺省用默认分支
    pub r#ref: Option<String>,
}

/// GET /repos/:id/search?q=&ref= —— 在指定 ref 上 git grep（成员可读，固定字符串匹配）。
pub async fn code_search(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Query(q): Query<CodeSearchQuery>,
) -> ApiResult<Json<repo_grep::GrepResult>> {
    let (disk_path, default_branch) = load_repo_for_read(&state, repo_id, &user).await?;
    let query = q.q.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::BadRequest("搜索词不能为空".into()));
    }
    if query.chars().count() > 256 {
        return Err(ApiError::BadRequest("搜索词过长".into()));
    }
    let r#ref = q
        .r#ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_branch)
        .to_string();
    // 🔒 安全关键：ref 是 git grep 的位置参数，以 `-` 开头会被当 option 解析
    // （--open-files-in-pager=<cmd> 可命令注入 RCE）。白名单校验拒空/拒 leading `-`/限字符集。
    if !git_repo_admin::is_valid_branch_name(&r#ref) {
        return Err(ApiError::BadRequest("ref 含非法字符".into()));
    }

    let result =
        tokio::task::spawn_blocking(move || repo_grep::grep(&disk_path, &query, &r#ref, 300))
            .await
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))??;
    Ok(Json(result))
}
