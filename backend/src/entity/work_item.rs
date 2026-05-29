use chrono::{DateTime, FixedOffset, NaiveDate};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "work_items")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub project_id: i64,
    pub iteration_id: Option<i64>,

    /// 父工作项 id（自引用）。层级：Epic（根）→ Story → Task/Bug。
    pub parent_id: Option<i64>,

    /// 全局唯一 key，例如 "WEB-12"
    #[sea_orm(unique, indexed)]
    pub key: String,

    /// "story" | "task" | "bug"（旧 "requirement"/"epic" 已被迁移）
    pub r#type: String,

    pub title: String,

    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,

    /// "backlog" | "doing" | "reviewing" | "done"
    pub status: String,

    /// "p0" | "p1" | "p2" | "p3"
    pub priority: String,

    pub assignee_id: Option<i64>,
    pub reporter_id: i64,

    pub estimate_hours: Option<f32>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,

    /// 故事点（敏捷估算单位），推荐取值 1/2/3/5/8/13/21。
    pub story_point: Option<i32>,

    /// 验收标准（Markdown，Given-When-Then）。
    #[sea_orm(column_type = "Text", nullable)]
    pub acceptance_criteria: Option<String>,

    /// DoD 检查清单，结构 `[{id,text,checked,checked_by,checked_at}]`。
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub dod_checklist: Option<JsonValue>,

    /// 类型特有的额外字段（Bug 的 severity / reproduce_steps 等）。
    #[sea_orm(column_type = "JsonBinary")]
    pub extras: JsonValue,

    /// Bug 专属状态机（仅 type='bug' 时使用）。NULL = 沿用 status，非 NULL = 用 bug_status。
    pub bug_status: Option<String>,

    /// 评审状态（iter/4）。`pending` / `approved` / NULL=未提交。
    pub review_status: Option<String>,

    /// 源自测试用例的 Bug（iter/5）。仅 type='bug' 时有意义。
    pub origin_test_case_id: Option<i64>,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::project::Entity",
        from = "Column::ProjectId",
        to = "super::project::Column::Id"
    )]
    Project,
    #[sea_orm(
        belongs_to = "super::iteration::Entity",
        from = "Column::IterationId",
        to = "super::iteration::Column::Id"
    )]
    Iteration,
}

impl Related<super::project::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Project.def()
    }
}
impl Related<super::iteration::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Iteration.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

// 类型
pub const TYPE_STORY: &str = "story";
pub const TYPE_TASK: &str = "task";
pub const TYPE_BUG: &str = "bug";
pub const ALL_TYPES: &[&str] = &[TYPE_STORY, TYPE_TASK, TYPE_BUG];

/// 父子层级是否合法：
/// - story：必须顶层（不挂父，由 iteration_id 归属）
/// - task / bug：父可空，或父类型为 story
pub fn is_valid_parent_type(child: &str, parent: Option<&str>) -> bool {
    match (child, parent) {
        (TYPE_STORY, None) => true,
        (TYPE_STORY, Some(_)) => false,
        (TYPE_TASK | TYPE_BUG, None) => true,
        (TYPE_TASK | TYPE_BUG, Some(TYPE_STORY)) => true,
        _ => false,
    }
}

// 状态
pub const STATUS_BACKLOG: &str = "backlog";
pub const STATUS_DOING: &str = "doing";
pub const STATUS_REVIEWING: &str = "reviewing";
pub const STATUS_DONE: &str = "done";
pub const ALL_STATUSES: &[&str] =
    &[STATUS_BACKLOG, STATUS_DOING, STATUS_REVIEWING, STATUS_DONE];

// 优先级
pub const ALL_PRIORITIES: &[&str] = &["p0", "p1", "p2", "p3"];

// 故事点：约束在斐波那契序列，>13 提醒拆分（前端约束，后端仅做合法值校验）
pub const ALL_STORY_POINTS: &[i32] = &[1, 2, 3, 5, 8, 13, 21];

pub fn is_valid_type(t: &str) -> bool {
    ALL_TYPES.contains(&t)
}
pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
pub fn is_valid_priority(p: &str) -> bool {
    ALL_PRIORITIES.contains(&p)
}
pub fn is_valid_story_point(sp: i32) -> bool {
    ALL_STORY_POINTS.contains(&sp)
}

// ============ Bug 状态机 ============
pub const BUG_STATUS_OPEN: &str = "open";
pub const BUG_STATUS_IN_PROGRESS: &str = "in_progress";
pub const BUG_STATUS_FIXED: &str = "fixed";
pub const BUG_STATUS_VERIFIED: &str = "verified";
pub const BUG_STATUS_CLOSED: &str = "closed";
#[allow(dead_code)]
pub const ALL_BUG_STATUSES: &[&str] = &[
    BUG_STATUS_OPEN,
    BUG_STATUS_IN_PROGRESS,
    BUG_STATUS_FIXED,
    BUG_STATUS_VERIFIED,
    BUG_STATUS_CLOSED,
];

#[allow(dead_code)]
pub fn is_valid_bug_status(s: &str) -> bool {
    ALL_BUG_STATUSES.contains(&s)
}

/// Bug 状态机合法迁移，7 条。
pub fn bug_can_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (BUG_STATUS_OPEN, BUG_STATUS_IN_PROGRESS)        // assign
            | (BUG_STATUS_IN_PROGRESS, BUG_STATUS_FIXED) // fix
            | (BUG_STATUS_FIXED, BUG_STATUS_VERIFIED)    // verify
            | (BUG_STATUS_VERIFIED, BUG_STATUS_CLOSED)   // close
            | (BUG_STATUS_CLOSED, BUG_STATUS_OPEN)       // reopen (closed)
            | (BUG_STATUS_VERIFIED, BUG_STATUS_OPEN)     // reopen (verified)
            | (BUG_STATUS_FIXED, BUG_STATUS_OPEN)        // reopen (fixed, 复测失败)
    )
}

/// action → target 映射。
pub fn bug_action_to_target(action: &str) -> Option<&'static str> {
    match action {
        "assign" => Some(BUG_STATUS_IN_PROGRESS),
        "fix" => Some(BUG_STATUS_FIXED),
        "verify" => Some(BUG_STATUS_VERIFIED),
        "close" => Some(BUG_STATUS_CLOSED),
        "reopen" => Some(BUG_STATUS_OPEN),
        _ => None,
    }
}

// ============ 评审状态(iter/4) ============
pub const REVIEW_PENDING: &str = "pending";
pub const REVIEW_APPROVED: &str = "approved";
#[allow(dead_code)]
pub const ALL_REVIEW_STATUSES: &[&str] = &[REVIEW_PENDING, REVIEW_APPROVED];

#[allow(dead_code)]
pub fn is_valid_review_status(s: &str) -> bool {
    ALL_REVIEW_STATUSES.contains(&s)
}

/// 评审状态机：3 条合法迁移
/// - NULL → pending      (submit)
/// - approved → pending  (resubmit)
/// - pending → approved  (approve)
pub fn review_can_transition(from: Option<&str>, to: &str) -> bool {
    matches!(
        (from, to),
        (None | Some(REVIEW_APPROVED), REVIEW_PENDING)  // submit / resubmit
            | (Some(REVIEW_PENDING), REVIEW_APPROVED)   // approve
    )
}
