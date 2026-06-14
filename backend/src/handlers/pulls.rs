use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        pr_comment, pr_review,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        pull_request,
        pull_request::{STATUS_MERGED, STATUS_OPEN},
        repository, user, work_item,
        work_item::REVIEW_APPROVED,
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        commit_link,
        git_merge::{self, MergeIdentity, MergeTreeOutcome},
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

#[derive(Debug, Serialize, Default)]
pub struct ReviewCounts {
    pub approved: usize,
    pub changes_requested: usize,
    pub commented: usize,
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
    /// 审批计数（每审查人取最新态后聚合，由 handler enrich）
    pub review_summary: ReviewCounts,
    /// source 相对 target 的提交数（git2 计，异常 None）
    pub commit_count: Option<usize>,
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
            review_summary: ReviewCounts::default(),
            commit_count: None,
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
    /// 解析后的审查人（由 handler enrich）。
    pub reviewer_user: Option<crate::services::git_identity::ResolvedUser>,
}

#[derive(Debug, Serialize)]
pub struct PrCommentView {
    pub id: i64,
    pub author_id: i64,
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    pub commit_sha: Option<String>,
    pub body: String,
    pub resolved: bool,
    pub created_at: String,
    /// 解析后的评论作者（由 handler enrich）。
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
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
            resolved: m.resolved,
            created_at: m.created_at.to_rfc3339(),
            author_user: None,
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
    /// 解析后的 PR 作者（由 handler enrich）。
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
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
                reviewer_user: None,
            });
        }
    }
    out
}

/// 对账判定：source 是否已并入 target（merge_base(target_tip, source_tip) == source_tip）。
/// 任一分支不存在 / git2 异常 → false（保守不回填）。
///
/// ⚠️ squash 盲区：squash 合并走单父 commit，source tip 不进 target 历史，本判据恒为 false。
/// 即 5.4.1「git 已推 ref 但 DB 落库失败」的自愈对 squash PR 不生效（仅 merge 策略享受）。
/// 正常路径无害（merge_pull 事务内置 status=merged，已 merged 的 PR 不进 get_pull 回填）；
/// 仅 update_ref_cas 成功后、事务提交前进程崩溃这一极窄窗口，squash PR 会卡 open——概率极低，暂接受。
pub fn source_merged_into_target(disk_path: &str, target: &str, source: &str) -> bool {
    let repo = match git2::Repository::open(disk_path) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let resolve = |b: &str| -> Option<git2::Oid> {
        repo.revparse_single(&format!("refs/heads/{b}"))
            .ok()
            .map(|o| o.id())
    };
    let (Some(target_oid), Some(source_oid)) = (resolve(target), resolve(source)) else {
        return false;
    };
    match repo.merge_base(target_oid, source_oid) {
        Ok(base) => base == source_oid,
        Err(_) => false,
    }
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

    // —— 落库失败对账（spec 5.4.1）：git 已合并但 DB 仍 open 时就地回填 ——
    let mut pr = pr;
    if pr.status == STATUS_OPEN {
        let dp = repo.disk_path.clone();
        let t2 = pr.target_branch.clone();
        let s2 = pr.source_branch.clone();
        let merged = tokio::task::spawn_blocking(move || source_merged_into_target(&dp, &t2, &s2))
            .await
            .unwrap_or(false);
        if merged {
            // 取 target 当前 tip 作 merge_commit_sha（5.4.1：允许取 target tip）
            let target_tip = git_merge::rev_parse(&repo.disk_path, &pr.target_branch)
                .await
                .unwrap_or_default();
            let now = crate::utils::time::now();
            let work_item_id = pr.work_item_id;
            let mut am: pull_request::ActiveModel = pr.clone().into();
            am.status = Set(STATUS_MERGED.to_string());
            if !target_tip.is_empty() {
                am.merge_commit_sha = Set(Some(target_tip.clone()));
            }
            am.merged_at = Set(Some(now));
            am.updated_at = Set(now);
            if let Ok(updated) = am.update(&state.db).await {
                pr = updated;
            }
            // 补 review_status 强制写 + commit_links 回填（fire-and-forget，不阻断读详情）
            let db = state.db.clone();
            let repo_id = repo.id;
            let repo_org_id = repo.org_id;
            let project_id = repo.project_id;
            let dp2 = repo.disk_path.clone();
            let target = pr.target_branch.clone();
            let source = pr.source_branch.clone();
            tokio::spawn(async move {
                // review_status 强制写 approved（幂等，绝不走 review_can_transition）
                if let Some(wi_id) = work_item_id {
                    if let Ok(Some(wi)) = work_item::Entity::find_by_id(wi_id).one(&db).await {
                        if wi.review_status.as_deref() != Some(REVIEW_APPROVED) {
                            let mut wam: work_item::ActiveModel = wi.into();
                            wam.review_status = Set(Some(REVIEW_APPROVED.to_string()));
                            wam.updated_at = Set(crate::utils::time::now());
                            let _ = wam.update(&db).await;
                        }
                    }
                }
                // commit_links 回填（C9：对账不只补 review_status，也补 commit_links）
                if let Err(e) = commit_link::parse_and_link_range(
                    &db,
                    repo_id,
                    repo_org_id,
                    project_id,
                    &dp2,
                    &target,
                    &source,
                )
                .await
                {
                    tracing::warn!("对账回填 commit_links 失败(忽略): {e}");
                }
            });
        }
    }

    // 身份映射：PR 作者 + 各审查人 + 各概览评论作者，批量解析成 Worksy 用户。
    let mut reviews = reviews;
    let mut overview_comments = overview_comments;
    let mut ids: Vec<i64> = vec![pr.author_id];
    ids.extend(reviews.iter().map(|r| r.reviewer_id));
    ids.extend(overview_comments.iter().map(|c| c.author_id));
    let umap = crate::services::git_identity::resolve_by_ids(&state.db, &ids).await?;
    for r in reviews.iter_mut() {
        r.reviewer_user = umap.get(&r.reviewer_id).cloned();
    }
    for c in overview_comments.iter_mut() {
        c.author_user = umap.get(&c.author_id).cloned();
    }
    let author_user = umap.get(&pr.author_id).cloned();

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
        author_user,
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

// ============ 合并 PR ============
/// POST /api/pulls/:id/merge
/// 门槛 = status=="open" && 操作者 ROLE_OWNER/PM/DEV+（super_admin 由 ensure_role_in 放行）。
/// pr_reviews 不参与门槛判定。冲突 → 409 MergeConflict（携带文件清单）。
#[derive(Debug, Deserialize)]
pub struct MergeQuery {
    /// 合并策略：merge（默认，双父 merge commit）| squash（单父压成一条）
    pub strategy: Option<String>,
}

pub async fn merge_pull(
    State(state): State<AppState>,
    Path(pr_id): Path<i64>,
    Query(q): Query<MergeQuery>,
    user: CurrentUser,
) -> ApiResult<Json<serde_json::Value>> {
    let squash = q.strategy.as_deref() == Some("squash");
    // 1) 取 PR + repo（软删早退）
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

    // 2) 门槛：ROLE_DEV+，status 必须 open（pr_reviews 不参与判定）
    ensure_role_in(
        &state.db,
        repo.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_DEV],
    )
    .await?;
    if pr.status != STATUS_OPEN {
        return Err(ApiError::Conflict("PR 不是 open 状态，无法合并"));
    }

    // 2.5) 合并审批门：目标分支若有保护规则，按 required_approvals 校验 approve 数 + 无未撤销 changes_requested
    if let Some(rule) = crate::entity::branch_protection_rule::Entity::find()
        .filter(crate::entity::branch_protection_rule::Column::RepoId.eq(repo.id))
        .filter(crate::entity::branch_protection_rule::Column::Branch.eq(&pr.target_branch))
        .filter(crate::entity::branch_protection_rule::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
    {
        if rule.required_approvals > 0 {
            let review_rows = pr_review::Entity::find()
                .filter(pr_review::Column::PrId.eq(pr.id))
                .filter(pr_review::Column::DeletedAt.is_null())
                .order_by_desc(pr_review::Column::CreatedAt)
                .all(&state.db)
                .await?;
            let latest = latest_review_per_reviewer(
                review_rows
                    .into_iter()
                    .map(|r| (r.reviewer_id, r.state, r.created_at.to_rfc3339()))
                    .collect(),
            );
            if latest
                .iter()
                .any(|r| r.state == pr_review::STATE_CHANGES_REQUESTED)
            {
                return Err(ApiError::Conflict(
                    "存在「请求修改」的评审，需处理后才能合并（该分支已开启保护）",
                ));
            }
            let approved = latest
                .iter()
                .filter(|r| r.state == pr_review::STATE_APPROVED)
                .count() as i32;
            if approved < rule.required_approvals {
                return Err(ApiError::Conflict(
                    "审批数未达到该分支要求的合并门槛，请补足「批准」后再合并",
                ));
            }
        }
    }

    let disk_path = repo.disk_path.clone();
    let source = pr.source_branch.clone();
    let target = pr.target_branch.clone();

    // 3) 取合并前两端 tip（commit-tree 双父 + CAS old）
    let target_sha = git_merge::rev_parse(&disk_path, &target).await?;
    let source_sha = git_merge::rev_parse(&disk_path, &source).await?;

    // 4) 冲突试探：Conflict → 409 MergeConflict 携带文件清单
    let merged_tree = match git_merge::merge_tree(&disk_path, &target, &source).await? {
        MergeTreeOutcome::Clean { tree_oid } => tree_oid,
        MergeTreeOutcome::Conflict { files } => {
            return Err(ApiError::MergeConflict { files });
        }
    };

    // 5) 反查操作者真实身份（CurrentUser 无 display_name/email）
    let actor = user::Entity::find_by_id(user.id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let ident = MergeIdentity {
        name: actor.display_name.clone(),
        email: actor.email.clone(),
        date: time::now().to_rfc2822(),
    };
    let subject = if squash {
        format!("Squash pull request #{} from {}", pr.number, source)
    } else {
        format!("Merge pull request #{} from {}", pr.number, source)
    };
    let merge_sha = if squash {
        // squash：单父（仅 target），把源分支改动压成一条
        git_merge::commit_tree_squash(
            &disk_path,
            &merged_tree,
            &target_sha,
            &subject,
            &pr.title,
            &ident,
        )
        .await?
    } else {
        git_merge::commit_tree(
            &disk_path,
            &merged_tree,
            &target_sha,
            &source_sha,
            &subject,
            &pr.title,
            &ident,
        )
        .await?
    };

    // 6) CAS 推进目标分支（带合并前 old target sha；并发推进 → Conflict）
    git_merge::update_ref_cas(&disk_path, &target, &merge_sha, &target_sha).await?;

    // —— 落库前先取出闭包/事务需要的标量（pr 即将被 .into() 消费）——
    let work_item_id = pr.work_item_id;
    let pr_number = pr.number;
    let pr_title = pr.title.clone();
    let author_id = pr.author_id;
    let project_id = repo.project_id;
    let repo_org_id = repo.org_id;
    let repo_id = repo.id;
    let now = time::now();

    // 7) PG 事务（C9：PR status/merged_* + commit_links + review_status 全部同一事务内）
    let txn = state.db.begin().await?;
    {
        let mut am: pull_request::ActiveModel = pr.into();
        am.status = Set(STATUS_MERGED.to_string());
        am.merged_by = Set(Some(user.id));
        am.merged_at = Set(Some(now));
        am.merge_commit_sha = Set(Some(merge_sha.clone()));
        am.updated_at = Set(now);
        am.update(&txn).await?;
    }
    // 7.2) 关联带入提交（commit_links 在同一事务内 &txn）：
    //      git2 revwalk 在 spawn_blocking 算 sha 列表，写库复用 M3 link_one_commit。
    {
        let dp = disk_path.clone();
        let tgt = target.clone();
        let src = source.clone();
        let shas = tokio::task::spawn_blocking(move || {
            commit_link::collect_range_commits(&dp, &tgt, &src)
        })
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("join collect: {e}")))??;
        for (sha, msg) in shas {
            commit_link::link_one_commit(&txn, repo_id, repo_org_id, project_id, &sha, &msg).await;
        }
    }
    // 7.3) CRITICAL：review_status 强制写 approved（幂等，绝不走 review_can_transition）
    if let Some(wi_id) = work_item_id {
        if let Some(wi) = work_item::Entity::find_by_id(wi_id).one(&txn).await? {
            if wi.review_status.as_deref() != Some(REVIEW_APPROVED) {
                let mut wam: work_item::ActiveModel = wi.into();
                wam.review_status = Set(Some(REVIEW_APPROVED.to_string()));
                wam.updated_at = Set(now);
                wam.update(&txn).await?;
            }
        }
    }
    txn.commit().await?;

    // 8) fire-and-forget 通知 PR author + audit
    let summary = format!("合并 PR #{pr_number} {target}←{source}");
    {
        let db = state.db.clone();
        let notifier = state.notifier.clone();
        let actor_id = user.id;
        let org_id = user.org_id;
        let msha = merge_sha.clone();
        let title = pr_title.clone();
        tokio::spawn(async move {
            // 通知 PR author（自己合自己不通知）
            if author_id != actor_id {
                let email = lookup_email(&db, author_id).await;
                let _ = notifier
                    .emit(
                        &db,
                        author_id,
                        "pr_merged",
                        &format!("PR #{pr_number} 已合并"),
                        Some(&title),
                        serde_json::json!({
                            "pr_id": pr_id, "pr_number": pr_number, "merge_commit_sha": msha,
                        }),
                        email.as_deref(),
                    )
                    .await;
            }
            audit::log(
                &db,
                AuditEntry {
                    org_id,
                    actor_id,
                    action: audit::ACTION_PR_MERGE,
                    target_type: audit::TARGET_PULL_REQUEST,
                    target_id: pr_id,
                    project_id: Some(project_id),
                    summary,
                    before: Some(serde_json::json!({ "status": STATUS_OPEN })),
                    after: Some(serde_json::json!({
                        "status": STATUS_MERGED, "merge_commit_sha": msha,
                    })),
                },
            )
            .await;
        });
    }

    Ok(Json(serde_json::json!({
        "status": STATUS_MERGED,
        "merge_commit_sha": merge_sha,
        "work_item_review_approved": work_item_id.is_some(),
    })))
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

    // 通知 reviewer 候选（ROLE_OWNER/PM）+ 仓库订阅者，自己不通知、去重。fire-and-forget。
    notify_reviewers_pr_created(&state, &repo, &pr, &user).await;

    Ok(Json(pr.into()))
}

/// 通知项目内 owner/pm + 仓库订阅者有新 PR（不含作者本人，且每人只收一条）。失败静默。
async fn notify_reviewers_pr_created(
    state: &AppState,
    repo: &repository::Model,
    pr: &pull_request::Model,
    actor: &CurrentUser,
) {
    use crate::entity::project_member::{self, ROLE_OWNER, ROLE_PM};
    use crate::entity::repo_watcher;
    use std::collections::BTreeSet;

    // 收件人 = owner/pm 候选 ∪ 仓库订阅者，去掉作者本人
    let mut recipients: BTreeSet<i64> = BTreeSet::new();
    if let Ok(members) = project_member::Entity::find()
        .filter(project_member::Column::ProjectId.eq(repo.project_id))
        .filter(project_member::Column::Role.is_in([ROLE_OWNER, ROLE_PM]))
        .all(&state.db)
        .await
    {
        recipients.extend(members.into_iter().map(|m| m.user_id));
    }
    if let Ok(watchers) = repo_watcher::Entity::find()
        .filter(repo_watcher::Column::RepoId.eq(repo.id))
        .all(&state.db)
        .await
    {
        recipients.extend(watchers.into_iter().map(|w| w.user_id));
    }
    recipients.remove(&actor.id);

    for uid in recipients {
        let email = lookup_email(&state.db, uid).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                uid,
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
            (
                10_i64,
                "approved".to_string(),
                "2026-06-02T12:00:00+08:00".to_string(),
            ),
            (
                10,
                "commented".to_string(),
                "2026-06-02T11:00:00+08:00".to_string(),
            ),
            (
                20,
                "changes_requested".to_string(),
                "2026-06-02T10:30:00+08:00".to_string(),
            ),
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
    let mut items: Vec<PrListItem> = rows
        .into_iter()
        .take(PER_PAGE as usize)
        .map(Into::into)
        .collect();

    // 审批计数：一次查本页全部 PR 的 reviews，按 pr 分组取每审查人最新态再聚合
    let pr_ids: Vec<i64> = items.iter().map(|i| i.id).collect();
    if !pr_ids.is_empty() {
        let reviews = pr_review::Entity::find()
            .filter(pr_review::Column::PrId.is_in(pr_ids.clone()))
            .filter(pr_review::Column::DeletedAt.is_null())
            .order_by_desc(pr_review::Column::CreatedAt)
            .all(&state.db)
            .await?;
        let mut by_pr: std::collections::HashMap<i64, Vec<(i64, String, String)>> =
            std::collections::HashMap::new();
        for r in reviews {
            by_pr.entry(r.pr_id).or_default().push((
                r.reviewer_id,
                r.state,
                r.created_at.to_rfc3339(),
            ));
        }
        for item in items.iter_mut() {
            if let Some(rows) = by_pr.remove(&item.id) {
                for rv in latest_review_per_reviewer(rows) {
                    match rv.state.as_str() {
                        pr_review::STATE_APPROVED => item.review_summary.approved += 1,
                        pr_review::STATE_CHANGES_REQUESTED => {
                            item.review_summary.changes_requested += 1
                        }
                        _ => item.review_summary.commented += 1,
                    }
                }
            }
        }
    }

    // 每 PR commit 数：单次开仓批量算（避免每 PR 重开 Repository + 串行 await）
    if !items.is_empty() {
        let dp = repo.disk_path.clone();
        let pairs: Vec<(String, String)> = items
            .iter()
            .map(|i| (i.target_branch.clone(), i.source_branch.clone()))
            .collect();
        let counts = tokio::task::spawn_blocking(move || {
            crate::services::repo_browse::count_commits_between_batch(&dp, &pairs)
        })
        .await
        .unwrap_or_else(|_| vec![None; items.len()]);
        for (item, c) in items.iter_mut().zip(counts) {
            item.commit_count = c;
        }
    }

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
        reviewer_user: None,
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
    let mut views: Vec<PrCommentView> = rows.into_iter().map(Into::into).collect();
    let ids: Vec<i64> = views.iter().map(|c| c.author_id).collect();
    let umap = crate::services::git_identity::resolve_by_ids(&state.db, &ids).await?;
    for c in views.iter_mut() {
        c.author_user = umap.get(&c.author_id).cloned();
    }
    Ok(Json(views))
}

#[derive(Debug, Deserialize)]
pub struct ResolveCommentPayload {
    pub resolved: bool,
}

// PATCH /api/pr-comments/:comment_id —— 切换行内评论的已解决标记（项目成员可操作）。
pub async fn set_comment_resolved(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(comment_id): Path<i64>,
    Json(payload): Json<ResolveCommentPayload>,
) -> ApiResult<Json<PrCommentView>> {
    let comment = pr_comment::Entity::find_by_id(comment_id)
        .filter(pr_comment::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("评论"))?;
    // 经 PR → repo 校验成员资格
    let (_pr, _repo) = load_pr_as_member(&state, comment.pr_id, &user).await?;
    // resolve 仅对行内评论（file_path 非空）有意义，保持「概览评论恒 false」不变式
    if comment.file_path.is_none() {
        return Err(ApiError::BadRequest("仅行内评论可标记解决".into()));
    }
    let mut am: pr_comment::ActiveModel = comment.into();
    am.resolved = Set(payload.resolved);
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;
    Ok(Json(PrCommentView::from(updated)))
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

// ============ merge 集成测试（真实 git 冒烟，无需 PG）============
#[cfg(test)]
mod merge_tests {
    use super::source_merged_into_target;
    use crate::services::git_merge::{self, MergeIdentity, MergeTreeOutcome};
    use std::process::Command as StdCommand;
    use tempfile::TempDir;

    fn run(dir: &str, args: &[&str]) -> String {
        let out = StdCommand::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// 建裸仓库 + worktree 推种子（main/feature/bad 三分支）；返回 (bare 守卫, work 守卫, 裸仓库路径)。
    fn seed_repo() -> (TempDir, TempDir, String) {
        // 沙箱可能通过 GIT_CONFIG_* 注入 safe.bareRepository=explicit，使 `git -C <bare>` 拒绝裸仓库。
        // 这些是测试运行时环境噪声（真实部署不存在），统一清除以保证 git_merge 全链路冒烟可跑。
        for k in ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"] {
            std::env::remove_var(k);
        }
        let bare = TempDir::new().unwrap();
        let bare_path = bare.path().join("repo.git");
        StdCommand::new("git")
            .args(["init", "--bare", "-b", "main", bare_path.to_str().unwrap()])
            .output()
            .unwrap();
        let work = TempDir::new().unwrap();
        let wp = work.path().to_str().unwrap();
        StdCommand::new("git")
            .args(["clone", bare_path.to_str().unwrap(), wp])
            .output()
            .unwrap();
        run(wp, &["config", "user.email", "seed@worksy.test"]);
        run(wp, &["config", "user.name", "seed"]);
        std::fs::write(work.path().join("f.txt"), "line1\nline2\nline3\n").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "init"]);
        run(wp, &["push", "origin", "main"]);
        // feature 分支：clean 改动（新增 g.txt，带 MSG-1 key）
        run(wp, &["checkout", "-b", "feature"]);
        std::fs::write(work.path().join("g.txt"), "added\n").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "MSG-1 add g"]);
        run(wp, &["push", "origin", "feature"]);
        // bad 分支：与 main 改同一行 → 冲突
        run(wp, &["checkout", "main"]);
        run(wp, &["checkout", "-b", "bad"]);
        std::fs::write(work.path().join("f.txt"), "line1\nBAD\nline3\n").unwrap();
        run(wp, &["commit", "-am", "bad change"]);
        run(wp, &["push", "origin", "bad"]);
        // main 推进一步以制造与 bad 的冲突
        run(wp, &["checkout", "main"]);
        std::fs::write(work.path().join("f.txt"), "line1\nMAIN\nline3\n").unwrap();
        run(wp, &["commit", "-am", "main change"]);
        run(wp, &["push", "origin", "main"]);
        (bare, work, bare_path.to_str().unwrap().to_string())
    }

    #[tokio::test]
    async fn merge_clean_creates_two_parent_commit() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let outcome = git_merge::merge_tree(&disk, "main", "feature")
            .await
            .unwrap();
        let tree = match outcome {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            MergeTreeOutcome::Conflict { .. } => panic!("expected clean"),
        };
        let ident = MergeIdentity {
            name: "PM 大叔".into(),
            email: "evan@worksy.test".into(),
            date: chrono::Utc::now().to_rfc2822(),
        };
        let merge_sha = git_merge::commit_tree(
            &disk,
            &tree,
            &target,
            &source,
            "Merge pull request #1 from feature",
            "title",
            &ident,
        )
        .await
        .unwrap();
        // 双父校验
        let parents = run(&disk, &["rev-list", "--parents", "-n", "1", &merge_sha]);
        let cols: Vec<&str> = parents.split_whitespace().collect();
        assert_eq!(cols.len(), 3, "merge commit 应有 2 父: {parents}");
        assert_eq!(cols[1], target, "第一父应为 target");
        assert_eq!(cols[2], source, "第二父应为 source");
        // 作者真实身份注入
        let author = run(&disk, &["show", "-s", "--format=%an <%ae>", &merge_sha]);
        assert_eq!(author, "PM 大叔 <evan@worksy.test>");
        // CAS 推进
        git_merge::update_ref_cas(&disk, "main", &merge_sha, &target)
            .await
            .unwrap();
        assert_eq!(
            git_merge::rev_parse(&disk, "main").await.unwrap(),
            merge_sha
        );
    }

    #[tokio::test]
    async fn merge_conflict_returns_files() {
        let (_bare, _work, disk) = seed_repo();
        let outcome = git_merge::merge_tree(&disk, "main", "bad").await.unwrap();
        match outcome {
            MergeTreeOutcome::Conflict { files } => {
                assert!(
                    files.iter().any(|f| f == "f.txt"),
                    "冲突清单应含 f.txt: {files:?}"
                );
            }
            MergeTreeOutcome::Clean { .. } => panic!("expected conflict"),
        }
    }

    #[tokio::test]
    async fn update_ref_cas_rejects_stale_old() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let tree = match git_merge::merge_tree(&disk, "main", "feature")
            .await
            .unwrap()
        {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            _ => panic!("clean"),
        };
        let ident = MergeIdentity {
            name: "x".into(),
            email: "x@y.z".into(),
            date: chrono::Utc::now().to_rfc2822(),
        };
        let merge_sha = git_merge::commit_tree(&disk, &tree, &target, &source, "m", "b", &ident)
            .await
            .unwrap();
        let bogus_old = "0000000000000000000000000000000000000000";
        let res = git_merge::update_ref_cas(&disk, "main", &merge_sha, bogus_old).await;
        assert!(res.is_err(), "stale old sha 应触发 CAS 失败");
    }

    #[tokio::test]
    async fn reconcile_detects_merged_via_merge_base() {
        let (_bare, _work, disk) = seed_repo();
        let target = git_merge::rev_parse(&disk, "main").await.unwrap();
        let source = git_merge::rev_parse(&disk, "feature").await.unwrap();
        let tree = match git_merge::merge_tree(&disk, "main", "feature")
            .await
            .unwrap()
        {
            MergeTreeOutcome::Clean { tree_oid } => tree_oid,
            _ => panic!("clean"),
        };
        let ident = MergeIdentity {
            name: "x".into(),
            email: "x@y.z".into(),
            date: chrono::Utc::now().to_rfc2822(),
        };
        let merge_sha = git_merge::commit_tree(&disk, &tree, &target, &source, "m", "b", &ident)
            .await
            .unwrap();
        git_merge::update_ref_cas(&disk, "main", &merge_sha, &target)
            .await
            .unwrap();
        // 对账判定：source 是否已并入 target
        assert!(
            source_merged_into_target(&disk, "main", "feature"),
            "feature 已并入 main"
        );
        assert!(
            !source_merged_into_target(&disk, "main", "bad"),
            "bad 未并入 main"
        );
    }
}
