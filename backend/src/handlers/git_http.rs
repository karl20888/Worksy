use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM},
        repository,
    },
    error::ApiError,
    services::{commit_link, git_pat, git_transport},
    state::AppState,
};

const WRITE_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/:project_key/:repo_slug/info/refs", get(info_refs))
        .route(
            "/:project_key/:repo_slug/git-upload-pack",
            post(upload_pack),
        )
        .route(
            "/:project_key/:repo_slug/git-receive-pack",
            post(receive_pack),
        )
        .layer(axum::extract::DefaultBodyLimit::disable())
}

#[derive(Debug, Deserialize)]
pub struct InfoRefsQuery {
    pub service: Option<String>,
}

/// git2 读裸仓库当前全部分支 (refname, sha) 快照。读失败返回空（钩子降级，不阻断 push）。
fn snapshot_branch_refs(disk_path: &str) -> Vec<(String, String)> {
    let repo = match git2::Repository::open_bare(disk_path) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("snapshot_branch_refs 打开裸仓库失败: {e}");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    if let Ok(branches) = repo.branches(Some(git2::BranchType::Local)) {
        for b in branches.flatten() {
            let (branch, _) = b;
            if let (Ok(Some(name)), Some(oid)) = (branch.name(), branch.get().target()) {
                out.push((name.to_string(), oid.to_string()));
            }
        }
    }
    out
}

/// 401 裸响应 + WWW-Authenticate（少了它 git 不会弹凭据重试）。
fn unauthorized() -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"Worksy Git\""),
    );
    (StatusCode::UNAUTHORIZED, headers, "Unauthorized").into_response()
}

/// /git/* 错误一律转裸 StatusCode（不套 JSON ApiError；401 带 WWW-Authenticate）。
fn git_err(e: ApiError) -> Response {
    match e {
        ApiError::Unauthorized => unauthorized(),
        ApiError::Forbidden => (StatusCode::FORBIDDEN, "Forbidden").into_response(),
        ApiError::NotFound(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
        ApiError::BadRequest(_) => (StatusCode::BAD_REQUEST, "Bad Request").into_response(),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "Internal Error").into_response(),
    }
}

/// 定位仓库（绝不用 URL 段直接拼路径）：project_key→project，slug→repository（去 .git）。
async fn locate_repo(
    state: &AppState,
    project_key: &str,
    repo_slug: &str,
) -> Result<repository::Model, ApiError> {
    let slug = repo_slug.trim_end_matches(".git");
    let proj = project::Entity::find()
        .filter(project::Column::Key.eq(project_key))
        .filter(project::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))?;
    repository::Entity::find()
        .filter(repository::Column::ProjectId.eq(proj.id))
        .filter(repository::Column::Slug.eq(slug))
        .filter(repository::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("repository"))
}

/// 认证 + 按 verb 选权限门。verb="upload-pack"=读=ensure_member；"receive-pack"=写=ROLE_DEV+。
/// 顺序：先 401（认证）后 403（授权）。
async fn authn_authz(
    state: &AppState,
    headers: &HeaderMap,
    repo: &repository::Model,
    verb: &str,
) -> Result<CurrentUser, ApiError> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let user = git_pat::authenticate(&state.db, auth_header).await?;
    if verb == "receive-pack" {
        ensure_role_in(&state.db, repo.project_id, &user, WRITE_ROLES).await?;
    } else {
        ensure_member(&state.db, repo.project_id, &user).await?;
    }
    Ok(user)
}

fn git_protocol(headers: &HeaderMap) -> Option<String> {
    headers
        .get("Git-Protocol")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

pub async fn info_refs(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    Query(q): Query<InfoRefsQuery>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let service = q
            .service
            .as_deref()
            .ok_or(ApiError::BadRequest("缺 service".into()))?;
        let verb = match service {
            "git-upload-pack" => "upload-pack",
            "git-receive-pack" => "receive-pack",
            _ => return Err(ApiError::BadRequest("非法 service".into())),
        };
        let repo = locate_repo(&state, &project_key, &repo_slug).await?;
        authn_authz(&state, &headers, &repo, verb).await?;
        let advertise = git_transport::advertise_refs(verb, &repo.disk_path).await?;
        let body = git_transport::info_refs_body(service, advertise);
        let mut resp = Response::new(Body::from(body));
        let ct = format!("application/x-git-{verb}-advertisement");
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_str(&ct).unwrap());
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        Ok::<_, ApiError>(resp)
    }
    .await;
    result.unwrap_or_else(git_err)
}

#[allow(clippy::too_many_arguments)]
async fn service_rpc(
    state: AppState,
    project_key: String,
    repo_slug: String,
    headers: HeaderMap,
    body: Body,
    verb: &'static str,
    expect_ct: &str,
    result_ct: &str,
) -> Response {
    let result = async {
        let ct = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ct != expect_ct {
            return Err(ApiError::BadRequest("Content-Type 不符".into()));
        }
        let repo = locate_repo(&state, &project_key, &repo_slug).await?;
        let pusher = authn_authz(&state, &headers, &repo, verb).await?;
        let is_gzip = headers
            .get(header::CONTENT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.eq_ignore_ascii_case("gzip"))
            .unwrap_or(false);
        let disk_path = repo.disk_path.clone();

        // 契约 C7：receive-pack push 前先快照旧 ref（git2 同步读，放 spawn_blocking）。
        let old_refs: Vec<(String, String)> = if verb == "receive-pack" {
            let dp = disk_path.clone();
            tokio::task::spawn_blocking(move || snapshot_branch_refs(&dp))
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let (resp_body, child) =
            git_transport::run_service(verb, &disk_path, git_protocol(&headers), is_gzip, body)
                .await?;

        // 契约 C7：handler 层负责 reap 子进程；receive-pack 成功(exit 0)后做 ref 快照对比 + push 钩子。
        // 子进程 stdout 已被 resp_body(ReaderStream) 拿走流式发往客户端；这里 spawn 一个 task
        // 在「stdout 流被发完 / 子进程结束」后 child.wait()。fire-and-forget，不阻塞响应返回。
        {
            let state_hook = state.clone();
            let repo_id = repo.id;
            let pusher_id = pusher.id;
            let dp_after = disk_path.clone();
            let is_push = verb == "receive-pack";
            tokio::spawn(async move {
                let mut child = child;
                match child.wait().await {
                    Ok(status) if is_push && status.success() => {
                        let new_refs =
                            tokio::task::spawn_blocking(move || snapshot_branch_refs(&dp_after))
                                .await
                                .unwrap_or_default();
                        // 把 push 前后快照配对成全名 RefUpdate 列表喂给钩子：
                        // 遍历 new_refs（短名），在 old_refs 找同名取旧 sha（找不到=新分支，用全 0）。
                        // snapshot_branch_refs 返回短名（如 "main"），钩子内按 "refs/heads/" 前缀过滤，故补全名。
                        const ZERO_SHA: &str = "0000000000000000000000000000000000000000";
                        let ref_updates: Vec<commit_link::RefUpdate> = new_refs
                            .iter()
                            .map(|(name, new_sha)| {
                                let old_sha = old_refs
                                    .iter()
                                    .find(|(on, _)| on == name)
                                    .map(|(_, os)| os.clone())
                                    .unwrap_or_else(|| ZERO_SHA.to_string());
                                commit_link::RefUpdate {
                                    ref_name: format!("refs/heads/{name}"),
                                    old_sha,
                                    new_sha: new_sha.clone(),
                                }
                            })
                            .collect();
                        // fire-and-forget push 钩子（M3：revwalk 取新提交 + 幂等写 commit_links + 通知经办人）。
                        commit_link::link_commits_for_push(
                            state_hook,
                            repo_id,
                            ref_updates,
                            pusher_id,
                        )
                        .await;
                    }
                    Ok(_) => {} // upload-pack 或 push 非 0 退出：仅 reap，不触钩子
                    Err(e) => tracing::warn!("子进程 wait 失败: {e}"),
                }
            });
        }

        let mut resp = Response::new(resp_body);
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_str(result_ct).unwrap(),
        );
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        Ok::<_, ApiError>(resp)
    }
    .await;
    result.unwrap_or_else(git_err)
}

pub async fn upload_pack(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    service_rpc(
        state,
        project_key,
        repo_slug,
        headers,
        body,
        "upload-pack",
        "application/x-git-upload-pack-request",
        "application/x-git-upload-pack-result",
    )
    .await
}

pub async fn receive_pack(
    State(state): State<AppState>,
    Path((project_key, repo_slug)): Path<(String, String)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    service_rpc(
        state,
        project_key,
        repo_slug,
        headers,
        body,
        "receive-pack",
        "application/x-git-receive-pack-request",
        "application/x-git-receive-pack-result",
    )
    .await
}
