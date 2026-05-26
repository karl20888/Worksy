use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::Duration;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use crate::{
    auth::{
        middleware::CurrentUser,
        project_role::{ensure_member, ensure_role_in},
    },
    entity::{
        notification,
        project,
        project_member::{ROLE_DEV, ROLE_OWNER, ROLE_PM, ROLE_QA},
        test_case,
        test_run::{self, is_valid_result, RESULT_FAIL},
        work_item::{self as wi, BUG_STATUS_OPEN, TYPE_BUG},
    },
    error::{ApiError, ApiResult},
    services::{
        audit::{self, AuditEntry},
        notify::lookup_email,
    },
    state::AppState,
    utils::time,
};

#[derive(Debug, Deserialize)]
pub struct CreateTestRunPayload {
    pub result: String,
    pub note: Option<String>,
    pub iteration_id: Option<i64>,
    pub duration_ms: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTestRunPayload {
    pub result: Option<String>,
    pub note: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
pub struct ListTestRunsQuery {
    pub iteration_id: Option<i64>,
    pub result: Option<String>,
    pub runner: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct TestRunView {
    pub id: i64,
    pub project_id: i64,
    pub test_case_id: i64,
    pub iteration_id: Option<i64>,
    pub result: String,
    pub runner_id: i64,
    pub executed_at: String,
    pub duration_ms: Option<i32>,
    pub note: Option<String>,
    pub bug_id: Option<i64>,
    pub created_at: String,
}

impl From<test_run::Model> for TestRunView {
    fn from(m: test_run::Model) -> Self {
        Self {
            id: m.id,
            project_id: m.project_id,
            test_case_id: m.test_case_id,
            iteration_id: m.iteration_id,
            result: m.result,
            runner_id: m.runner_id,
            executed_at: m.executed_at.to_rfc3339(),
            duration_ms: m.duration_ms,
            note: m.note,
            bug_id: m.bug_id,
            created_at: m.created_at.to_rfc3339(),
        }
    }
}

pub async fn create_test_run(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateTestRunPayload>,
) -> ApiResult<Json<TestRunView>> {
    if !is_valid_result(&payload.result) {
        return Err(ApiError::BadRequest("非法的 result".into()));
    }
    let tc = test_case::Entity::find_by_id(tc_id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_role_in(
        &state.db,
        tc.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV],
    )
    .await?;

    let now = time::now();
    let am = test_run::ActiveModel {
        org_id: Set(tc.org_id),
        project_id: Set(tc.project_id),
        test_case_id: Set(tc_id),
        iteration_id: Set(payload.iteration_id),
        result: Set(payload.result.clone()),
        runner_id: Set(user.id),
        executed_at: Set(now),
        duration_ms: Set(payload.duration_ms),
        note: Set(payload.note),
        bug_id: Set(None),
        created_at: Set(now),
        ..Default::default()
    };
    let inserted = am.insert(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: tc.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_RUN_CREATE,
            target_type: audit::TARGET_TEST_RUN,
            target_id: inserted.id,
            project_id: Some(tc.project_id),
            summary: format!("在用例 {} 上执行了一次 {}", tc.key, inserted.result),
            before: None,
            after: Some(json!({
                "result": inserted.result,
                "test_case_id": tc.id,
            })),
        },
    )
    .await;

    // fail 时通知用例作者（自己改自己不通知）
    if inserted.result == RESULT_FAIL && tc.author_id != user.id {
        let title_msg = format!("[{}] 测试失败", tc.key);
        let note_body = inserted.note.clone();
        let email = lookup_email(&state.db, tc.author_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                tc.author_id,
                notification::KIND_TEST_RUN_FAILED,
                &title_msg,
                note_body.as_deref(),
                json!({
                    "test_run_id": inserted.id,
                    "test_case_id": tc.id,
                    "project_id": tc.project_id,
                    "key": tc.key,
                }),
                email.as_deref(),
            )
            .await;
    }

    Ok(Json(inserted.into()))
}

pub async fn list_test_case_runs(
    State(state): State<AppState>,
    Path(tc_id): Path<i64>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TestRunView>>> {
    let tc = test_case::Entity::find_by_id(tc_id)
        .filter(test_case::Column::DeletedAt.is_null())
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_member(&state.db, tc.project_id, &user).await?;

    let rows = test_run::Entity::find()
        .filter(test_run::Column::TestCaseId.eq(tc_id))
        .order_by_desc(test_run::Column::ExecutedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn list_project_test_runs(
    State(state): State<AppState>,
    Path(project_id): Path<i64>,
    Query(q): Query<ListTestRunsQuery>,
    user: CurrentUser,
) -> ApiResult<Json<Vec<TestRunView>>> {
    ensure_member(&state.db, project_id, &user).await?;
    let mut sel = test_run::Entity::find().filter(test_run::Column::ProjectId.eq(project_id));
    if let Some(iter_id) = q.iteration_id {
        sel = sel.filter(test_run::Column::IterationId.eq(iter_id));
    }
    if let Some(r) = q.result.as_deref() {
        if is_valid_result(r) {
            sel = sel.filter(test_run::Column::Result.eq(r));
        }
    }
    if let Some(runner) = q.runner {
        sel = sel.filter(test_run::Column::RunnerId.eq(runner));
    }
    let rows = sel
        .order_by_desc(test_run::Column::ExecutedAt)
        .all(&state.db)
        .await?;
    Ok(Json(rows.into_iter().map(Into::into).collect()))
}

pub async fn update_test_run(
    State(state): State<AppState>,
    Path(run_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<UpdateTestRunPayload>,
) -> ApiResult<Json<TestRunView>> {
    let row = test_run::Entity::find_by_id(run_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("test_run"))?;

    // 5 分钟编辑窗口内本人可改；超时或非本人，需 OWNER/PM
    let now = time::now();
    let elapsed = now.signed_duration_since(row.created_at);
    if elapsed > Duration::minutes(5) {
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    } else if row.runner_id != user.id {
        ensure_role_in(&state.db, row.project_id, &user, &[ROLE_OWNER, ROLE_PM]).await?;
    } else {
        ensure_member(&state.db, row.project_id, &user).await?;
    }

    let before_snap = json!({
        "result": row.result,
        "note": row.note,
    });

    let mut am: test_run::ActiveModel = row.clone().into();
    if let Some(r) = payload.result {
        if !is_valid_result(&r) {
            return Err(ApiError::BadRequest("非法的 result".into()));
        }
        am.result = Set(r);
    }
    if let Some(n) = payload.note {
        am.note = Set(n);
    }
    let updated = am.update(&state.db).await?;

    audit::log(
        &state.db,
        AuditEntry {
            org_id: row.org_id,
            actor_id: user.id,
            action: audit::ACTION_TEST_RUN_UPDATE,
            target_type: audit::TARGET_TEST_RUN,
            target_id: updated.id,
            project_id: Some(updated.project_id),
            summary: format!("更新了 test_run #{}", updated.id),
            before: Some(before_snap),
            after: Some(json!({
                "result": updated.result,
                "note": updated.note,
            })),
        },
    )
    .await;

    Ok(Json(updated.into()))
}

#[derive(Debug, Deserialize)]
pub struct CreateBugFromRunPayload {
    pub title: Option<String>,
    pub severity: Option<String>,
    pub environment: Option<String>,
    pub affected_version: Option<String>,
}

/// 从一次 fail 的 test_run 一键创建 Bug，并把 bug_id 回写到 run 上。
/// 三处写入（project.next_work_item_seq +1 / 插入 bug / 回写 run.bug_id）放在同一事务内，原子提交。
pub async fn create_bug_from_run(
    State(state): State<AppState>,
    Path(run_id): Path<i64>,
    user: CurrentUser,
    Json(payload): Json<CreateBugFromRunPayload>,
) -> ApiResult<Json<JsonValue>> {
    let run = test_run::Entity::find_by_id(run_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("test_run"))?;
    if run.result != RESULT_FAIL {
        return Err(ApiError::BadRequest("只能从 fail 的 run 创建 Bug".into()));
    }
    if run.bug_id.is_some() {
        return Err(ApiError::Conflict("该 run 已经创建过 Bug"));
    }
    let tc = test_case::Entity::find_by_id(run.test_case_id)
        .one(&state.db)
        .await?
        .filter(|r| r.deleted_at.is_none())
        .ok_or(ApiError::NotFound("测试用例"))?;
    ensure_role_in(
        &state.db,
        tc.project_id,
        &user,
        &[ROLE_OWNER, ROLE_PM, ROLE_QA, ROLE_DEV],
    )
    .await?;

    // 三个写入放进同一事务：project seq +1、bug 插入、run.bug_id 回写。
    let txn = state.db.begin().await?;

    let proj = project::Entity::find_by_id(tc.project_id)
        .one(&txn)
        .await?
        .ok_or(ApiError::NotFound("项目"))?;
    let seq = proj.next_work_item_seq;
    let proj_org_id = proj.org_id;
    let proj_key = proj.key.clone();
    let proj_id = proj.id;

    let now = time::now();
    let mut proj_am: project::ActiveModel = proj.into();
    proj_am.next_work_item_seq = Set(seq + 1);
    proj_am.updated_at = Set(now);
    proj_am.update(&txn).await?;

    let title = payload
        .title
        .clone()
        .unwrap_or_else(|| format!("[{}] 测试失败", tc.key));
    let key = format!("{}-{}", proj_key, seq);

    let mut extras = serde_json::Map::new();
    if let Some(s) = &payload.severity {
        extras.insert("severity".into(), JsonValue::String(s.clone()));
    }
    if let Some(e) = &payload.environment {
        extras.insert("environment".into(), JsonValue::String(e.clone()));
    }
    if let Some(v) = &payload.affected_version {
        extras.insert("affected_version".into(), JsonValue::String(v.clone()));
    }
    extras.insert("from_test_run".into(), json!(run_id));
    extras.insert("from_test_case".into(), json!(tc.id));

    let bug_am = wi::ActiveModel {
        project_id: Set(proj_id),
        iteration_id: Set(None),
        parent_id: Set(None),
        key: Set(key.clone()),
        r#type: Set(TYPE_BUG.to_string()),
        title: Set(title.clone()),
        description: Set(run.note.clone()),
        status: Set(wi::STATUS_BACKLOG.to_string()),
        priority: Set("p2".to_string()),
        assignee_id: Set(None),
        reporter_id: Set(user.id),
        estimate_hours: Set(None),
        start_date: Set(None),
        due_date: Set(None),
        story_point: Set(None),
        acceptance_criteria: Set(None),
        dod_checklist: Set(None),
        extras: Set(JsonValue::Object(extras)),
        bug_status: Set(Some(BUG_STATUS_OPEN.to_string())),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let bug = bug_am.insert(&txn).await?;

    let mut run_am: test_run::ActiveModel = run.clone().into();
    run_am.bug_id = Set(Some(bug.id));
    run_am.update(&txn).await?;

    txn.commit().await?;

    // Audit（事务外，fire-and-forget）
    audit::log(
        &state.db,
        AuditEntry {
            org_id: proj_org_id,
            actor_id: user.id,
            action: "bug.create_from_run",
            target_type: audit::TARGET_WORK_ITEM,
            target_id: bug.id,
            project_id: Some(tc.project_id),
            summary: format!("从 test_run #{} 创建 Bug {}：{}", run_id, key, title),
            before: None,
            after: Some(json!({
                "run_id": run_id,
                "test_case_id": tc.id,
            })),
        },
    )
    .await;

    Ok(Json(json!({
        "bug_id": bug.id,
        "bug_key": key,
        "run_id": run_id,
    })))
}
