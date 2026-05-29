use axum::{
    extract::{Path, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        document::{self, is_valid_kind, KIND_DOC, KIND_FOLDER},
        document_revision, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

const EDITOR_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA, ROLE_PO];
const MANAGER_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM];

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateDocumentPayload {
    pub title: String,
    pub kind: Option<String>, // "doc" | "folder"，默认 doc
    pub parent_id: Option<i64>,
    pub content: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateDocumentPayload {
    pub title: Option<String>,
    pub parent_id: Option<Option<i64>>,
    pub content: Option<String>,
    /// true 时把当前 content 落一条 revision（不传或 false 不落）
    pub save_revision: Option<bool>,
    pub revision_note: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct DocumentBrief {
    pub id: i64,
    pub project_id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub kind: String,
    pub version: i32,
    pub author_id: i64,
    pub sort_order: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct DocumentDetail {
    #[serde(flatten)]
    pub brief: DocumentBrief,
    pub content: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RevisionView {
    pub id: i64,
    pub document_id: i64,
    pub version: i32,
    pub author_id: i64,
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct RevisionDetail {
    #[serde(flatten)]
    pub view: RevisionView,
    pub content: String,
}

fn to_brief(m: &document::Model) -> DocumentBrief {
    DocumentBrief {
        id: m.id,
        project_id: m.project_id,
        parent_id: m.parent_id,
        title: m.title.clone(),
        kind: m.kind.clone(),
        version: m.version,
        author_id: m.author_id,
        sort_order: m.sort_order,
        created_at: m.created_at.to_rfc3339(),
        updated_at: m.updated_at.to_rfc3339(),
    }
}

// ============ Handlers ============

pub async fn list_documents(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
) -> ApiResult<Json<Vec<DocumentBrief>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let rows = document::Entity::find()
        .filter(document::Column::ProjectId.eq(project_id))
        .filter(document::Column::DeletedAt.is_null())
        .order_by_asc(document::Column::SortOrder)
        .order_by_asc(document::Column::Id)
        .all(&state.db)
        .await?;
    Ok(Json(rows.iter().map(to_brief).collect()))
}

pub async fn create_document(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateDocumentPayload>,
) -> ApiResult<Json<DocumentDetail>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_role_in(&state.db, project_id, &user, EDITOR_ROLES).await?;

    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }
    let kind = payload.kind.unwrap_or_else(|| KIND_DOC.to_string());
    if !is_valid_kind(&kind) {
        return Err(ApiError::BadRequest("非法的 kind".into()));
    }
    // parent 必须在同项目里
    if let Some(parent_id) = payload.parent_id {
        let parent = document::Entity::find_by_id(parent_id)
            .filter(document::Column::DeletedAt.is_null())
            .one(&state.db)
            .await?
            .ok_or(ApiError::NotFound("父目录"))?;
        if parent.project_id != project_id {
            return Err(ApiError::BadRequest("父目录不属于本项目".into()));
        }
        if parent.kind != KIND_FOLDER {
            return Err(ApiError::BadRequest("父级必须是目录".into()));
        }
    }

    let now = time::now();
    let content = if kind == KIND_FOLDER {
        None
    } else {
        Some(payload.content.unwrap_or_default())
    };

    let am = document::ActiveModel {
        project_id: Set(project_id),
        parent_id: Set(payload.parent_id),
        title: Set(payload.title),
        kind: Set(kind),
        content: Set(content),
        version: Set(1),
        author_id: Set(user.id),
        sort_order: Set(0),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;
    let brief = to_brief(&inserted);

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_DOCUMENT_CREATE,
            target_type: audit::TARGET_DOCUMENT,
            target_id: inserted.id,
            project_id: Some(project_id),
            summary: format!(
                "新建{}「{}」",
                if inserted.kind == "folder" {
                    "目录"
                } else {
                    "文档"
                },
                inserted.title
            ),
            before: None,
            after: Some(serde_json::json!({
                "title": inserted.title,
                "kind": inserted.kind,
                "parent_id": inserted.parent_id,
            })),
        },
    )
    .await;

    Ok(Json(DocumentDetail {
        content: inserted.content,
        brief,
    }))
}

pub async fn get_document(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<DocumentDetail>> {
    let row = document::Entity::find_by_id(id)
        .filter(document::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("文档"))?;
    ensure_member(&state.db, row.project_id, &user).await?;

    let brief = to_brief(&row);
    Ok(Json(DocumentDetail {
        content: row.content,
        brief,
    }))
}

pub async fn update_document(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateDocumentPayload>,
) -> ApiResult<Json<DocumentDetail>> {
    let row = document::Entity::find_by_id(id)
        .filter(document::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("文档"))?;
    ensure_role_in(&state.db, row.project_id, &user, EDITOR_ROLES).await?;

    let project_id = row.project_id;
    let kind = row.kind.clone();
    let old_content = row.content.clone();
    let old_version = row.version;
    let mut am: document::ActiveModel = row.into();

    if let Some(title) = payload.title {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
        am.title = Set(title);
    }
    if let Some(parent_opt) = payload.parent_id {
        if let Some(pid) = parent_opt {
            // 不允许把自己挂到自己或子代下（简化：只检查不能等于自身）
            if pid == id {
                return Err(ApiError::BadRequest("不能把文档挂到自己之下".into()));
            }
            let p = document::Entity::find_by_id(pid)
                .filter(document::Column::DeletedAt.is_null())
                .one(&state.db)
                .await?
                .ok_or(ApiError::NotFound("父目录"))?;
            if p.project_id != project_id {
                return Err(ApiError::BadRequest("父目录不属于本项目".into()));
            }
            if p.kind != KIND_FOLDER {
                return Err(ApiError::BadRequest("父级必须是目录".into()));
            }
        }
        am.parent_id = Set(parent_opt);
    }
    if let Some(sort_order) = payload.sort_order {
        am.sort_order = Set(sort_order);
    }

    let now = time::now();
    let save_revision = payload.save_revision.unwrap_or(false);
    if let Some(new_content) = payload.content.as_ref() {
        if kind == KIND_FOLDER {
            return Err(ApiError::BadRequest("目录没有内容".into()));
        }
        am.content = Set(Some(new_content.clone()));
        if save_revision && Some(new_content) != old_content.as_ref() {
            am.version = Set(old_version + 1);
        }
    }
    am.updated_at = Set(now);

    let txn = state.db.begin().await?;
    let updated = am.update(&txn).await?;

    if save_revision && updated.version != old_version {
        let rev = document_revision::ActiveModel {
            document_id: Set(updated.id),
            version: Set(updated.version),
            content: Set(updated.content.clone().unwrap_or_default()),
            author_id: Set(user.id),
            note: Set(payload.revision_note),
            created_at: Set(now),
            ..Default::default()
        };
        rev.insert(&txn).await?;
    }
    txn.commit().await?;

    let version_bumped = updated.version != old_version;
    let summary = if version_bumped {
        format!("把文档「{}」存到 v{}", updated.title, updated.version)
    } else {
        format!("更新了文档「{}」", updated.title)
    };
    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_DOCUMENT_UPDATE,
            target_type: audit::TARGET_DOCUMENT,
            target_id: updated.id,
            project_id: Some(project_id),
            summary,
            before: Some(serde_json::json!({ "version": old_version })),
            after: Some(serde_json::json!({
                "version": updated.version,
                "title": updated.title,
            })),
        },
    )
    .await;

    let brief = to_brief(&updated);
    Ok(Json(DocumentDetail {
        content: updated.content,
        brief,
    }))
}

pub async fn delete_document(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = document::Entity::find_by_id(id)
        .filter(document::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("文档"))?;
    ensure_role_in(&state.db, row.project_id, &user, MANAGER_ROLES).await?;

    // 文件夹要求空再删，避免误删整树
    if row.kind == KIND_FOLDER {
        let child_count = document::Entity::find()
            .filter(document::Column::ParentId.eq(id))
            .filter(document::Column::DeletedAt.is_null())
            .count(&state.db)
            .await?;
        if child_count > 0 {
            return Err(ApiError::BadRequest("目录非空，请先移除子项".into()));
        }
    }

    let doc_title = row.title.clone();
    let doc_kind = row.kind.clone();
    let doc_project_id = row.project_id;
    let mut am: document::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_DOCUMENT_DELETE,
            target_type: audit::TARGET_DOCUMENT,
            target_id: id,
            project_id: Some(doc_project_id),
            summary: format!(
                "删除了{}「{}」",
                if doc_kind == "folder" {
                    "目录"
                } else {
                    "文档"
                },
                doc_title
            ),
            before: Some(serde_json::json!({ "title": doc_title, "kind": doc_kind })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn list_revisions(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<RevisionView>>> {
    let doc = document::Entity::find_by_id(id)
        .filter(document::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("文档"))?;
    ensure_member(&state.db, doc.project_id, &user).await?;

    let rows = document_revision::Entity::find()
        .filter(document_revision::Column::DocumentId.eq(id))
        .order_by_desc(document_revision::Column::Version)
        .all(&state.db)
        .await?;
    let result = rows
        .into_iter()
        .map(|r| RevisionView {
            id: r.id,
            document_id: r.document_id,
            version: r.version,
            author_id: r.author_id,
            note: r.note,
            created_at: r.created_at.to_rfc3339(),
        })
        .collect();
    Ok(Json(result))
}

pub async fn get_revision(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(rev_id): Path<i64>,
) -> ApiResult<Json<RevisionDetail>> {
    let row = document_revision::Entity::find_by_id(rev_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("版本"))?;
    let doc = document::Entity::find_by_id(row.document_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("文档"))?;
    ensure_member(&state.db, doc.project_id, &user).await?;

    Ok(Json(RevisionDetail {
        view: RevisionView {
            id: row.id,
            document_id: row.document_id,
            version: row.version,
            author_id: row.author_id,
            note: row.note,
            created_at: row.created_at.to_rfc3339(),
        },
        content: row.content,
    }))
}
