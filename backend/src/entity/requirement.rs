use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "requirements")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    #[sea_orm(unique, indexed)]
    pub key: String,
    pub title: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub content: Option<String>,
    /// "draft" | "reviewing" | "approved" | "rejected" | "archived"
    pub status: String,
    /// "p0" | "p1" | "p2" | "p3"
    pub priority: String,
    pub author_id: i64,
    #[sea_orm(column_type = "JsonBinary")]
    pub extras: JsonValue,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

// ============ 状态常量 ============
pub const STATUS_DRAFT: &str = "draft";
pub const STATUS_REVIEWING: &str = "reviewing";
pub const STATUS_APPROVED: &str = "approved";
pub const STATUS_REJECTED: &str = "rejected";
pub const STATUS_ARCHIVED: &str = "archived";
pub const ALL_STATUSES: &[&str] = &[
    STATUS_DRAFT, STATUS_REVIEWING, STATUS_APPROVED, STATUS_REJECTED, STATUS_ARCHIVED,
];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}

/// 状态机迁移合法性。返回 true 表示从 from 可以迁到 to。
pub fn can_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        (STATUS_DRAFT,     STATUS_REVIEWING)
      | (STATUS_REVIEWING, STATUS_APPROVED)
      | (STATUS_REVIEWING, STATUS_REJECTED)
      | (STATUS_APPROVED,  STATUS_ARCHIVED)
      | (STATUS_REJECTED,  STATUS_DRAFT)        // reopen
      | (STATUS_ARCHIVED,  STATUS_DRAFT)        // reopen
    )
}

// ============ 优先级常量 ============
pub const ALL_PRIORITIES: &[&str] = &["p0", "p1", "p2", "p3"];

pub fn is_valid_priority(p: &str) -> bool {
    ALL_PRIORITIES.contains(&p)
}
