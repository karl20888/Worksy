use sea_orm::{ActiveModelTrait, ActiveValue::Set, DatabaseConnection};
use serde_json::Value as JsonValue;

use crate::{entity::audit_log, utils::time};

/// 一条 audit 日志。
pub struct AuditEntry<'a> {
    pub org_id: i64,
    pub actor_id: i64,
    pub action: &'a str,
    pub target_type: &'a str,
    pub target_id: i64,
    pub project_id: Option<i64>,
    pub summary: String,
    pub before: Option<JsonValue>,
    pub after: Option<JsonValue>,
}

/// Fire-and-forget 写一条 audit。失败只打 warn 日志，不影响业务路径。
pub async fn log(db: &DatabaseConnection, entry: AuditEntry<'_>) {
    let now = time::now();
    let am = audit_log::ActiveModel {
        org_id: Set(entry.org_id),
        actor_id: Set(entry.actor_id),
        action: Set(entry.action.to_string()),
        target_type: Set(entry.target_type.to_string()),
        target_id: Set(entry.target_id),
        project_id: Set(entry.project_id),
        summary: Set(entry.summary),
        before: Set(entry.before),
        after: Set(entry.after),
        created_at: Set(now),
        ..Default::default()
    };
    if let Err(e) = am.insert(db).await {
        tracing::warn!("audit log failed: {e}");
    }
}

// ============ action 常量 ============

pub const ACTION_PROJECT_CREATE: &str = "project.create";
pub const ACTION_PROJECT_UPDATE: &str = "project.update";
pub const ACTION_PROJECT_ARCHIVE: &str = "project.archive";

pub const ACTION_MEMBER_ADD: &str = "member.add";
pub const ACTION_MEMBER_ROLE_CHANGE: &str = "member.role_change";
pub const ACTION_MEMBER_REMOVE: &str = "member.remove";

pub const ACTION_ITERATION_CREATE: &str = "iteration.create";
pub const ACTION_ITERATION_UPDATE: &str = "iteration.update";
pub const ACTION_ITERATION_DELETE: &str = "iteration.delete";

pub const ACTION_WORK_ITEM_CREATE: &str = "work_item.create";
pub const ACTION_WORK_ITEM_UPDATE: &str = "work_item.update";
pub const ACTION_WORK_ITEM_STATUS_CHANGE: &str = "work_item.status_change";
pub const ACTION_WORK_ITEM_DELETE: &str = "work_item.delete";

pub const ACTION_REQUIREMENT_CREATE: &str = "requirement.create";
pub const ACTION_REQUIREMENT_UPDATE: &str = "requirement.update";
pub const ACTION_REQUIREMENT_DELETE: &str = "requirement.delete";
pub const ACTION_REQUIREMENT_TRANSITION: &str = "requirement.transition";
pub const ACTION_REQUIREMENT_LINK: &str = "requirement.link";
pub const ACTION_REQUIREMENT_UNLINK: &str = "requirement.unlink";

pub const ACTION_TEST_CASE_CREATE: &str = "test_case.create";
pub const ACTION_TEST_CASE_UPDATE: &str = "test_case.update";
pub const ACTION_TEST_CASE_DELETE: &str = "test_case.delete";
pub const ACTION_TEST_CASE_ARCHIVE: &str = "test_case.archive";
pub const ACTION_TEST_CASE_REACTIVATE: &str = "test_case.reactivate";
pub const ACTION_TEST_CASE_LINK: &str = "test_case.link";
pub const ACTION_TEST_CASE_UNLINK: &str = "test_case.unlink";

pub const ACTION_TEST_RUN_CREATE: &str = "test_run.create";
pub const ACTION_TEST_RUN_UPDATE: &str = "test_run.update";

pub const ACTION_BUG_TRANSITION: &str = "bug.transition";

pub const ACTION_WIKI_UPDATE: &str = "wiki.update";

pub const ACTION_DOCUMENT_CREATE: &str = "document.create";
pub const ACTION_DOCUMENT_UPDATE: &str = "document.update";
pub const ACTION_DOCUMENT_DELETE: &str = "document.delete";

pub const ACTION_COMMENT_CREATE: &str = "comment.create";

pub const ACTION_ATTACHMENT_UPLOAD: &str = "attachment.upload";
pub const ACTION_ATTACHMENT_DELETE: &str = "attachment.delete";

pub const ACTION_DRAWING_CREATE: &str = "drawing.create";
pub const ACTION_DRAWING_UPDATE: &str = "drawing.update";
pub const ACTION_DRAWING_DELETE: &str = "drawing.delete";
pub const ACTION_DRAWING_SNAPSHOT: &str = "drawing.snapshot";
pub const ACTION_DRAWING_LINK: &str = "drawing.link";
pub const ACTION_DRAWING_UNLINK: &str = "drawing.unlink";

// ============ target_type 常量 ============

pub const TARGET_PROJECT: &str = "project";
pub const TARGET_MEMBER: &str = "member";
pub const TARGET_ITERATION: &str = "iteration";
pub const TARGET_WORK_ITEM: &str = "work_item";
pub const TARGET_REQUIREMENT: &str = "requirement";
pub const TARGET_DOCUMENT: &str = "document";
pub const TARGET_COMMENT: &str = "comment";
pub const TARGET_ATTACHMENT: &str = "attachment";
pub const TARGET_WIKI_PAGE: &str = "wiki_page";
pub const TARGET_TEST_CASE: &str = "test_case";
pub const TARGET_TEST_RUN: &str = "test_run";
pub const TARGET_DRAWING: &str = "drawing";
