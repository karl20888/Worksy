use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pr_reviews")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub pr_id: i64,
    pub reviewer_id: i64,
    /// "approved" | "changes_requested" | "commented"
    pub state: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub body: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::pull_request::Entity",
        from = "Column::PrId",
        to = "super::pull_request::Column::Id"
    )]
    PullRequest,
}
impl Related<super::pull_request::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::PullRequest.def()
    }
}
impl ActiveModelBehavior for ActiveModel {}

// ============ 审批态常量 ============
pub const STATE_APPROVED: &str = "approved";
pub const STATE_CHANGES_REQUESTED: &str = "changes_requested";
pub const STATE_COMMENTED: &str = "commented";
pub const ALL_STATES: &[&str] = &[STATE_APPROVED, STATE_CHANGES_REQUESTED, STATE_COMMENTED];

pub fn is_valid_state(s: &str) -> bool {
    ALL_STATES.contains(&s)
}
