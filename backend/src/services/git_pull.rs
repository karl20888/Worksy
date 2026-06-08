use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QuerySelect, TransactionTrait,
};

use crate::{
    entity::{pull_request, repository},
    error::{ApiError, ApiResult},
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

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::Database;

    /// 取号单调递增 + 并发安全。需本地 PG（docker compose up -d）。
    /// 跑：DATABASE_URL=... cargo test --lib services::git_pull::tests::pr_number_monotonic -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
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
        let pr1 = create_pull_request(&db, 1, repo.id, "t1".into(), None,
            "feature".into(), "main".into(), uid, None).await.unwrap();
        let pr2 = create_pull_request(&db, 1, repo.id, "t2".into(), None,
            "feature".into(), "main".into(), uid, None).await.unwrap();
        assert_eq!(pr1.number, 1);
        assert_eq!(pr2.number, 2);

        // 并发 8 个取号，号码集合应为 3..=10，无重复。
        let mut handles = vec![];
        for i in 0..8 {
            let db2 = db.clone();
            let rid = repo.id;
            handles.push(tokio::spawn(async move {
                create_pull_request(&db2, 1, rid, format!("c{i}"), None,
                    "feature".into(), "main".into(), uid, None).await.unwrap().number
            }));
        }
        let mut nums = vec![];
        for h in handles { nums.push(h.await.unwrap()); }
        nums.sort();
        assert_eq!(nums, vec![3, 4, 5, 6, 7, 8, 9, 10]);
    }

    /// 造一个 project，owner_id 用传入 user。字段对齐 entity/project.rs（owner_id NOT NULL、
    /// status/next_work_item_seq/next_test_case_seq/next_drawing_seq 均 NOT NULL）。
    async fn seed_project(db: &DatabaseConnection, owner_id: i64) -> i64 {
        use crate::entity::project;
        let now = time::now();
        project::ActiveModel {
            org_id: Set(1),
            key: Set(format!("P{}", &uuid::Uuid::new_v4().simple().to_string()[..4].to_uppercase())),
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
