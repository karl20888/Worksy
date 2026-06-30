use chrono::{DateTime, FixedOffset};
use git2::Sort;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, Set};

use crate::error::{ApiError, ApiResult};

use crate::entity::{commit_link, notification, repository, work_item};
use crate::services::notify::lookup_email;
use crate::state::AppState;
use crate::utils::time;

/// receive-pack 钩子传入的单条 ref 更新。old_sha 全 0（40 个 '0'）表示新建分支。
#[derive(Clone, Debug)]
pub struct RefUpdate {
    pub ref_name: String,
    pub old_sha: String,
    pub new_sha: String,
}

const ZERO_SHA: &str = "0000000000000000000000000000000000000000";

/// 同步：用 git2 在裸仓库内 revwalk 出 `old_sha..new_sha` 的新增 commit。
/// 返回 [(full_sha, message)]。new 分支（old 全 0）则遍历 new 可达全部提交。
/// git2::Repository 非 Send，本函数务必跑在 spawn_blocking 内。
pub fn revwalk_new_commits(
    repo_path: &str,
    old_sha: &str,
    new_sha: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    let repo = git2::Repository::open(repo_path)?;
    let new_oid = git2::Oid::from_str(new_sha)?;
    let mut walk = repo.revwalk()?;
    walk.push(new_oid)?;
    if old_sha != ZERO_SHA && !old_sha.is_empty() {
        if let Ok(old_oid) = git2::Oid::from_str(old_sha) {
            let _ = walk.hide(old_oid);
        }
    }
    let mut out = Vec::new();
    for oid_res in walk {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        let msg = commit.message().unwrap_or("").to_string();
        out.push((oid.to_string(), msg));
    }
    Ok(out)
}

/// 从一条 commit message 里抽取工作项 key（形如 `MyApp-123`）。
/// 规则：字母开头 2-20 字符（字母/数字/减号）+ '-' + 数字。去重保序。M1 即实现并单测；M3/M5 复用。
pub fn extract_keys(msg: &str) -> Vec<String> {
    use once_cell::sync::Lazy;
    use regex::Regex;
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\b([a-zA-Z][a-zA-Z0-9-]{1,19}-\d+)\b").expect("valid regex"));
    let mut seen: Vec<String> = Vec::new();
    for cap in RE.captures_iter(msg) {
        let k = cap[1].to_string();
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    seen
}

/// 解析单条 commit 的 message → 命中工作项 → 写 commit_links（幂等）。
/// 返回本次命中的 work_item_id 列表（去重，便于上层发通知）。
/// 失败静默：跨项目 key / 查不到 / 插入冲突均不报错。
/// 参数序固定 (db, repo_id, repo_org_id, repo_project_id, sha, msg)——M5 复用同序。
pub async fn link_one_commit<C: ConnectionTrait>(
    db: &C,
    repo_id: i64,
    repo_org_id: i64,
    repo_project_id: i64,
    commit_sha: &str,
    message: &str,
) -> Vec<i64> {
    let keys = extract_keys(message);
    let now: DateTime<FixedOffset> = time::now();
    let mut hit_ids: Vec<i64> = Vec::new();

    for key in keys {
        let wi = match work_item::Entity::find()
            .filter(work_item::Column::Key.eq(key.clone()))
            .filter(work_item::Column::DeletedAt.is_null())
            .one(db)
            .await
        {
            Ok(Some(wi)) => wi,
            _ => continue,
        };
        if wi.project_id != repo_project_id {
            continue;
        }
        let am = commit_link::ActiveModel {
            org_id: Set(repo_org_id),
            repo_id: Set(repo_id),
            commit_sha: Set(commit_sha.to_string()),
            work_item_id: Set(wi.id),
            created_at: Set(now),
            ..Default::default()
        };
        let _ = commit_link::Entity::insert(am)
            .on_conflict(
                OnConflict::columns([
                    commit_link::Column::RepoId,
                    commit_link::Column::CommitSha,
                    commit_link::Column::WorkItemId,
                ])
                .do_nothing()
                .to_owned(),
            )
            .exec(db)
            .await;
        if !hit_ids.contains(&wi.id) {
            hit_ids.push(wi.id);
        }
    }
    hit_ids
}

/// push 后处理入口：对每条 ref 更新 revwalk 取新提交、解析写 commit_links、可选通知经办人。
/// fire-and-forget：任何错误只 tracing，不影响 push 已成功的事实。
pub async fn link_commits_for_push(
    state: AppState,
    repo_id: i64,
    ref_updates: Vec<RefUpdate>,
    pusher_id: i64,
) {
    let repo = match repository::Entity::find_by_id(repo_id).one(&state.db).await {
        Ok(Some(r)) => r,
        _ => {
            tracing::warn!(repo_id, "push 钩子：仓库不存在，跳过 commit 解析");
            return;
        }
    };
    let disk_path = repo.disk_path.clone();

    for ru in ref_updates {
        if !ru.ref_name.starts_with("refs/heads/") {
            continue;
        }
        let path = disk_path.clone();
        let old = ru.old_sha.clone();
        let new = ru.new_sha.clone();
        let commits =
            match tokio::task::spawn_blocking(move || revwalk_new_commits(&path, &old, &new)).await
            {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, ref_name = %ru.ref_name, "push 钩子：revwalk 失败");
                    continue;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "push 钩子：spawn_blocking join 失败");
                    continue;
                }
            };
        for (sha, msg) in commits {
            let hit_ids =
                link_one_commit(&state.db, repo.id, repo.org_id, repo.project_id, &sha, &msg).await;
            for wi_id in hit_ids {
                notify_assignee(&state, repo.id, wi_id, &sha, pusher_id).await;
            }
        }
    }
}

/// 通知命中工作项的经办人「关联提交已 push」（自己改自己不通知）。fire-and-forget。
async fn notify_assignee(
    state: &AppState,
    repo_id: i64,
    work_item_id: i64,
    commit_sha: &str,
    pusher_id: i64,
) {
    let wi = match work_item::Entity::find_by_id(work_item_id)
        .one(&state.db)
        .await
    {
        Ok(Some(wi)) => wi,
        _ => return,
    };
    let Some(assignee_id) = wi.assignee_id else {
        return;
    };
    if assignee_id == pusher_id {
        return;
    }
    let email = lookup_email(&state.db, assignee_id).await;
    let short = &commit_sha[..commit_sha.len().min(8)];
    let _ = state
        .notifier
        .emit(
            &state.db,
            assignee_id,
            notification::KIND_COMMIT_LINKED,
            &format!("{} 关联了新提交 {}", wi.key, short),
            Some(&wi.title),
            serde_json::json!({
                "repo_id": repo_id,
                "commit_sha": commit_sha,
                "work_item_id": work_item_id,
            }),
            email.as_deref(),
        )
        .await;
}

/// 枚举 target..source 的新提交（三点语义 source 侧增量），
/// 返回 [(full_sha, message)]。git2 非 Send，调用方需在同步上下文或 spawn_blocking 内使用。
pub fn collect_range_commits(
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<Vec<(String, String)>> {
    let repo = git2::Repository::open(disk_path)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("open repo: {e}")))?;
    let source_oid = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revparse source: {e}")))?
        .id();
    let target_oid = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revparse target: {e}")))?
        .id();
    let mut walk = repo
        .revwalk()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("revwalk: {e}")))?;
    walk.set_sorting(Sort::TIME | Sort::TOPOLOGICAL).ok();
    walk.push(source_oid)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("push: {e}")))?;
    walk.hide(target_oid)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("hide: {e}")))?;
    let mut out = Vec::new();
    for oid in walk {
        let oid = oid.map_err(|e| ApiError::Internal(anyhow::anyhow!("walk item: {e}")))?;
        let commit = repo
            .find_commit(oid)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("find_commit: {e}")))?;
        let msg = commit.message().unwrap_or("").to_string();
        out.push((oid.to_string(), msg));
    }
    Ok(out)
}

/// 合并后：枚举 target..source 新提交，逐条解析 key 写 commit_links（幂等）。
/// git2 在 spawn_blocking 内枚举 sha 列表，DB 写入复用 M3 `link_one_commit`。
/// 参数序：link_one_commit(db, repo_id, repo_org_id, repo_project_id, sha, msg)，org 在前 project 在后。
pub async fn parse_and_link_range(
    db: &DatabaseConnection,
    repo_id: i64,
    repo_org_id: i64,
    repo_project_id: i64,
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<()> {
    let dp = disk_path.to_string();
    let tgt = target_branch.to_string();
    let src = source_branch.to_string();
    let commits = tokio::task::spawn_blocking(move || collect_range_commits(&dp, &tgt, &src))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("join: {e}")))??;
    for (sha, msg) in commits {
        // 复用 M3：解析 msg 中 key → 按 work_items.key 等值查 + 校验 project_id → 写 commit_links 幂等
        // link_one_commit 返回 Vec<i64>（非 Result），直接 await 即可
        let _ = link_one_commit(db, repo_id, repo_org_id, repo_project_id, &sha, &msg).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_keys_basic() {
        assert_eq!(extract_keys("fix login [ABC-123]"), vec!["ABC-123"]);
        assert_eq!(
            extract_keys("ABC-1 and DEF-22 and ABC-1 again"),
            vec!["ABC-1", "DEF-22"]
        );
        assert!(extract_keys("no key here").is_empty());
        // 小写也中
        assert_eq!(extract_keys("lowercase abc-1 ok"), vec!["abc-1"]);
        // 数字开头不中
        assert!(extract_keys("1abc-1 starts with digit").is_empty());
        // 只有 1 个字母（key 至少 2 位）不中
        assert!(extract_keys("x-1 too-short-key").is_empty());
        // key 中含减号 + 混合大小写
        assert_eq!(
            extract_keys("my-app-123 and My-App-456 ok"),
            vec!["my-app-123", "My-App-456"]
        );
    }

    #[test]
    fn parse_commit_keys() {
        // 基本命中 + 多 key 去重保序
        assert_eq!(
            extract_keys("FE-12 fix login; also relates FE-12 and BE-3"),
            vec!["FE-12".to_string(), "BE-3".to_string()]
        );
        // 无 key
        assert_eq!(extract_keys("just a normal commit"), Vec::<String>::new());
        // 小写现在能中
        assert_eq!(extract_keys("fe-12 lowercase"), vec!["fe-12".to_string()]);
        // 1 位字母不中、21 位字母不中
        assert_eq!(
            extract_keys("A-1 and ABCDEFGHIJKLMNOPQRSTU-1 boundary"),
            Vec::<String>::new()
        );
        // '-' 后非数字不中
        assert_eq!(extract_keys("FE-x not a key"), Vec::<String>::new());
        // 边界：2 位与 20 位 key 都中
        assert_eq!(
            extract_keys("AB-1 and ABCDEFGHIJKLMNOPQRST-99 ok"),
            vec!["AB-1".to_string(), "ABCDEFGHIJKLMNOPQRST-99".to_string()]
        );
        // 方括号包裹（GitLab 风格）也能命中
        assert_eq!(extract_keys("[MSG-1] body"), vec!["MSG-1".to_string()]);
        // 混合 key 格式（大写、小写、含减号、数字）
        assert_eq!(
            extract_keys("WEB-1 my-app-42 and Feat2-7 done"),
            vec!["WEB-1".to_string(), "my-app-42".to_string(), "Feat2-7".to_string()]
        );
    }
}

#[cfg(test)]
mod range_tests {
    use super::*;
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
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    #[test]
    fn revwalk_target_to_source_lists_only_new_commits() {
        let bare = TempDir::new().unwrap();
        let bp = bare.path().join("r.git");
        StdCommand::new("git")
            .args(["init", "--bare", "-b", "main", bp.to_str().unwrap()])
            .output()
            .unwrap();
        let work = TempDir::new().unwrap();
        let wp = work.path().to_str().unwrap();
        StdCommand::new("git")
            .args(["clone", bp.to_str().unwrap(), wp])
            .output()
            .unwrap();
        run(wp, &["config", "user.email", "t@t.t"]);
        run(wp, &["config", "user.name", "t"]);
        std::fs::write(work.path().join("a"), "1").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "base"]);
        run(wp, &["push", "origin", "main"]);
        run(wp, &["checkout", "-b", "feature"]);
        std::fs::write(work.path().join("b"), "2").unwrap();
        run(wp, &["add", "."]);
        run(wp, &["commit", "-m", "MSG-1 feature work"]);
        run(wp, &["push", "origin", "feature"]);
        // 枚举 main..feature 的新提交：应恰好 1 条，message 含 MSG-1
        let shas = collect_range_commits(bp.to_str().unwrap(), "main", "feature").unwrap();
        assert_eq!(shas.len(), 1);
        let keys = extract_keys(&shas[0].1);
        assert_eq!(keys, vec!["MSG-1".to_string()]);
    }
}
