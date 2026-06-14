use axum::{
    extract::{Query, State},
    Json,
};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::{
    auth::middleware::CurrentUser,
    entity::{document, project, project_member, repository, user, work_item},
    error::ApiResult,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct SearchHits {
    pub query: String,
    pub projects: Vec<ProjectHit>,
    pub work_items: Vec<WorkItemHit>,
    pub documents: Vec<DocumentHit>,
    pub repos: Vec<RepoHit>,
    pub users: Vec<UserHit>,
    pub total: usize,
}

#[derive(Debug, Serialize)]
pub struct RepoHit {
    pub id: i64,
    pub project_id: i64,
    pub project_key: String,
    pub slug: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProjectHit {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct WorkItemHit {
    pub id: i64,
    pub project_id: i64,
    pub project_key: String,
    pub key: String,
    pub title: String,
    pub r#type: String,
    pub status: String,
    pub priority: String,
}

#[derive(Debug, Serialize)]
pub struct DocumentHit {
    pub id: i64,
    pub project_id: i64,
    pub project_key: String,
    pub title: String,
    pub kind: String,
}

#[derive(Debug, Serialize)]
pub struct UserHit {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub email: String,
}

pub async fn search(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<SearchHits>> {
    let needle = q.q.trim().to_string();
    if needle.is_empty() {
        return Ok(Json(SearchHits {
            query: needle,
            projects: vec![],
            work_items: vec![],
            documents: vec![],
            repos: vec![],
            users: vec![],
            total: 0,
        }));
    }
    let limit = q.limit.unwrap_or(8).clamp(1, 30);
    let like = format!("%{}%", needle);

    // 1) 先查"用户可见的项目集合"，后面跨表过滤都基于它
    let visible_project_ids: Vec<i64> = if user.is_super_admin() {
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
    let visible_set: HashSet<i64> = visible_project_ids.iter().copied().collect();

    // 2) 项目命中
    let mut proj_query = project::Entity::find()
        .filter(project::Column::DeletedAt.is_null())
        .filter(
            project::Column::Name
                .like(&like)
                .or(project::Column::Key.like(&like))
                .or(project::Column::Description.like(&like)),
        );
    if !user.is_super_admin() {
        if visible_project_ids.is_empty() {
            proj_query = proj_query.filter(project::Column::Id.eq(-1)); // 强制空
        } else {
            proj_query = proj_query.filter(project::Column::Id.is_in(visible_project_ids.clone()));
        }
    }
    let projects = proj_query
        .order_by_desc(project::Column::UpdatedAt)
        .limit(limit)
        .all(&state.db)
        .await?;

    // 3) 工作项命中
    let mut wi_query = work_item::Entity::find()
        .filter(work_item::Column::DeletedAt.is_null())
        .filter(
            work_item::Column::Title
                .like(&like)
                .or(work_item::Column::Key.like(&like)),
        );
    if !user.is_super_admin() {
        if visible_project_ids.is_empty() {
            wi_query = wi_query.filter(work_item::Column::Id.eq(-1));
        } else {
            wi_query =
                wi_query.filter(work_item::Column::ProjectId.is_in(visible_project_ids.clone()));
        }
    }
    let wis = wi_query
        .order_by_desc(work_item::Column::UpdatedAt)
        .limit(limit * 2)
        .all(&state.db)
        .await?;

    // 4) 文档命中
    let mut doc_query = document::Entity::find()
        .filter(document::Column::DeletedAt.is_null())
        .filter(document::Column::Title.like(&like));
    if !user.is_super_admin() {
        if visible_project_ids.is_empty() {
            doc_query = doc_query.filter(document::Column::Id.eq(-1));
        } else {
            doc_query =
                doc_query.filter(document::Column::ProjectId.is_in(visible_project_ids.clone()));
        }
    }
    let docs = doc_query
        .order_by_desc(document::Column::UpdatedAt)
        .limit(limit)
        .all(&state.db)
        .await?;

    // 4.5) 仓库命中（按仓库名/slug/描述，限可见项目；代码内容搜索见单仓 /repos/:id/search）
    let mut repo_query = repository::Entity::find()
        .filter(repository::Column::DeletedAt.is_null())
        .filter(
            repository::Column::Name
                .like(&like)
                .or(repository::Column::Slug.like(&like))
                .or(repository::Column::Description.like(&like)),
        );
    if !user.is_super_admin() {
        if visible_project_ids.is_empty() {
            repo_query = repo_query.filter(repository::Column::Id.eq(-1));
        } else {
            repo_query =
                repo_query.filter(repository::Column::ProjectId.is_in(visible_project_ids.clone()));
        }
    }
    let repos = repo_query
        .order_by_desc(repository::Column::UpdatedAt)
        .limit(limit)
        .all(&state.db)
        .await?;

    // 5) 用户命中（仅限与自己有交集项目的成员，super_admin 看全部活跃用户）
    let mut user_query = user::Entity::find()
        .filter(user::Column::DeletedAt.is_null())
        .filter(user::Column::IsActive.eq(true))
        .filter(
            user::Column::Username
                .like(&like)
                .or(user::Column::Email.like(&like))
                .or(user::Column::DisplayName.like(&like)),
        );
    if !user.is_super_admin() {
        if visible_project_ids.is_empty() {
            user_query = user_query.filter(user::Column::Id.eq(-1));
        } else {
            user_query = user_query
                .join(JoinType::InnerJoin, user::Relation::Organization.def())
                .join(
                    JoinType::InnerJoin,
                    project_member::Relation::User.def().rev(),
                )
                .filter(project_member::Column::ProjectId.is_in(visible_project_ids.clone()))
                .distinct();
        }
    }
    let users = user_query.limit(limit).all(&state.db).await?;

    // 6) 拼项目 key 映射
    let need_keys: HashSet<i64> = wis
        .iter()
        .map(|w| w.project_id)
        .chain(docs.iter().map(|d| d.project_id))
        .chain(repos.iter().map(|r| r.project_id))
        .collect();
    let key_map: std::collections::HashMap<i64, String> = if need_keys.is_empty() {
        Default::default()
    } else {
        project::Entity::find()
            .filter(project::Column::Id.is_in(need_keys.into_iter().collect::<Vec<_>>()))
            .all(&state.db)
            .await?
            .into_iter()
            .map(|p| (p.id, p.key))
            .collect()
    };

    // 7) 序列化
    let project_hits: Vec<ProjectHit> = projects
        .into_iter()
        .map(|p| ProjectHit {
            id: p.id,
            key: p.key,
            name: p.name,
            description: p.description,
        })
        .collect();

    let mut wi_hits: Vec<WorkItemHit> = wis
        .into_iter()
        .filter(|w| user.is_super_admin() || visible_set.contains(&w.project_id))
        .map(|w| WorkItemHit {
            id: w.id,
            project_id: w.project_id,
            project_key: key_map.get(&w.project_id).cloned().unwrap_or_default(),
            key: w.key,
            title: w.title,
            r#type: w.r#type,
            status: w.status,
            priority: w.priority,
        })
        .collect();
    wi_hits.truncate(limit as usize);

    let doc_hits: Vec<DocumentHit> = docs
        .into_iter()
        .map(|d| DocumentHit {
            id: d.id,
            project_id: d.project_id,
            project_key: key_map.get(&d.project_id).cloned().unwrap_or_default(),
            title: d.title,
            kind: d.kind,
        })
        .collect();

    let repo_hits: Vec<RepoHit> = repos
        .into_iter()
        .map(|r| RepoHit {
            id: r.id,
            project_id: r.project_id,
            project_key: key_map.get(&r.project_id).cloned().unwrap_or_default(),
            slug: r.slug,
            name: r.name,
            description: r.description,
        })
        .collect();

    let user_hits: Vec<UserHit> = users
        .into_iter()
        .map(|u| UserHit {
            id: u.id,
            username: u.username,
            display_name: u.display_name,
            email: u.email,
        })
        .collect();

    let total =
        project_hits.len() + wi_hits.len() + doc_hits.len() + repo_hits.len() + user_hits.len();
    Ok(Json(SearchHits {
        query: needle,
        projects: project_hits,
        work_items: wi_hits,
        documents: doc_hits,
        repos: repo_hits,
        users: user_hits,
        total,
    }))
}
