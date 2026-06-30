//! 集成测试：push 带工作项 key 的 commit → commit_links 写入 → 反查（service 层）。
//! 需系统 git + PG（docker compose 5434）。用 WORKSY_GIT_IT=1 显式开启，否则跳过。

use std::process::Command;

use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, Database, DatabaseConnection, EntityTrait,
    QueryFilter,
};
use worksy_backend::{
    bootstrap,
    entity::{commit_link, project, project_member, repository, user, work_item},
    services::commit_link as svc,
    utils::time,
};

fn git(args: &[&str], cwd: &std::path::Path) {
    let status = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .expect("run git");
    assert!(status.success(), "git {:?} failed", args);
}

async fn connect() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://worksy:worksy@127.0.0.1:5434/worksy".to_string());
    Database::connect(url).await.expect("connect PG")
}

#[tokio::test]
async fn push_commit_with_key_creates_commit_link_and_reverse_query() {
    if std::env::var("WORKSY_GIT_IT").is_err() {
        eprintln!("skip: set WORKSY_GIT_IT=1 to run git integration test");
        return;
    }
    let db = connect().await;
    bootstrap::ensure_schema(&db).await.expect("ensure_schema");
    bootstrap::seed_initial(&db).await.expect("seed org");

    let now = time::now();
    let suffix = now.timestamp_millis();

    // 1) user seed —— user.org_id 是必填列（NOT NULL DEFAULT 1 仅在建表后由 DB 填，
    //    SeaORM ActiveModel 必须显式 Set 否则字段缺失报错）
    let u = user::ActiveModel {
        org_id: Set(1),
        username: Set(format!("ituser{suffix}")),
        email: Set(format!("it{suffix}@example.com")),
        display_name: Set("IT User".into()),
        password_hash: Set("x".into()),
        system_role: Set("member".into()),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert user");

    // 2) project seed —— projects 用 owner_id（无 created_by 列），显式 status + 三个 seq
    // extract_keys 正则要求 [A-Z]{2,6}-\d+，proj_key 必须是纯大写字母（2-6 位）。
    // 把时间戳低 4 位数字编码为 A-Z 进制 4 字母（0->A,1->B,...,25->Z），保证每次唯一。
    let n = (suffix % (26i64.pow(4))) as u32;
    let alpha_key: String = (0..4)
        .rev()
        .map(|i| {
            let base = 26u32.pow(i);
            let ch = (n / base % 26) as u8 + b'A';
            ch as char
        })
        .collect();
    let proj_key = alpha_key; // 4 位纯大写字母，符合 extract_keys 正则，且随时间戳变化
    let p = project::ActiveModel {
        org_id: Set(1),
        key: Set(proj_key.clone()),
        name: Set("IT Project".into()),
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
    .expect("insert project");

    // 3) project_member seed —— 复合主键 (project_id,user_id) + role + joined_at（无 created_at/updated_at）
    project_member::ActiveModel {
        project_id: Set(p.id),
        user_id: Set(u.id),
        role: Set("dev".into()),
        joined_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert member");

    // 4) work_item seed —— key 形如 "GT0001-1"
    let wi_key = format!("{proj_key}-1");
    let wi = work_item::ActiveModel {
        project_id: Set(p.id),
        key: Set(wi_key.clone()),
        r#type: Set("task".into()),
        title: Set("link target".into()),
        status: Set("backlog".into()),
        priority: Set("p2".into()),
        reporter_id: Set(u.id),
        extras: Set(serde_json::json!({})),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert work_item");

    // 5) 临时裸仓库根 + 真实裸仓库
    let tmp = tempfile::tempdir().expect("tempdir");
    let bare = tmp.path().join(format!("{proj_key}/repo.git"));
    std::fs::create_dir_all(&bare).unwrap();
    git(&["init", "--bare", "--initial-branch=main", "."], &bare);

    // repository seed —— repositories 用 created_by（不是 owner_id），需显式 org_id
    let repo = repository::ActiveModel {
        org_id: Set(1),
        project_id: Set(p.id),
        slug: Set("repo".into()),
        name: Set("repo".into()),
        default_branch: Set("main".into()),
        disk_path: Set(bare.to_string_lossy().to_string()),
        next_pr_number: Set(1),
        created_by: Set(u.id),
        created_at: Set(now),
        updated_at: Set(now),
        ..Default::default()
    }
    .insert(&db)
    .await
    .expect("insert repository");

    // 6) 工作副本里造带 key 的 commit 并 push 到裸仓库
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    git(&["init", "--initial-branch=main", "."], &work);
    std::fs::write(work.join("a.txt"), "hello").unwrap();
    git(&["add", "."], &work);
    let msg = format!("[{wi_key}] add a.txt");
    git(&["commit", "-m", &msg], &work);
    git(&["remote", "add", "origin", &bare.to_string_lossy()], &work);
    git(&["push", "origin", "main"], &work);

    let out = Command::new("git")
        .args(["rev-parse", "main"])
        .current_dir(&work)
        .output()
        .unwrap();
    let new_sha = String::from_utf8(out.stdout).unwrap().trim().to_string();

    // 7) 直接调 revwalk + link_one_commit（等价 push 钩子对新分支的处理）
    let commits = svc::revwalk_new_commits(&bare.to_string_lossy(), &"0".repeat(40), &new_sha)
        .expect("revwalk");
    assert!(
        commits.iter().any(|(_, m)| m.contains(&wi_key)),
        "should walk the new commit"
    );

    for (sha, message) in &commits {
        svc::link_one_commit(&db, repo.id, repo.org_id, repo.project_id, sha, message).await;
    }

    // 8) 断言 commit_links 写入三元组
    let link = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .filter(commit_link::Column::CommitSha.eq(new_sha.clone()))
        .filter(commit_link::Column::WorkItemId.eq(wi.id))
        .one(&db)
        .await
        .expect("query link");
    assert!(
        link.is_some(),
        "commit_links 应建立 (repo,sha,work_item) 三元组"
    );

    // 9) 幂等：再跑一遍 link_one_commit，三元组条数仍是 1
    for (sha, message) in &commits {
        svc::link_one_commit(&db, repo.id, repo.org_id, repo.project_id, sha, message).await;
    }
    let cnt = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .filter(commit_link::Column::CommitSha.eq(new_sha.clone()))
        .filter(commit_link::Column::WorkItemId.eq(wi.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    assert_eq!(cnt, 1, "幂等：同一三元组只一条");

    // 10) 跨项目 key 不串台：不存在的 key 不应建立新 link
    let before = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    svc::link_one_commit(
        &db,
        repo.id,
        repo.org_id,
        repo.project_id,
        &new_sha,
        "ZZ-999 nonexistent",
    )
    .await;
    let after = commit_link::Entity::find()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .all(&db)
        .await
        .unwrap()
        .len();
    assert_eq!(before, after, "不存在的 key 不应建立 link");

    // 自清理（成功路径）：精确硬删本测试创建的行，不在 dev 库留垃圾；失败时保留现场。
    commit_link::Entity::delete_many()
        .filter(commit_link::Column::RepoId.eq(repo.id))
        .exec(&db)
        .await
        .unwrap();
    repository::Entity::delete_by_id(repo.id)
        .exec(&db)
        .await
        .unwrap();
    work_item::Entity::delete_by_id(wi.id)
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
