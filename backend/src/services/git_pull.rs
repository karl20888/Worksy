use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QuerySelect, TransactionTrait,
};

use crate::{
    entity::{pull_request, repository},
    error::{ApiError, ApiResult},
    services::repo_browse::{build_file_diffs, CommitSummary, FileDiff},
    utils::time,
};

/// 在事务内为某仓库分配下一个 PR number（原子 +1），并插入 PR 行。
/// 参照 work_items 取号：事务内取当前 next_pr_number，UPDATE +1，再插入。
/// 唯一索引 pull_requests_repo_number_uq 兜底并发撞号。
#[allow(clippy::too_many_arguments)]
pub async fn create_pull_request(
    db: &DatabaseConnection,
    org_id: i64,
    repo_id: i64,
    title: String,
    description: Option<String>,
    source_branch: String,
    target_branch: String,
    author_id: i64,
    work_item_id: Option<i64>,
) -> ApiResult<pull_request::Model> {
    let now = time::now();
    let txn = db.begin().await?;

    // 行级排他锁（SELECT ... FOR UPDATE）：串行化并发取号，
    // 防止两个事务读到同一 next_pr_number 后撞唯一索引 pull_requests_repo_number_uq。
    let repo = repository::Entity::find_by_id(repo_id)
        .filter(repository::Column::DeletedAt.is_null())
        .lock_exclusive()
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;

    let number = repo.next_pr_number;
    let mut repo_am: repository::ActiveModel = repo.into();
    repo_am.next_pr_number = Set(number + 1);
    repo_am.updated_at = Set(now);
    repo_am.update(&txn).await?;

    let am = pull_request::ActiveModel {
        org_id: Set(org_id),
        repo_id: Set(repo_id),
        number: Set(number),
        title: Set(title),
        description: Set(description),
        source_branch: Set(source_branch),
        target_branch: Set(target_branch),
        status: Set(pull_request::STATUS_OPEN.to_string()),
        author_id: Set(author_id),
        work_item_id: Set(work_item_id),
        merged_by: Set(None),
        merged_at: Set(None),
        merge_commit_sha: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;
    Ok(inserted)
}

/// PR 的提交列表 = `git log target..source`（source 上 target 还没有的提交，拓扑+时间倒序）。
pub fn pr_commits(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<CommitSummary>> {
    let repo = git2::Repository::open(disk_path)?;
    let source_oid = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))?
        .peel_to_commit()?
        .id();
    let target_oid = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))?
        .peel_to_commit()?
        .id();
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(source_oid)?;
    walk.hide(target_oid)?;
    let mut out = Vec::new();
    for oid in walk {
        let oid = oid?;
        let c = repo.find_commit(oid)?;
        out.push(CommitSummary::from_commit(&c));
    }
    Ok(out)
}

/// PR 累积 diff = `git diff merge_base(target,source)..source`。
pub fn pr_cumulative_diff(
    disk_path: &str,
    source_branch: &str,
    target_branch: &str,
) -> anyhow::Result<Vec<FileDiff>> {
    let repo = git2::Repository::open(disk_path)?;
    let source_commit = repo
        .revparse_single(&format!("refs/heads/{source_branch}"))?
        .peel_to_commit()?;
    let target_commit = repo
        .revparse_single(&format!("refs/heads/{target_branch}"))?
        .peel_to_commit()?;
    let base_oid = repo.merge_base(target_commit.id(), source_commit.id())?;
    let base_tree = repo.find_commit(base_oid)?.tree()?;
    let source_tree = source_commit.tree()?;
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(Some(&base_tree), Some(&source_tree), Some(&mut opts))?;
    Ok(build_file_diffs(&diff)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::Database;
    use serial_test::serial;

    /// 取号单调递增 + 并发安全。需本地 PG（docker compose up -d）。
    /// 跑：DATABASE_URL=... cargo test --lib services::git_pull::tests::pr_number_monotonic -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    #[serial]
    async fn pr_number_monotonic() {
        let url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
        let db = Database::connect(&url).await.unwrap();
        crate::bootstrap::ensure_schema(&db).await.unwrap();

        let uid = seed_user(&db).await;
        let pid = seed_project(&db, uid).await;

        // 造一个临时仓库行（裸仓库物理目录此测试不需要，仅取号）。
        let now = time::now();
        let repo = repository::ActiveModel {
            org_id: Set(1),
            project_id: Set(pid),
            slug: Set(format!("prnum-{}", uuid::Uuid::new_v4().simple())),
            name: Set("prnum-test".into()),
            description: Set(None),
            default_branch: Set("main".into()),
            disk_path: Set("/tmp/nonexistent.git".into()),
            next_pr_number: Set(1),
            created_by: Set(uid),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();

        // 串行取两次：number 应为 1 再 2。
        let pr1 = create_pull_request(
            &db,
            1,
            repo.id,
            "t1".into(),
            None,
            "feature".into(),
            "main".into(),
            uid,
            None,
        )
        .await
        .unwrap();
        let pr2 = create_pull_request(
            &db,
            1,
            repo.id,
            "t2".into(),
            None,
            "feature".into(),
            "main".into(),
            uid,
            None,
        )
        .await
        .unwrap();
        assert_eq!(pr1.number, 1);
        assert_eq!(pr2.number, 2);

        // 并发 8 个取号，号码集合应为 3..=10，无重复。
        let mut handles = vec![];
        for i in 0..8 {
            let db2 = db.clone();
            let rid = repo.id;
            handles.push(tokio::spawn(async move {
                create_pull_request(
                    &db2,
                    1,
                    rid,
                    format!("c{i}"),
                    None,
                    "feature".into(),
                    "main".into(),
                    uid,
                    None,
                )
                .await
                .unwrap()
                .number
            }));
        }
        let mut nums = vec![];
        for h in handles {
            nums.push(h.await.unwrap());
        }
        nums.sort();
        assert_eq!(nums, vec![3, 4, 5, 6, 7, 8, 9, 10]);

        // 自清理（成功路径）：精确硬删本测试创建的行，不在 dev 库留垃圾；
        // 失败时保留现场便于调试。并发取号需真实行锁，无法用事务回滚替代。
        use sea_orm::{ColumnTrait, QueryFilter};
        pull_request::Entity::delete_many()
            .filter(pull_request::Column::RepoId.eq(repo.id))
            .exec(&db)
            .await
            .unwrap();
        repository::Entity::delete_by_id(repo.id)
            .exec(&db)
            .await
            .unwrap();
        crate::entity::project::Entity::delete_by_id(pid)
            .exec(&db)
            .await
            .unwrap();
        crate::entity::user::Entity::delete_by_id(uid)
            .exec(&db)
            .await
            .unwrap();
    }

    /// 真 git：source 比 target 多 2 个 commit，断言 pr_commits=2、diff 非空。
    /// 跑：cargo test --lib services::git_pull::tests::pr_commits_and_diff -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pr_commits_and_diff() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let bare = dir.path().join("r.git");
        let work = dir.path().join("w");
        let bs = bare.to_str().unwrap();
        let ws = work.to_str().unwrap();
        let run = |args: &[&str], cwd: &str| {
            let st = Command::new("git")
                .args(args)
                .current_dir(cwd)
                .status()
                .unwrap();
            assert!(st.success(), "git {:?} 失败", args);
        };
        Command::new("git")
            .args(["init", "--bare", bs])
            .status()
            .unwrap();
        Command::new("git")
            .args(["clone", bs, ws])
            .status()
            .unwrap();
        run(&["config", "user.email", "t@e.com"], ws);
        run(&["config", "user.name", "t"], ws);
        std::fs::write(work.join("a.txt"), "base\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "base"], ws);
        run(&["branch", "-M", "main"], ws);
        run(&["push", "origin", "main"], ws);
        run(&["checkout", "-b", "feature"], ws);
        std::fs::write(work.join("b.txt"), "f1\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "BE-1 feat1"], ws);
        std::fs::write(work.join("c.txt"), "f2\n").unwrap();
        run(&["add", "."], ws);
        run(&["commit", "-m", "feat2"], ws);
        run(&["push", "origin", "feature"], ws);

        let commits = super::pr_commits(bs, "feature", "main").unwrap();
        assert_eq!(commits.len(), 2, "source 相对 target 应有 2 个提交");
        let diff = super::pr_cumulative_diff(bs, "feature", "main").unwrap();
        assert!(!diff.is_empty(), "累积 diff 不应为空");
    }

    /// 造一个 project，owner_id 用传入 user。字段对齐 entity/project.rs（owner_id NOT NULL、
    /// status/next_work_item_seq/next_test_case_seq/next_drawing_seq 均 NOT NULL）。
    async fn seed_project(db: &DatabaseConnection, owner_id: i64) -> i64 {
        use crate::entity::project;
        let now = time::now();
        project::ActiveModel {
            org_id: Set(1),
            key: Set(format!(
                "P{}",
                uuid::Uuid::new_v4().simple().to_string()[..4].to_uppercase()
            )),
            name: Set("pr-test-proj".into()),
            status: Set("active".into()),
            owner_id: Set(owner_id),
            next_work_item_seq: Set(1),
            next_test_case_seq: Set(1),
            next_drawing_seq: Set(1),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await
        .unwrap()
        .id
    }

    /// 造一个 user。字段对齐 entity/user.rs（username/email/display_name/password_hash/
    /// system_role/is_active 均 NOT NULL）。
    async fn seed_user(db: &DatabaseConnection) -> i64 {
        use crate::entity::user;
        let now = time::now();
        user::ActiveModel {
            org_id: Set(1),
            username: Set(format!("pruser-{}", uuid::Uuid::new_v4().simple())),
            email: Set(format!("{}@example.com", uuid::Uuid::new_v4().simple())),
            display_name: Set("pr user".into()),
            password_hash: Set("x".into()),
            system_role: Set("member".into()),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(db)
        .await
        .unwrap()
        .id
    }
}
