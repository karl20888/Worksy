use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_PO},
        wiki_page::{self, default_title_for, is_valid_slug, WIKI_SLUGS},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Serialize)]
pub struct WikiPageView {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub content: Option<String>,
    pub updated_by: Option<i64>,
    pub updated_at: String,
}

impl From<wiki_page::Model> for WikiPageView {
    fn from(m: wiki_page::Model) -> Self {
        Self {
            id: m.id,
            slug: m.slug,
            title: m.title,
            content: m.content,
            updated_by: m.updated_by,
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateWikiPayload {
    pub title: Option<String>,
    pub content: Option<String>,
}

// ============ Handlers ============

/// GET /api/projects/:id/wiki/pages
pub async fn list_wiki_pages(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<WikiPageView>>> {
    // 项目存在性 + 取 org_id
    let proj = project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    // 已存在的 wiki 页
    let existing = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .filter(wiki_page::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;
    let existing_slugs: HashSet<String> =
        existing.iter().map(|p| p.slug.clone()).collect();

    // Lazy-init: 缺哪个补哪个；依赖 (project_id, slug) UNIQUE 抵御并发
    let now = time::now();
    for (slug, title) in WIKI_SLUGS {
        if existing_slugs.contains(*slug) {
            continue;
        }
        let am = wiki_page::ActiveModel {
            org_id: Set(proj.org_id),
            project_id: Set(project_id),
            slug: Set((*slug).to_string()),
            title: Set((*title).to_string()),
            content: Set(None),
            updated_by: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        // 并发对手可能已经插入，UNIQUE 冲突时继续即可；但要 warn! 让 schema drift 等真实故障在默认日志级别可见
        if let Err(e) = am.insert(&state.db).await {
            tracing::warn!(
                "wiki lazy-init insert skipped (likely concurrent winner, but could be schema drift): {e}"
            );
        }
    }

    // 重查 5 页
    let rows = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .filter(wiki_page::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;
    let by_slug: HashMap<String, wiki_page::Model> =
        rows.into_iter().map(|r| (r.slug.clone(), r)).collect();

    // 严格按 WIKI_SLUGS 顺序输出
    let views: Vec<WikiPageView> = WIKI_SLUGS
        .iter()
        .filter_map(|(slug, _)| by_slug.get(*slug).cloned().map(WikiPageView::from))
        .collect();

    // 不变量断言：lazy-init + 重查后，必须凑齐 WIKI_SLUGS 全部页面
    if views.len() != WIKI_SLUGS.len() {
        return Err(ApiError::Internal(anyhow::anyhow!(
            "wiki lazy-init produced {} pages, expected {}",
            views.len(),
            WIKI_SLUGS.len()
        )));
    }

    Ok(Json(views))
}

/// PATCH /api/projects/:id/wiki/pages/:slug
pub async fn update_wiki_page(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((project_id, slug)): Path<(i64, String)>,
    Json(payload): Json<UpdateWikiPayload>,
) -> ApiResult<Json<WikiPageView>> {
    if !is_valid_slug(&slug) {
        return Err(ApiError::BadRequest("无效的 Wiki slug".into()));
    }

    // title 若给了则不能为空白
    if let Some(title) = payload.title.as_ref() {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
    }

    ensure_role_in(
        &state.db,
        project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_PO],
    )
    .await?;

    // 取项目 org_id（同时校验项目存在）
    let proj = project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    // 找现有页；若没有则按需 lazy-create
    let now = time::now();
    let existing = wiki_page::Entity::find()
        .filter(wiki_page::Column::ProjectId.eq(project_id))
        .filter(wiki_page::Column::Slug.eq(slug.clone()))
        .filter(wiki_page::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?;

    let row = if let Some(r) = existing {
        r
    } else {
        let default_title = default_title_for(&slug).expect("slug已通过 is_valid_slug 校验");
        let am = wiki_page::ActiveModel {
            org_id: Set(proj.org_id),
            project_id: Set(project_id),
            slug: Set(slug.clone()),
            title: Set(default_title.to_string()),
            content: Set(None),
            updated_by: Set(None),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        match am.insert(&state.db).await {
            Ok(m) => m,
            Err(err) => {
                // 重查复合唯一键，若已存在 → 并发胜出者已写入，幂等吞下；否则向上传递原始 err
                let recovered = wiki_page::Entity::find()
                    .filter(wiki_page::Column::ProjectId.eq(project_id))
                    .filter(wiki_page::Column::Slug.eq(slug.clone()))
                    .filter(wiki_page::Column::DeletedAt.is_null())
                    .one(&state.db)
                    .await?;
                match recovered {
                    Some(m) => m,
                    None => return Err(ApiError::Internal(anyhow::anyhow!(err))),
                }
            }
        }
    };

    // 空 PATCH（title/content 都没给）→ 直接返回（lazy-init 已完成），不写 updated_at / 不发 audit
    if payload.title.is_none() && payload.content.is_none() {
        return Ok(Json(WikiPageView::from(row)));
    }

    // 应用 payload
    let mut am: wiki_page::ActiveModel = row.into();
    if let Some(title) = payload.title {
        am.title = Set(title.trim().to_string());
    }
    if let Some(content) = payload.content {
        am.content = Set(Some(content));
    }
    am.updated_by = Set(Some(user.id));
    am.updated_at = Set(now);
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_WIKI_UPDATE,
            target_type: audit::TARGET_WIKI_PAGE,
            target_id: updated.id,
            project_id: Some(project_id),
            summary: format!("更新了 Wiki 页面：{}", updated.title),
            before: None,
            after: Some(serde_json::json!({
                "slug": updated.slug,
                "title": updated.title,
            })),
        },
    )
    .await;

    Ok(Json(WikiPageView::from(updated)))
}
