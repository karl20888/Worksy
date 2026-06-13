use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "pr_comments")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub pr_id: i64,
    pub author_id: i64,
    #[sea_orm(column_type = "String(Some(1024))", nullable)]
    pub file_path: Option<String>,
    pub line_number: Option<i32>,
    #[sea_orm(column_type = "String(Some(64))", nullable)]
    pub commit_sha: Option<String>,
    #[sea_orm(column_type = "Text")]
    pub body: String,
    /// 行内评论已解决标记（resolve thread）。概览评论恒 false。
    pub resolved: bool,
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
