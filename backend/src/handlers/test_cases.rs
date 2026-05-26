use axum::{
    extract::{Path, Query, State},
    Json,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        project,
        project_member::{ROLE_OWNER, ROLE_PM, ROLE_QA},
        requirement::is_valid_priority,
        test_case::{self, is_valid_status, STATUS_ACTIVE, STATUS_ARCHIVED},
        test_case_story_link,
        work_item::{self, TYPE_STORY},
    },
    error::{ApiError, ApiResult},
    services::audit::{self, AuditEntry},
    state::AppState,
    utils::time,
};

// ============ DTO ============

#[derive(Debug, Deserialize)]
pub struct CreateTestCasePayload {
    pub title: String,
    pub priority: Option<String>,
    pub module: Option<String>,
    pub preconditions: Option<String>,
    pub steps: Option<JsonValue>,
    pub postconditions: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTestCasePayload {
    pub title: Option<String>,
    pub priority: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_field")]
    pub module: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_optional_field")]
    pub preconditions: Option<Option<String>>,
    pub steps: Option<JsonValue>,
    #[serde(default, deserialize_with = "deserialize_optional_field")]
    pub postconditions: Option<Option<String>>,
}

/// 把 `null` ↔ `Some(None)`、缺省 ↔ `None`、`"x"` ↔ `Some(Some("x"))` 区分开。
fn deserialize_optional_field<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

#[derive(Debug, Deserialize)]
pub struct ListTestCasesQuery {
    pub status: Option<String>,
    pub priority: Option<String>,
    pub module: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TestCaseView {
    pub id: i64,
    pub project_id: i64,
    pub key: String,
    pub title: String,
    pub priority: String,
    pub module: Option<String>,
    pub preconditions: Option<String>,
    pub steps: JsonValue,
    pub postconditions: Option<String>,
    pub status: String,
    pub author_id: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl From<test_case::Model> for TestCaseView {
    fn from(m: test_case::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            key: m.key,
            title: m.title,
            priority: m.priority,
            module: m.module,
            preconditions: m.preconditions,
            steps: m.steps,
            postconditions: m.postconditions,
            status: m.status,
            author_id: m.author_id,
            created_at: m.created_at.to_rfc3339(),
            updated_at: m.updated_at.to_rfc3339(),
        }
    }
}

// ============ Helpers ============

/// 校验 steps 必须是数组，每个元素都得是个对象，且同时含有 `action` 与 `expected` 两个键。
fn validate_steps(steps: &JsonValue) -> ApiResult<()> {
    let arr = steps
        .as_array()
        .ok_or_else(|| ApiError::BadRequest("steps 必须是数组".into()))?;
    for (i, item) in arr.iter().enumerate() {
        let obj = item.as_object().ok_or_else(|| {
            ApiError::BadRequest(format!("steps[{}] 必须形如 {{action, expected}}", i))
        })?;
        if !obj.contains_key("action") || !obj.contains_key("expected") {
            return Err(ApiError::BadRequest(format!(
                "steps[{}] 必须形如 {{action, expected}}",
                i
            )));
        }
    }
    Ok(())
}

// ============ Handlers ============

pub async fn list_test_cases(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Query(query): Query<ListTestCasesQuery>,
) -> ApiResult<Json<Vec<TestCaseView>>> {
    project::Entity::find_by_id(project_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    ensure_member(&state.db, project_id, &user).await?;

    let mut find = test_case::Entity::find()
        .filter(test_case::Column::ProjectId.eq(project_id))
        .filter(test_case::Column::DeletedAt.is_null());

    if let Some(s) = query.status {
        if !is_valid_status(&s) {
            return Err(ApiError::BadRequest("非法的状态".into()));
        }
        find = find.filter(test_case::Column::Status.eq(s));
    }
    if let Some(p) = query.priority {
        if !is_valid_priority(&p) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
        find = find.filter(test_case::Column::Priority.eq(p));
    }
    if let Some(m) = query.module.as_ref().filter(|s| !s.trim().is_empty()) {
        find = find.filter(test_case::Column::Module.eq(m.trim()));
    }
    if let Some(q) = query.q.as_ref().filter(|s| !s.trim().is_empty()) {
        let like = format!("%{}%", q.trim());
        find = find.filter(
            test_case::Column::Title
                .like(&like)
                .or(test_case::Column::Preconditions.like(&like))
                .or(test_case::Column::Postconditions.like(&like)),
        );
    }

    let rows = find
        .order_by_desc(test_case::Column::UpdatedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(TestCaseView::from).collect()))
}

pub async fn create_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(project_id): Path<i64>,
    Json(payload): Json<CreateTestCasePayload>,
) -> ApiResult<Json<TestCaseView>> {
    ensure_role_in(
        &state.db,
        project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA],
    )
    .await?;

    if payload.title.trim().is_empty() {
        return Err(ApiError::BadRequest("标题不能为空".into()));
    }

    let priority = payload.priority.unwrap_or_else(|| "p2".to_string());
    if !is_valid_priority(&priority) {
        return Err(ApiError::BadRequest("非法的优先级".into()));
    }

    let steps = payload
        .steps
        .unwrap_or_else(|| JsonValue::Array(Vec::new()));
    validate_steps(&steps)?;

    let now = time::now();
    let txn = state.db.begin().await?;

    let proj = project::Entity::find_by_id(project_id)
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;

    let seq = proj.next_test_case_seq;
    let key = format!("{}-TC-{}", proj.key, seq);
    let proj_id = proj.id;
    let org_id = proj.org_id;

    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_test_case_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let am = test_case::ActiveModel {
        org_id: Set(org_id),
        project_id: Set(proj_id),
        key: Set(key),
        title: Set(payload.title),
        priority: Set(priority),
        module: Set(payload.module),
        preconditions: Set(payload.preconditions),
        steps: Set(steps),
        postconditions: Set(payload.postconditions),
        status: Set(STATUS_ACTIVE.to_string()),
        author_id: Set(user.id),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let inserted = am.insert(&txn).await?;
    txn.commit().await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_CREATE,
            target_type: audit::TARGET_TEST_CASE,
            target_id: inserted.id,
            project_id: Some(inserted.project_id),
            summary: format!("创建了 {}：{}", inserted.key, inserted.title),
            before: None,
            after: Some(serde_json::json!({
                "title": inserted.title,
                "priority": inserted.priority,
                "status": inserted.status,
            })),
        },
    )
    .await;

    Ok(Json(TestCaseView::from(inserted)))
}

pub async fn get_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<TestCaseView>> {
    let row = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_member(&state.db, row.project_id, &user).await?;
    Ok(Json(TestCaseView::from(row)))
}

pub async fn update_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateTestCasePayload>,
) -> ApiResult<Json<TestCaseView>> {
    let row = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_role_in(
        &state.db,
        row.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA],
    )
    .await?;

    if let Some(title) = payload.title.as_ref() {
        if title.trim().is_empty() {
            return Err(ApiError::BadRequest("标题不能为空".into()));
        }
    }
    if let Some(priority) = payload.priority.as_ref() {
        if !is_valid_priority(priority) {
            return Err(ApiError::BadRequest("非法的优先级".into()));
        }
    }
    if let Some(steps) = payload.steps.as_ref() {
        validate_steps(steps)?;
    }

    let tc_key = row.key.clone();
    let project_id_snap = row.project_id;

    let mut am: test_case::ActiveModel = row.into();
    if let Some(title) = payload.title {
        am.title = Set(title);
    }
    if let Some(priority) = payload.priority {
        am.priority = Set(priority);
    }
    if let Some(module) = payload.module {
        am.module = Set(module);
    }
    if let Some(preconditions) = payload.preconditions {
        am.preconditions = Set(preconditions);
    }
    if let Some(steps) = payload.steps {
        am.steps = Set(steps);
    }
    if let Some(postconditions) = payload.postconditions {
        am.postconditions = Set(postconditions);
    }
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_UPDATE,
            target_type: audit::TARGET_TEST_CASE,
            target_id: updated.id,
            project_id: Some(project_id_snap),
            summary: format!("更新了 {}：{}", tc_key, updated.title),
            before: None,
            after: Some(serde_json::json!({
                "title": updated.title,
                "priority": updated.priority,
                "status": updated.status,
            })),
        },
    )
    .await;

    Ok(Json(TestCaseView::from(updated)))
}

pub async fn delete_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let row = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;

    let tc_key = row.key.clone();
    let tc_title = row.title.clone();
    let tc_project_id = row.project_id;

    let mut am: test_case::ActiveModel = row.into();
    let now = time::now();
    am.deleted_at = Set(Some(now));
    am.updated_at = Set(now);
    am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_DELETE,
            target_type: audit::TARGET_TEST_CASE,
            target_id: id,
            project_id: Some(tc_project_id),
            summary: format!("删除了 {}：{}", tc_key, tc_title),
            before: Some(serde_json::json!({ "key": tc_key, "title": tc_title })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn flip_status(
    state: &AppState,
    user: &CurrentUser,
    id: i64,
    from_status: &str,
    to_status: &str,
    action: &str,
) -> ApiResult<TestCaseView> {
    let row = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;

    ensure_role_in(
        &state.db,
        row.project_id,
        user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA],
    )
    .await?;

    if row.status != from_status {
        return Err(ApiError::Conflict("当前状态不允许此操作"));
    }

    let tc_key = row.key.clone();
    let tc_title = row.title.clone();
    let project_id_snap = row.project_id;
    let old_status = row.status.clone();

    let mut am: test_case::ActiveModel = row.into();
    am.status = Set(to_status.to_string());
    am.updated_at = Set(time::now());
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action,
            target_type: audit::TARGET_TEST_CASE,
            target_id: updated.id,
            project_id: Some(project_id_snap),
            summary: format!(
                "把测试用例 {}（{}）从「{}」推到「{}」",
                tc_key, tc_title, old_status, to_status
            ),
            before: Some(serde_json::json!({ "status": old_status })),
            after: Some(serde_json::json!({ "status": to_status })),
        },
    )
    .await;

    Ok(TestCaseView::from(updated))
}

pub async fn archive_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<TestCaseView>> {
    let view = flip_status(
        &state,
        &user,
        id,
        STATUS_ACTIVE,
        STATUS_ARCHIVED,
        audit::ACTION_TEST_CASE_ARCHIVE,
    )
    .await?;
    Ok(Json(view))
}

pub async fn reactivate_test_case(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<TestCaseView>> {
    let view = flip_status(
        &state,
        &user,
        id,
        STATUS_ARCHIVED,
        STATUS_ACTIVE,
        audit::ACTION_TEST_CASE_REACTIVATE,
    )
    .await?;
    Ok(Json(view))
}

// ============ Link Handlers (test_case ↔ Story 多对多) ============

#[derive(Debug, Deserialize)]
pub struct AddTcLinkPayload {
    pub work_item_id: i64,
}

#[derive(Debug, Serialize)]
pub struct LinkedStoryView {
    pub work_item_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
    pub assignee_id: Option<i64>,
    pub linked_by: i64,
    pub linked_at: String,
}

#[derive(Debug, Serialize)]
pub struct LinkedTestCaseView {
    pub test_case_id: i64,
    pub key: String,
    pub title: String,
    pub status: String,
}

/// GET /api/test-cases/:id/links
pub async fn list_test_case_links(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedStoryView>>> {
    let tc = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_member(&state.db, tc.project_id, &user).await?;

    let links = test_case_story_link::Entity::find()
        .filter(test_case_story_link::Column::TestCaseId.eq(id))
        .order_by_asc(test_case_story_link::Column::CreatedAt)
        .all(&state.db)
        .await?;

    // 批量拉 work_items，避免 N+1
    let wi_ids: Vec<i64> = links.iter().map(|l| l.work_item_id).collect();
    let wis: Vec<work_item::Model> = if wi_ids.is_empty() {
        Vec::new()
    } else {
        work_item::Entity::find()
            .filter(work_item::Column::Id.is_in(wi_ids))
            .filter(work_item::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
    };
    let wi_map: HashMap<i64, work_item::Model> =
        wis.into_iter().map(|w| (w.id, w)).collect();

    let views: Vec<LinkedStoryView> = links
        .into_iter()
        .filter_map(|link| {
            wi_map.get(&link.work_item_id).map(|wi| LinkedStoryView {
                work_item_id: wi.id,
                key: wi.key.clone(),
                title: wi.title.clone(),
                status: wi.status.clone(),
                assignee_id: wi.assignee_id,
                linked_by: link.linked_by,
                linked_at: link.created_at.to_rfc3339(),
            })
        })
        .collect();

    Ok(Json(views))
}

/// POST /api/test-cases/:id/links
pub async fn add_test_case_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(payload): Json<AddTcLinkPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let tc = test_case::Entity::find_by_id(id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;

    ensure_role_in(
        &state.db,
        tc.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA],
    )
    .await?;

    let wi = work_item::Entity::find_by_id(payload.work_item_id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;

    if wi.project_id != tc.project_id {
        return Err(ApiError::BadRequest(
            "工作项与测试用例不在同一项目".into(),
        ));
    }
    if wi.r#type != TYPE_STORY {
        return Err(ApiError::BadRequest(
            "只能关联 Story 类型的工作项".into(),
        ));
    }

    // 直接 insert，依赖复合主键的 UNIQUE 约束抵御并发
    // 命中重复时再查一次：若已存在则视为并发对手已写入，幂等返回 200
    let now = time::now();
    let am = test_case_story_link::ActiveModel {
        test_case_id: Set(tc.id),
        work_item_id: Set(wi.id),
        org_id: Set(tc.org_id),
        linked_by: Set(user.id),
        created_at: Set(now),
    };

    match am.insert(&state.db).await {
        Ok(_) => {
            // 真正首次插入，才记录审计
            audit::log(
                &state.db,
                AuditEntry {
                    org_id: user.org_id,
                    actor_id: user.id,
                    action: audit::ACTION_TEST_CASE_LINK,
                    target_type: audit::TARGET_TEST_CASE,
                    target_id: tc.id,
                    project_id: Some(tc.project_id),
                    summary: format!("关联了 Story {} 到测试用例 {}", wi.key, tc.key),
                    before: None,
                    after: Some(serde_json::json!({
                        "work_item_id": wi.id,
                        "work_item_key": wi.key,
                    })),
                },
            )
            .await;
        }
        Err(err) => {
            // 重查复合主键，若已存在 → 并发胜出者已写入，幂等吞下
            let exists = test_case_story_link::Entity::find_by_id((tc.id, wi.id))
                .one(&state.db)
                .await?;
            if exists.is_none() {
                // 真正的插入错误，向上传递
                return Err(ApiError::Internal(anyhow::anyhow!(err)));
            }
            // 已存在：不再 audit，避免并发重试制造重复审计
        }
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// DELETE /api/test-cases/:tc_id/links/:wi_id
pub async fn remove_test_case_link(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((tc_id, wi_id)): Path<(i64, i64)>,
) -> ApiResult<Json<serde_json::Value>> {
    let tc = test_case::Entity::find_by_id(tc_id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;

    ensure_role_in(
        &state.db,
        tc.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA],
    )
    .await?;

    // 幂等：找不到也返回 OK
    test_case_story_link::Entity::delete_by_id((tc_id, wi_id))
        .exec(&state.db)
        .await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: user.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_CASE_UNLINK,
            target_type: audit::TARGET_TEST_CASE,
            target_id: tc_id,
            project_id: Some(tc.project_id),
            summary: format!("解除了测试用例 {} 与 Story #{} 的关联", tc.key, wi_id),
            before: Some(serde_json::json!({ "work_item_id": wi_id })),
            after: None,
        },
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// GET /api/work-items/:id/test-cases
pub async fn list_work_item_test_cases(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<LinkedTestCaseView>>> {
    let wi = work_item::Entity::find_by_id(id)
        .filter(work_item::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("工作项"))?;
    ensure_member(&state.db, wi.project_id, &user).await?;

    let links = test_case_story_link::Entity::find()
        .filter(test_case_story_link::Column::WorkItemId.eq(id))
        .order_by_asc(test_case_story_link::Column::CreatedAt)
        .all(&state.db)
        .await?;

    // 批量拉 test_cases，避免 N+1
    let tc_ids: Vec<i64> = links.iter().map(|l| l.test_case_id).collect();
    let tcs: Vec<test_case::Model> = if tc_ids.is_empty() {
        Vec::new()
    } else {
        test_case::Entity::find()
            .filter(test_case::Column::Id.is_in(tc_ids))
            .filter(test_case::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?
    };
    let tc_map: HashMap<i64, test_case::Model> =
        tcs.into_iter().map(|t| (t.id, t)).collect();

    let views: Vec<LinkedTestCaseView> = links
        .into_iter()
        .filter_map(|link| {
            tc_map.get(&link.test_case_id).map(|t| LinkedTestCaseView {
                test_case_id: t.id,
                key: t.key.clone(),
                title: t.title.clone(),
                status: t.status.clone(),
            })
        })
        .collect();

    Ok(Json(views))
}
