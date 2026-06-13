//! M1 集成测试：build_app in-process 起真服务 + 真实系统 git 做 clone/push/clone + 401/403。
//! 需要：可连的 PostgreSQL（env WORKSY_TEST_DATABASE_URL 或 DATABASE_URL）+ 系统 git。
//! 缺任一则 early-return 跳过（避免 CI 误红）。

use std::process::Command;
use std::sync::Arc;

use serial_test::serial;

use worksy_backend::{
    bootstrap, build_app, config::Config, db, services::notify::NotifyDispatcher, state::AppState,
};

fn test_db_url() -> Option<String> {
    // cargo test 不跑 main 的 dotenvy：此处补加载 .env（cwd=backend/），
    // 否则 Config::from_env 的必填项（JWT_SECRET 等）在纯净 shell 里缺失。
    let _ = dotenvy::dotenv();
    std::env::var("WORKSY_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
}

fn git_available() -> bool {
    Command::new("git").arg("--version").output().is_ok()
}

/// in-process 起服务，返回 base_url + 已建好仓库的 (project_key, slug) + 两枚 PAT + 关停句柄。
struct TestEnv {
    base_url: String,
    project_key: String,
    repo_slug: String,
    write_pat: String,    // owner（boss，super_admin）→ 有写权限
    readonly_pat: String, // 项目内 po 成员 → 只读
    db: sea_orm::DatabaseConnection,
    pid: i64,   // 本测试经 HTTP 创建的项目，shutdown 时清理
    ro_id: i64, // 本测试注册的只读用户，shutdown 时清理
    _tmp: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl TestEnv {
    fn start(db_url: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let upload_dir = tmp.path().join("uploads");
        std::fs::create_dir_all(&upload_dir).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();

        // 同步阻塞地在 rt 上完成：连库 + 建表 + seed + 建 upload/repos 目录 + 起 server。
        let (base_url, state) = rt.block_on(async {
            let conn = db::connect(db_url).await.expect("connect test db");
            bootstrap::ensure_schema(&conn)
                .await
                .expect("ensure_schema");
            bootstrap::seed_initial(&conn).await.expect("seed_initial");
            let upload_dir_str = upload_dir.to_string_lossy().to_string();
            bootstrap::ensure_upload_dir(&upload_dir_str).expect("ensure_upload_dir");

            // 用测试 upload_dir 覆盖 Config（其它字段走默认/env）。
            let mut config = Config::from_env().expect("config");
            config.upload_dir = upload_dir_str;
            let notifier = Arc::new(NotifyDispatcher::new());
            let state = AppState::new(conn, config, notifier);

            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base_url = format!("http://{addr}");

            let app = build_app(state.clone());
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            tokio::spawn(async move {
                axum::serve(listener, app)
                    .with_graceful_shutdown(async {
                        let _ = rx.await;
                    })
                    .await
                    .ok();
            });
            (base_url, (state.db.clone(), tx))
        });
        let (db_conn, shutdown_tx) = state;

        // 用 reqwest blocking 走 HTTP API 备好 project/repo/PAT/只读成员。
        let c = reqwest::blocking::Client::new();
        let login: serde_json::Value = c
            .post(format!("{base_url}/api/auth/login"))
            .json(&serde_json::json!({"account":"boss","password":"boss123"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let bearer = format!("Bearer {}", login["token"].as_str().unwrap());

        // 唯一 project key（2-6 大写字母）：时间戳后 4 位映射成字母。
        let micros = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros()
            % 10000;
        let suffix: String = format!("{micros:04}")
            .chars()
            .map(|d| (b'A' + (d as u8 - b'0')) as char)
            .collect();
        let pk = format!("T{suffix}"); // 5 字母

        let proj: serde_json::Value = c
            .post(format!("{base_url}/api/projects"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"key": pk, "name": "itest"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let pid = proj["id"].as_i64().unwrap();

        c.post(format!("{base_url}/api/projects/{pid}/repos"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"slug": "app", "name": "app"}))
            .send()
            .unwrap();

        let tok: serde_json::Value = c
            .post(format!("{base_url}/api/git-tokens"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"name": "itest"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let write_pat = tok["plaintext"].as_str().unwrap().to_string();

        // 只读成员：注册 po 用户、加为项目 po、发其 PAT。
        let ro_user = format!("ro_{pk}").to_lowercase();
        c.post(format!("{base_url}/api/auth/register"))
            .json(&serde_json::json!({
                "username": ro_user,
                "display_name": "ro",
                "email": format!("{ro_user}@b.c"),
                "password": "ropwd123"
            }))
            .send()
            .unwrap();
        let ro_login: serde_json::Value = c
            .post(format!("{base_url}/api/auth/login"))
            .json(&serde_json::json!({"account": ro_user, "password": "ropwd123"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let ro_jwt = ro_login["token"].as_str().unwrap().to_string();
        let ro_id = ro_login["user"]["id"].as_i64().unwrap();
        c.post(format!("{base_url}/api/projects/{pid}/members"))
            .header("Authorization", &bearer)
            .json(&serde_json::json!({"user_id": ro_id, "role": "po"}))
            .send()
            .unwrap();
        let ro_tok: serde_json::Value = c
            .post(format!("{base_url}/api/git-tokens"))
            .header("Authorization", format!("Bearer {ro_jwt}"))
            .json(&serde_json::json!({"name": "ro"}))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let readonly_pat = ro_tok["plaintext"].as_str().unwrap().to_string();

        TestEnv {
            base_url,
            project_key: pk,
            repo_slug: "app".into(),
            write_pat,
            readonly_pat,
            db: db_conn,
            pid,
            ro_id,
            _tmp: tmp,
            rt,
            shutdown_tx: Some(shutdown_tx),
        }
    }

    fn clone_url(&self, pat: &str) -> String {
        // http://git:<pat>@127.0.0.1:<port>/git/<KEY>/<slug>.git
        let host = self.base_url.trim_start_matches("http://");
        format!(
            "http://git:{pat}@{host}/git/{}/{}.git",
            self.project_key, self.repo_slug
        )
    }

    /// 关停服务并自清理（成功路径）：精确硬删本测试经 HTTP 创建的数据与物理裸仓库；
    /// 失败（panic）不会走到这里，现场保留便于调试。
    fn shutdown(mut self) {
        let db = self.db.clone();
        let pid = self.pid;
        let ro_id = self.ro_id;
        self.rt.block_on(async move {
            use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
            use worksy_backend::entity::{
                commit_link, git_access_token, project, project_member, repository, user,
            };
            let repo_ids: Vec<i64> = repository::Entity::find()
                .filter(repository::Column::ProjectId.eq(pid))
                .all(&db)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|r| r.id)
                .collect();
            if !repo_ids.is_empty() {
                commit_link::Entity::delete_many()
                    .filter(commit_link::Column::RepoId.is_in(repo_ids.clone()))
                    .exec(&db)
                    .await
                    .ok();
                repository::Entity::delete_many()
                    .filter(repository::Column::Id.is_in(repo_ids))
                    .exec(&db)
                    .await
                    .ok();
            }
            // ro 用户的全部 PAT + boss 在本测试建的 name=itest PAT
            git_access_token::Entity::delete_many()
                .filter(
                    git_access_token::Column::UserId
                        .eq(ro_id)
                        .or(git_access_token::Column::Name.eq("itest")),
                )
                .exec(&db)
                .await
                .ok();
            project_member::Entity::delete_many()
                .filter(project_member::Column::ProjectId.eq(pid))
                .exec(&db)
                .await
                .ok();
            project::Entity::delete_by_id(pid).exec(&db).await.ok();
            user::Entity::delete_by_id(ro_id).exec(&db).await.ok();
        });
        // 物理裸仓库目录（cargo test 的 cwd = backend/，repos_root 默认 ./storage/repos）
        let _ = std::fs::remove_dir_all(format!("storage/repos/{}", self.project_key));
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        // 关停 runtime（drop 即可）。
        drop(self.rt);
    }
}

fn http_status(url: &str, basic: Option<(&str, &str)>) -> u16 {
    let c = reqwest::blocking::Client::new();
    let mut req = c.get(url);
    if let Some((u, p)) = basic {
        req = req.basic_auth(u, Some(p));
    }
    req.send().expect("send").status().as_u16()
}

#[test]
#[serial]
fn smart_http_clone_push_clone_roundtrip() {
    let Some(db_url) = test_db_url() else {
        eprintln!("skip: no test DB url");
        return;
    };
    if !git_available() {
        eprintln!("skip: no system git");
        return;
    }
    let env = TestEnv::start(&db_url);
    let pk = &env.project_key;
    let slug = &env.repo_slug;

    // (1) 无凭据 info/refs → 401
    let st = http_status(
        &format!(
            "{}/git/{pk}/{slug}.git/info/refs?service=git-upload-pack",
            env.base_url
        ),
        None,
    );
    assert_eq!(st, 401, "no-auth info/refs must be 401");

    // (2) 错误 PAT → 401
    let st = http_status(
        &format!(
            "{}/git/{pk}/{slug}.git/info/refs?service=git-upload-pack",
            env.base_url
        ),
        Some(("git", "wsy_000000000000_wrong")),
    );
    assert_eq!(st, 401, "bad PAT must be 401");

    // (3) 正确 PAT clone 空仓库
    let work = tempfile::tempdir().unwrap();
    let url = env.clone_url(&env.write_pat);
    let s = Command::new("git")
        .args(["clone", &url, "repo"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "clone empty must succeed");

    // (4) commit + push
    let repo_dir = work.path().join("repo");
    std::fs::write(repo_dir.join("README.md"), "hello\n").unwrap();
    for args in [
        vec!["add", "README.md"],
        vec![
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=tester",
            "commit",
            "-m",
            "init [SMK-1]",
        ],
        vec!["push", "origin", "HEAD:main"],
    ] {
        let s = Command::new("git")
            .args(&args)
            .current_dir(&repo_dir)
            .status()
            .unwrap();
        assert!(s.success(), "git {:?} must succeed", args);
    }

    // (5) 再 clone 有内容
    let s = Command::new("git")
        .args(["clone", &url, "repo2"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "clone with content must succeed");
    let readme = std::fs::read_to_string(work.path().join("repo2").join("README.md")).unwrap();
    assert_eq!(readme, "hello\n");

    env.shutdown();
}

#[test]
#[serial]
fn non_member_push_forbidden() {
    let Some(db_url) = test_db_url() else {
        eprintln!("skip: no test DB url");
        return;
    };
    if !git_available() {
        eprintln!("skip: no system git");
        return;
    }
    let env = TestEnv::start(&db_url);
    let work = tempfile::tempdir().unwrap();
    let url = env.clone_url(&env.readonly_pat);

    // 只读 po 成员能 clone（读=成员）
    let s = Command::new("git")
        .args(["clone", &url, "ro"])
        .current_dir(work.path())
        .status()
        .unwrap();
    assert!(s.success(), "readonly member clone ok");

    // push 应失败（403）
    let repo_dir = work.path().join("ro");
    std::fs::write(repo_dir.join("x.txt"), "x").unwrap();
    let _ = Command::new("git")
        .args(["add", "."])
        .current_dir(&repo_dir)
        .status();
    let _ = Command::new("git")
        .args([
            "-c",
            "user.email=a@b.c",
            "-c",
            "user.name=ro",
            "commit",
            "-m",
            "x",
        ])
        .current_dir(&repo_dir)
        .status();
    let s = Command::new("git")
        .args(["push", "origin", "HEAD:main"])
        .current_dir(&repo_dir)
        .status()
        .unwrap();
    assert!(!s.success(), "readonly member push must fail (403)");

    env.shutdown();
}
