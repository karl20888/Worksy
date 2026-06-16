use axum::{
    extract::{Multipart, Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
    QueryOrder, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        attachment,
        document::{self, is_valid_kind, KIND_DOC, KIND_FILE, KIND_FOLDER},
        document_revision, project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_PO, ROLE_QA},
    },
    error::{ApiError, ApiResult},
    handlers::attachments::{purge_attachment, store_multipart_file},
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
pub struct UploadDocQuery {
    /// 上传到哪个目录下；不传则落根。必须是同项目的 folder。
    pub parent_id: Option<i64>,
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
    // ===== 资料库文件节点元信息（kind="file" 才有，doc/folder 为 None）=====
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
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
        attachment_id: m.attachment_id,
        // mime / size 需联表 attachments 才知道，由各 handler 按需富化
        mime: None,
        size_bytes: None,
    }
}

/// 给 file 节点的 brief 批量填上其附件的 mime / size（一条 IN 查询，杜绝 N+1）。
async fn enrich_file_meta(state: &AppState, briefs: &mut [DocumentBrief]) -> ApiResult<()> {
    let att_ids: Vec<i64> = briefs.iter().filter_map(|b| b.attachment_id).collect();
    if att_ids.is_empty() {
        return Ok(());
    }
    let atts = attachment::Entity::find()
        .filter(attachment::Column::Id.is_in(att_ids))
        .all(&state.db)
        .await?;
    let map: HashMap<i64, &attachment::Model> = atts.iter().map(|a| (a.id, a)).collect();
    for b in briefs.iter_mut() {
        if let Some(aid) = b.attachment_id {
            if let Some(a) = map.get(&aid) {
                b.mime = Some(a.mime.clone());
                b.size_bytes = Some(a.size_bytes);
            }
        }
    }
    Ok(())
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
    let mut briefs: Vec<DocumentBrief> = rows.iter().map(to_brief).collect();
    enrich_file_meta(&state, &mut briefs).await?;
    Ok(Json(briefs))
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

    // 统一 @ 引用：新建文档若带正文，同步其中的 worksy: token
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        inserted.project_id,
        crate::entity::entity_reference::SOURCE_DOCUMENT,
        inserted.id,
        &format!("文档「{}」", inserted.title),
        inserted.content.as_deref().unwrap_or(""),
    )
    .await;

    Ok(Json(DocumentDetail {
        content: inserted.content,
        brief,
    }))
}

/// 上传一个文件作为资料库节点（kind="file"）。
/// 物理文件落 attachments，documents 行通过 attachment_id 与之 1:1 关联。
pub async fn upload_document_file(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Query(q): Query<UploadDocQuery>,
    multipart: Multipart,
) -> ApiResult<Json<DocumentBrief>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_role_in(&state.db, project_id, &user, EDITOR_ROLES).await?;

    // 父目录校验（同项目 + 必须是 folder）—— 先校验再读 body，超大文件能快速拒绝
    if let Some(parent_id) = q.parent_id {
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

    let stored = store_multipart_file(&state, multipart).await?;
    let storage_path = stored.storage_path.clone();
    let now = time::now();
    let parent_id = q.parent_id;

    // 事务：先插 file 文档拿 id → 插 attachment(target_id=doc.id) → 回填 doc.attachment_id
    let txn_result: ApiResult<document::Model> = async {
        let txn = state.db.begin().await?;
        let doc = document::ActiveModel {
            project_id: Set(project_id),
            parent_id: Set(parent_id),
            title: Set(stored.filename.clone()),
            kind: Set(KIND_FILE.to_string()),
            content: Set(None),
            attachment_id: Set(None),
            version: Set(1),
            author_id: Set(user.id),
            sort_order: Set(0),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        }
        .insert(&txn)
        .await?;

        let att = attachment::ActiveModel {
            project_id: Set(project_id),
            target_type: Set(attachment::TARGET_DOCUMENT.to_string()),
            target_id: Set(doc.id),
            filename: Set(stored.filename.clone()),
            mime: Set(stored.mime.clone()),
            size_bytes: Set(stored.size_bytes),
            storage_path: Set(stored.storage_path.clone()),
            uploader_id: Set(user.id),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&txn)
        .await?;

        let mut doc_am: document::ActiveModel = doc.into();
        doc_am.attachment_id = Set(Some(att.id));
        let doc = doc_am.update(&txn).await?;

        txn.commit().await?;
        Ok(doc)
    }
    .await;

    let doc = match txn_result {
        Ok(d) => d,
        Err(e) => {
            // 入库失败：清理已落盘的孤儿文件
            let abs = PathBuf::from(&state.config.upload_dir).join(&storage_path);
            let _ = tokio::fs::remove_file(&abs).await;
            return Err(e);
        }
    };

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_DOCUMENT_CREATE,
            target_type: audit::TARGET_DOCUMENT,
            target_id: doc.id,
            project_id: Some(project_id),
            summary: format!(
                "上传文件「{}」（{} 字节）到资料库",
                stored.filename, stored.size_bytes
            ),
            before: None,
            after: Some(serde_json::json!({
                "title": doc.title,
                "kind": doc.kind,
                "mime": stored.mime,
                "size_bytes": stored.size_bytes,
                "parent_id": doc.parent_id,
            })),
        },
    )
    .await;

    let mut brief = to_brief(&doc);
    brief.mime = Some(stored.mime);
    brief.size_bytes = Some(stored.size_bytes);
    Ok(Json(brief))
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

    let mut brief = to_brief(&row);
    if brief.attachment_id.is_some() {
        enrich_file_meta(&state, std::slice::from_mut(&mut brief)).await?;
    }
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
        if kind == KIND_FOLDER || kind == KIND_FILE {
            return Err(ApiError::BadRequest("目录 / 文件没有可编辑的正文".into()));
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

    // 统一 @ 引用：文档正文里的 worksy: token 同步入库并通知
    crate::services::reference::sync_and_notify(
        &state,
        &user,
        project_id,
        crate::entity::entity_reference::SOURCE_DOCUMENT,
        updated.id,
        &format!("文档「{}」", updated.title),
        updated.content.as_deref().unwrap_or(""),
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
    let doc_attachment_id = row.attachment_id;
    let mut am: document::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    // 文件节点连带清理其唯一附件（attachments 无软删，硬删行 + 物理文件）
    if doc_kind == KIND_FILE {
        if let Some(aid) = doc_attachment_id {
            purge_attachment(&state, aid).await;
        }
    }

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
