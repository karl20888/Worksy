//! 统一 @ 引用系统的查询端点：
//! - `GET /projects/:id/mention-search` —— 选择器数据源（限当前项目）
//! - `GET /references/resolve`           —— 批量把 token 解析成当前 {label,title,exists,url_hint}
//! - `GET /references/backlinks`         —— "谁引用了我"反链
//!
//! 注：repo_file token 带 `?ref=&path=` 查询串，不适合塞进 resolve 的逗号串；
//! repo_file 的 chip 由前端直接用 token 自身渲染（path 就在 token 里），故
//! resolve 只处理 4 类实体（work_item/document/drawing/design）。

use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{
        comment, design, document, drawing,
        entity_reference::{
            self, is_valid_target_type, SOURCE_COMMENT, SOURCE_DOCUMENT, SOURCE_WORK_ITEM,
            TARGET_DESIGN, TARGET_DOCUMENT, TARGET_DRAWING, TARGET_REPO_FILE, TARGET_WORK_ITEM,
        },
        project, project_member, repository, user, work_item,
    },
    error::{ApiError, ApiResult},
    services::repo_browse,
    state::AppState,
};

// ============ 可见项目集合（同 search.rs 口径）============

async fn visible_project_ids(state: &AppState, user: &CurrentUser) -> ApiResult<Vec<i64>> {
    let ids = if user.is_super_admin() {
        project::Entity::find()
            .filter(project::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
            .into_iter()
            .map(|p| p.id)
            .collect()
    } else {
        project_member::Entity::find()
            .filter(project_member::Column::UserId.eq(user.id))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|m| m.project_id)
            .collect()
    };
    Ok(ids)
}

/// percent-encode 文件路径用于嵌入 token（保留 a-z A-Z 0-9 / . _ -，其余转 %XX）。
/// 与前端 encodeRefPath 对齐，且确保不含会破坏 Markdown 链接的 `()[]空白`。
fn encode_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-');
        if keep {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{:02X}", b));
        }
    }
    out
}

// ============ 1. mention-search ============

#[derive(Debug, Deserialize)]
pub struct MentionSearchQuery {
    pub q: String,
    /// 逗号分隔类型过滤： work_item,document,drawing,design,repo_file,user（缺省全给）
    pub types: Option<String>,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct MentionItem {
    /// "user" | "reference"
    pub kind: String,
    /// reference 的目标类型；user 为 None
    pub r#type: Option<String>,
    pub id: i64,
    /// 主标签：work_item.key / 标题 / display_name / 文件路径
    pub label: String,
    /// 副标签：标题 / @username / 仓库名
    pub sublabel: Option<String>,
    /// work_item 细分（story/task/bug），供 chip 配色
    pub item_type: Option<String>,
    /// 完整 worksy token（user 为 None，前端走 @username）
    pub token: Option<String>,
    /// 仅 user
    pub username: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MentionSearchResult {
    pub items: Vec<MentionItem>,
}

pub async fn mention_search(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Query(q): Query<MentionSearchQuery>,
) -> ApiResult<Json<MentionSearchResult>> {
    ensure_member(&state.db, project_id, &user).await?;
    let needle = q.q.trim().to_string();
    let limit = q.limit.unwrap_or(6).clamp(1, 20);
    let like = format!("%{}%", needle);
    let want = |t: &str| {
        q.types
            .as_deref()
            .map(|s| s.split(',').any(|x| x.trim() == t))
            .unwrap_or(true)
    };

    let mut items: Vec<MentionItem> = Vec::new();

    // 工作项
    if want("work_item") {
        let rows = work_item::Entity::find()
            .filter(work_item::Column::ProjectId.eq(project_id))
            .filter(work_item::Column::DeletedAt.is_null())
            .filter(
                work_item::Column::Title
                    .like(&like)
                    .or(work_item::Column::Key.like(&like)),
            )
            .order_by_desc(work_item::Column::UpdatedAt)
            .limit(limit)
            .all(&state.db)
            .await?;
        for w in rows {
            items.push(MentionItem {
                kind: "reference".into(),
                r#type: Some(TARGET_WORK_ITEM.into()),
                id: w.id,
                label: w.key.clone(),
                sublabel: Some(w.title),
                item_type: Some(w.r#type),
                token: Some(format!("worksy:work_item:{}", w.id)),
                username: None,
                avatar_url: None,
            });
        }
    }

    // 文档（排除 folder）
    if want("document") {
        let rows = document::Entity::find()
            .filter(document::Column::ProjectId.eq(project_id))
            .filter(document::Column::DeletedAt.is_null())
            .filter(document::Column::Kind.ne("folder"))
            .filter(document::Column::Title.like(&like))
            .order_by_desc(document::Column::UpdatedAt)
            .limit(limit)
            .all(&state.db)
            .await?;
        for d in rows {
            items.push(MentionItem {
                kind: "reference".into(),
                r#type: Some(TARGET_DOCUMENT.into()),
                id: d.id,
                label: d.title,
                sublabel: None,
                item_type: Some(d.kind),
                token: Some(format!("worksy:document:{}", d.id)),
                username: None,
                avatar_url: None,
            });
        }
    }

    // 画板
    if want("drawing") {
        let rows = drawing::Entity::find()
            .filter(drawing::Column::ProjectId.eq(project_id))
            .filter(drawing::Column::DeletedAt.is_null())
            .filter(
                drawing::Column::Title
                    .like(&like)
                    .or(drawing::Column::Key.like(&like)),
            )
            .order_by_desc(drawing::Column::UpdatedAt)
            .limit(limit)
            .all(&state.db)
            .await?;
        for d in rows {
            items.push(MentionItem {
                kind: "reference".into(),
                r#type: Some(TARGET_DRAWING.into()),
                id: d.id,
                label: d.key.clone(),
                sublabel: Some(d.title),
                item_type: None,
                token: Some(format!("worksy:drawing:{}", d.id)),
                username: None,
                avatar_url: None,
            });
        }
    }

    // 设计
    if want("design") {
        let rows = design::Entity::find()
            .filter(design::Column::ProjectId.eq(project_id))
            .filter(design::Column::DeletedAt.is_null())
            .filter(
                design::Column::Title
                    .like(&like)
                    .or(design::Column::Key.like(&like)),
            )
            .order_by_desc(design::Column::UpdatedAt)
            .limit(limit)
            .all(&state.db)
            .await?;
        for d in rows {
            items.push(MentionItem {
                kind: "reference".into(),
                r#type: Some(TARGET_DESIGN.into()),
                id: d.id,
                label: d.key.clone(),
                sublabel: Some(d.title),
                item_type: None,
                token: Some(format!("worksy:design:{}", d.id)),
                username: None,
                avatar_url: None,
            });
        }
    }

    // 用户（限本项目成员）
    if want("user") {
        let member_ids: Vec<i64> = project_member::Entity::find()
            .filter(project_member::Column::ProjectId.eq(project_id))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|m| m.user_id)
            .collect();
        if !member_ids.is_empty() {
            let mut uq = user::Entity::find()
                .filter(user::Column::Id.is_in(member_ids))
                .filter(user::Column::DeletedAt.is_null())
                .filter(user::Column::IsActive.eq(true));
            if !needle.is_empty() {
                uq = uq.filter(
                    user::Column::Username
                        .like(&like)
                        .or(user::Column::DisplayName.like(&like)),
                );
            }
            let rows = uq.limit(limit).all(&state.db).await?;
            for u in rows {
                items.push(MentionItem {
                    kind: "user".into(),
                    r#type: None,
                    id: u.id,
                    label: u.display_name,
                    sublabel: Some(format!("@{}", u.username)),
                    item_type: None,
                    token: None,
                    username: Some(u.username),
                    avatar_url: u.avatar_url,
                });
            }
        }
    }

    // 代码文件（限本项目仓库默认分支；query 长度 >=2 才搜，避免空扫大仓）
    if want("repo_file") && needle.chars().count() >= 2 {
        let repos = repository::Entity::find()
            .filter(repository::Column::ProjectId.eq(project_id))
            .filter(repository::Column::DeletedAt.is_null())
            .order_by_desc(repository::Column::UpdatedAt)
            .limit(5)
            .all(&state.db)
            .await?;
        let needle_lc = needle.to_lowercase();
        let mut file_count = 0usize;
        'repos: for repo in repos {
            let disk = repo.disk_path.clone();
            let branch = repo.default_branch.clone();
            let listed = tokio::task::spawn_blocking(move || {
                repo_browse::list_all_files(&disk, &branch)
            })
            .await
            .ok()
            .and_then(|r| r.ok());
            let Some(list) = listed else { continue };
            for path in list.paths {
                if path.to_lowercase().contains(&needle_lc) {
                    items.push(MentionItem {
                        kind: "reference".into(),
                        r#type: Some(TARGET_REPO_FILE.into()),
                        id: repo.id,
                        label: path.clone(),
                        sublabel: Some(repo.slug.clone()),
                        item_type: None,
                        token: Some(format!(
                            "worksy:repo_file:{}?ref={}&path={}",
                            repo.id,
                            encode_path(&list.r#ref),
                            encode_path(&path),
                        )),
                        username: None,
                        avatar_url: None,
                    });
                    file_count += 1;
                    if file_count >= limit as usize {
                        break 'repos;
                    }
                }
            }
        }
    }

    Ok(Json(MentionSearchResult { items }))
}

// ============ 2. resolve ============

#[derive(Debug, Deserialize)]
pub struct ResolveQuery {
    /// 逗号分隔： "work_item:1,document:2,drawing:7"（不含 repo_file）
    pub refs: String,
}

#[derive(Debug, Serialize)]
pub struct ResolvedRef {
    pub target_type: String,
    pub target_id: i64,
    pub exists: bool,
    pub label: Option<String>,
    pub title: Option<String>,
    pub url_hint: Option<String>,
    pub project_id: Option<i64>,
}

pub async fn resolve_refs(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<ResolveQuery>,
) -> ApiResult<Json<Vec<ResolvedRef>>> {
    let visible: HashSet<i64> = visible_project_ids(&state, &user)
        .await?
        .into_iter()
        .collect();
    let is_super = user.is_super_admin();

    let mut out = Vec::new();
    for tok in q.refs.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let Some((tt, ids)) = tok.split_once(':') else {
            continue;
        };
        let Ok(tid) = ids.parse::<i64>() else { continue };
        if !is_valid_target_type(tt) || tt == TARGET_REPO_FILE {
            out.push(ResolvedRef {
                target_type: tt.into(),
                target_id: tid,
                exists: false,
                label: None,
                title: None,
                url_hint: None,
                project_id: None,
            });
            continue;
        }
        out.push(resolve_one(&state, tt, tid, &visible, is_super).await?);
    }
    Ok(Json(out))
}

async fn resolve_one(
    state: &AppState,
    tt: &str,
    tid: i64,
    visible: &HashSet<i64>,
    is_super: bool,
) -> ApiResult<ResolvedRef> {
    let vis = |pid: i64| is_super || visible.contains(&pid);
    let miss = |tt: &str| ResolvedRef {
        target_type: tt.into(),
        target_id: tid,
        exists: false,
        label: None,
        title: None,
        url_hint: None,
        project_id: None,
    };
    let hit = |tt: &str, pid: i64, label: String, title: String, url: String| ResolvedRef {
        target_type: tt.into(),
        target_id: tid,
        exists: true,
        label: Some(label),
        title: Some(title),
        url_hint: Some(url),
        project_id: Some(pid),
    };

    match tt {
        TARGET_WORK_ITEM => {
            let row = work_item::Entity::find_by_id(tid)
                .filter(work_item::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?;
            Ok(match row {
                Some(w) if vis(w.project_id) => hit(
                    tt,
                    w.project_id,
                    w.key.clone(),
                    w.title,
                    format!("/work-items/{}", w.id),
                ),
                _ => miss(tt),
            })
        }
        TARGET_DOCUMENT => {
            let row = document::Entity::find_by_id(tid)
                .filter(document::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?;
            Ok(match row {
                Some(d) if vis(d.project_id) => hit(
                    tt,
                    d.project_id,
                    d.title.clone(),
                    d.title,
                    format!("/projects/{}/docs?doc={}", d.project_id, d.id),
                ),
                _ => miss(tt),
            })
        }
        TARGET_DRAWING => {
            let row = drawing::Entity::find_by_id(tid)
                .filter(drawing::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?;
            Ok(match row {
                Some(d) if vis(d.project_id) => hit(
                    tt,
                    d.project_id,
                    d.key.clone(),
                    d.title,
                    format!("/projects/{}/drawings/{}", d.project_id, d.id),
                ),
                _ => miss(tt),
            })
        }
        TARGET_DESIGN => {
            let row = design::Entity::find_by_id(tid)
                .filter(design::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?;
            Ok(match row {
                Some(d) if vis(d.project_id) => hit(
                    tt,
                    d.project_id,
                    d.key.clone(),
                    d.title,
                    format!("/projects/{}/designs/{}", d.project_id, d.id),
                ),
                _ => miss(tt),
            })
        }
        _ => Ok(miss(tt)),
    }
}

// ============ 3. backlinks ============

#[derive(Debug, Deserialize)]
pub struct BacklinksQuery {
    pub target_type: String,
    pub target_id: i64,
}

#[derive(Debug, Serialize)]
pub struct Backlink {
    pub source_type: String,
    pub source_id: i64,
    pub project_id: i64,
    pub label: String,
    pub url_hint: String,
    pub created_at: String,
}

pub async fn backlinks(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<BacklinksQuery>,
) -> ApiResult<Json<Vec<Backlink>>> {
    if !is_valid_target_type(&q.target_type) {
        return Err(ApiError::BadRequest("非法的 target_type".into()));
    }
    // 鉴权：你能看见这个 target 所在 project 才看得到谁引用它
    let target_project = target_project_id(&state, &q.target_type, q.target_id)
        .await?
        .ok_or(ApiError::NotFound("引用目标"))?;
    ensure_member(&state.db, target_project, &user).await?;

    let rows = entity_reference::Entity::find()
        .filter(entity_reference::Column::TargetType.eq(q.target_type.clone()))
        .filter(entity_reference::Column::TargetId.eq(q.target_id))
        .filter(entity_reference::Column::DeletedAt.is_null())
        .order_by_desc(entity_reference::Column::CreatedAt)
        .all(&state.db)
        .await?;

    let mut out = Vec::new();
    for r in rows {
        if let Some((label, url_hint)) = source_label(&state, &r.source_type, r.source_id).await? {
            out.push(Backlink {
                source_type: r.source_type,
                source_id: r.source_id,
                project_id: r.project_id,
                label,
                url_hint,
                created_at: r.created_at.to_rfc3339(),
            });
        }
    }
    Ok(Json(out))
}

/// target 所在 project（用于反链鉴权）。repo_file 的 target_id 是 repo_id。
async fn target_project_id(
    state: &AppState,
    target_type: &str,
    target_id: i64,
) -> ApiResult<Option<i64>> {
    let pid = match target_type {
        TARGET_WORK_ITEM => work_item::Entity::find_by_id(target_id)
            .one(&state.db)
            .await?
            .map(|w| w.project_id),
        TARGET_DOCUMENT => document::Entity::find_by_id(target_id)
            .one(&state.db)
            .await?
            .map(|d| d.project_id),
        TARGET_DRAWING => drawing::Entity::find_by_id(target_id)
            .one(&state.db)
            .await?
            .map(|d| d.project_id),
        TARGET_DESIGN => design::Entity::find_by_id(target_id)
            .one(&state.db)
            .await?
            .map(|d| d.project_id),
        TARGET_REPO_FILE => repository::Entity::find_by_id(target_id)
            .one(&state.db)
            .await?
            .map(|r| r.project_id),
        _ => None,
    };
    Ok(pid)
}

/// 解析 source 的展示标签 + 跳转 url_hint。source 已软删 → None（反链不显示）。
async fn source_label(
    state: &AppState,
    source_type: &str,
    source_id: i64,
) -> ApiResult<Option<(String, String)>> {
    let res = match source_type {
        SOURCE_WORK_ITEM => work_item::Entity::find_by_id(source_id)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .map(|w| {
                (
                    format!("{} {}", w.key, w.title),
                    format!("/work-items/{}", w.id),
                )
            }),
        SOURCE_DOCUMENT => document::Entity::find_by_id(source_id)
            .filter(document::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .map(|d| {
                (
                    format!("文档「{}」", d.title),
                    format!("/projects/{}/docs?doc={}", d.project_id, d.id),
                )
            }),
        SOURCE_COMMENT => {
            // 评论挂在 work_item / document 上，跳到宿主页
            let c = comment::Entity::find_by_id(source_id)
                .filter(comment::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?;
            match c {
                Some(c) => {
                    let url = match c.target_type.as_str() {
                        "work_item" => format!("/work-items/{}", c.target_id),
                        "document" => format!("/projects/{}/docs?doc={}", c.project_id, c.target_id),
                        _ => format!("/projects/{}", c.project_id),
                    };
                    Some(("评论".to_string(), url))
                }
                None => None,
            }
        }
        _ => None,
    };
    Ok(res)
}
