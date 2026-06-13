//! 分支保护规则 CRUD（owner/pm 可写、成员可读）。写后重写裸仓库 conf 让 pre-receive 钩子即时生效。

use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::Deserialize;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        branch_protection_rule as bpr,
        project_member::{ROLE_OWNER, ROLE_PM},
        repository,
    },
    error::{ApiError, ApiResult},
    services::{git_protection, git_repo_admin},
    state::AppState,
    utils::time,
};

const ADMIN_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM];

async fn load_repo(state: &AppState, repo_id: i64) -> ApiResult<repository::Model> {
    repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("仓库"))
}

async fn active_rules(state: &AppState, repo_id: i64) -> ApiResult<Vec<bpr::Model>> {
    Ok(bpr::Entity::find()
        .filter(bpr::Column::RepoId.eq(repo_id))
        .filter(bpr::Column::DeletedAt.is_null())
        .order_by_asc(bpr::Column::Branch)
        .all(&state.db)
        .await?)
}

/// 改动后把当前规则写回裸仓库 conf（钩子下次 push 即读到新规则）。
async fn resync_conf(state: &AppState, disk_path: String, repo_id: i64) -> ApiResult<()> {
    let rules = active_rules(state, repo_id).await?;
    tokio::task::spawn_blocking(move || git_protection::sync(&disk_path, &rules))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn_blocking join 失败: {e}")))?
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("写保护 conf 失败: {e}")))?;
    Ok(())
}

/// GET /repos/:id/protection —— 列出该仓库的保护规则（成员可读）。
pub async fn list_rules(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
) -> ApiResult<Json<Vec<bpr::Model>>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_member(&state.db, repo.project_id, &user).await?;
    Ok(Json(active_rules(&state, repo_id).await?))
}

#[derive(Debug, Deserialize)]
pub struct PutRulePayload {
    pub branch: String,
    pub require_pr: Option<bool>,
    pub no_force_push: Option<bool>,
    pub no_delete: Option<bool>,
    pub required_approvals: Option<i32>,
}

/// PUT /repos/:id/protection —— upsert 一条规则（按 repo_id+branch，owner/pm）。
pub async fn put_rule(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(repo_id): Path<i64>,
    Json(payload): Json<PutRulePayload>,
) -> ApiResult<Json<bpr::Model>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, ADMIN_ROLES).await?;

    let branch = payload.branch.trim().to_string();
    if !git_repo_admin::is_valid_branch_name(&branch) {
        return Err(ApiError::BadRequest("分支名非法".into()));
    }
    let approvals = payload.required_approvals.unwrap_or(0);
    if !(0..=10).contains(&approvals) {
        return Err(ApiError::BadRequest("required_approvals 须为 0~10".into()));
    }
    let require_pr = payload.require_pr.unwrap_or(false);
    let no_force_push = payload.no_force_push.unwrap_or(true);
    let no_delete = payload.no_delete.unwrap_or(true);
    let now = time::now();

    let existing = bpr::Entity::find()
        .filter(bpr::Column::RepoId.eq(repo_id))
        .filter(bpr::Column::Branch.eq(&branch))
        .filter(bpr::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?;
    let saved = match existing {
        Some(m) => {
            let mut am: bpr::ActiveModel = m.into();
            am.require_pr = Set(require_pr);
            am.no_force_push = Set(no_force_push);
            am.no_delete = Set(no_delete);
            am.required_approvals = Set(approvals);
            am.updated_at = Set(now);
            am.update(&state.db).await?
        }
        None => {
            bpr::ActiveModel {
                org_id: Set(user.org_id),
                repo_id: Set(repo_id),
                branch: Set(branch),
                require_pr: Set(require_pr),
                no_force_push: Set(no_force_push),
                no_delete: Set(no_delete),
                required_approvals: Set(approvals),
                created_at: Set(now),
                updated_at: Set(now),
                deleted_at: Set(None),
                ..Default::default()
            }
            .insert(&state.db)
            .await?
        }
    };

    resync_conf(&state, repo.disk_path.clone(), repo_id).await?;
    Ok(Json(saved))
}

/// DELETE /repos/:id/protection/:rule_id —— 软删一条规则（owner/pm）。
pub async fn delete_rule(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((repo_id, rule_id)): Path<(i64, i64)>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = load_repo(&state, repo_id).await?;
    ensure_role_in(&state.db, repo.project_id, &user, ADMIN_ROLES).await?;
    let rule = bpr::Entity::find_by_id(rule_id)
        .filter(bpr::Column::RepoId.eq(repo_id))
        .filter(bpr::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("保护规则"))?;
    let mut am: bpr::ActiveModel = rule.into();
    am.deleted_at = Set(Some(time::now()));
    am.update(&state.db).await?;
    resync_conf(&state, repo.disk_path.clone(), repo_id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
