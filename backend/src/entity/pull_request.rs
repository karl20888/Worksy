use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pull_requests")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub repo_id: i64,
    /// 仓库内自增编号，取自 repositories.next_pr_number。
    pub number: i64,
    pub title: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,
    pub source_branch: String,
    pub target_branch: String,
    /// "open" | "merged" | "closed"
    pub status: String,
    pub author_id: i64,
    pub work_item_id: Option<i64>,
    pub merged_by: Option<i64>,
    pub merged_at: Option<DateTime<FixedOffset>>,
    #[sea_orm(column_type = "String(Some(64))", nullable)]
    pub merge_commit_sha: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::repository::Entity",
        from = "Column::RepoId",
        to = "super::repository::Column::Id"
    )]
    Repository,
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::AuthorId",
        to = "super::user::Column::Id"
    )]
    Author,
}
impl Related<super::repository::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Repository.def()
    }
}
impl ActiveModelBehavior for ActiveModel {}

// ============ 状态常量 ============
pub const STATUS_OPEN: &str = "open";
pub const STATUS_MERGED: &str = "merged";
pub const STATUS_CLOSED: &str = "closed";
#[allow(dead_code)]
pub const ALL_STATUSES: &[&str] = &[STATUS_OPEN, STATUS_MERGED, STATUS_CLOSED];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
