use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_cases")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    #[sea_orm(unique, indexed)]
    pub key: String,
    pub title: String,
    /// "p0" | "p1" | "p2" | "p3"
    pub priority: String,
    pub module: Option<String>,
    #[sea_orm(column_type = "Text", nullable)]
    pub preconditions: Option<String>,
    /// JSONB array of {action, expected}
    #[sea_orm(column_type = "JsonBinary")]
    pub steps: JsonValue,
    #[sea_orm(column_type = "Text", nullable)]
    pub postconditions: Option<String>,
    /// "active" | "archived"
    pub status: String,
    pub author_id: i64,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_ARCHIVED: &str = "archived";
pub const ALL_STATUSES: &[&str] = &[STATUS_ACTIVE, STATUS_ARCHIVED];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
