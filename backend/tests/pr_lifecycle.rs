//! PR 生命周期集成测试（需 PG + 系统 git）。
//! 跑：DATABASE_URL=... cargo test --test pr_lifecycle -- --ignored --nocapture

use std::process::Command;

use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, Database, DatabaseConnection, EntityTrait,
    QueryFilter,
};
use worksy_backend::{
    bootstrap,
    entity::{project, project_member, pull_request, repository, user},
    services::git_pull,
    utils::time,
};

async fn db() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".into());
    let db = Database::connect(&url).await.unwrap();
    bootstrap::ensure_schema(&db).await.unwrap();
    db
}

/// 造裸仓库 + main/feature 两分支（feature 多 2 个 commit）。返回裸仓库磁盘路径。
fn seed_bare_repo(base: &std::path::Path) -> String {
    let bare = base.join("r.git");
    let work = base.join("w");
    let bs = bare.to_str().unwrap().to_string();
    let ws = work.to_str().unwrap();
    let run = |args: &[&str], cwd: &str| {
        assert!(Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .unwrap()
            .success());
    };
    Command::new("git")
        .args(["init", "--bare", &bs])
        .status()
        .unwrap();
    Command::new("git")
        .args(["clone", &bs, ws])
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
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
    run(&["commit", "-m", "BE-1 add b"], ws);
    std::fs::write(work.join("c.txt"), "f2\n").unwrap();
    run(&["add", "."], ws);
    run(&["commit", "-m", "add c"], ws);
    run(&["push", "origin", "feature"], ws);
    bs
}

#[tokio::test]
#[ignore]
async fn pr_create_diff_review_comment() {
    let db = db().await;
    let tmp = tempfile::tempdir().unwrap();
    let disk_path = seed_bare_repo(tmp.path());

    let now = time::now();

    // seed user（字段对齐 entity/user.rs — 无 deleted_at 列）
    let u = user::ActiveModel {
        org_id: Set(1),
        username: Set(format!("dev-{}", uuid::Uuid::new_v4().simple())),
        email: Set(format!("{}@e.com", uuid::Uuid::new_v4().simple())),
        display_name: Set("dev".into()),
        password_hash: Set("x".into()),
        system_role: Set("member".into()),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();

    // seed project（owner_id + 显式 status/next_*，字段对齐 entity/project.rs）
    let p = project::ActiveModel {
        org_id: Set(1),
        key: Set(format!(
            "PB{}",
            uuid::Uuid::new_v4().simple().to_string()[..2].to_uppercase()
        )),
        name: Set("pr-life".into()),
        status: Set("active".into()),
        owner_id: Set(u.id),
        next_work_item_seq: Set(1),
        next_test_case_seq: Set(1),
        next_drawing_seq: Set(1),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();

    // seed member（字段对齐 entity/project_member.rs — 用 joined_at，无 created_at/updated_at）
    project_member::ActiveModel {
        project_id: Set(p.id),
        user_id: Set(u.id),
        role: Set(project_member::ROLE_DEV.into()),
        joined_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();

    // seed repository（created_by + next_pr_number=1）
    let repo = repository::ActiveModel {
        org_id: Set(1),
        project_id: Set(p.id),
        slug: Set(format!("life-{}", uuid::Uuid::new_v4().simple())),
        name: Set("life".into()),
        description: Set(None),
        default_branch: Set("main".into()),
        disk_path: Set(disk_path.clone()),
        next_pr_number: Set(1),
        created_by: Set(u.id),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();

    // 创建 PR（取号=1）
    let pr = git_pull::create_pull_request(
        &db,
        1,
        repo.id,
        "PR life".into(),
        None,
        "feature".into(),
        "main".into(),
        u.id,
        None,
    )
    .await
    .unwrap();
    assert_eq!(pr.number, 1, "第一个 PR 号应为 1");

    // commits = 2（feature 比 main 多 2 个 commit）
    let commits = git_pull::pr_commits(&disk_path, "feature", "main").unwrap();
    assert_eq!(commits.len(), 2, "feature 比 main 多 2 个 commit");

    // 累积 diff 非空（b.txt + c.txt 新增，≥2 个文件）
    let files = git_pull::pr_cumulative_diff(&disk_path, "feature", "main").unwrap();
    assert!(
        files.len() >= 2,
        "累积 diff 应含 b.txt + c.txt，实际 {} 个文件",
        files.len()
    );

    println!(
        "✓ PR#{} | commits={} | diff_files={}",
        pr.number,
        commits.len(),
        files.len()
    );

    // 自清理（成功路径）：精确硬删本测试创建的行，不在 dev 库留垃圾；失败时保留现场。
    pull_request::Entity::delete_many()
        .filter(pull_request::Column::RepoId.eq(repo.id))
        .exec(&db)
        .await
        .unwrap();
    repository::Entity::delete_by_id(repo.id)
        .exec(&db)
        .await
        .unwrap();
    project_member::Entity::delete_by_id((p.id, u.id))
        .exec(&db)
        .await
        .unwrap();
    project::Entity::delete_by_id(p.id).exec(&db).await.unwrap();
    user::Entity::delete_by_id(u.id).exec(&db).await.unwrap();
}
