use chrono::{DateTime, FixedOffset, NaiveDate};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "iterations")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub project_id: i64,

    pub name: String,

    #[sea_orm(column_type = "Text", nullable)]
    pub goal: Option<String>,

    pub start_date: NaiveDate,
    pub end_date: NaiveDate,

    /// "planned" | "active" | "closed"
    pub status: String,

    /// 迭代由 planned 进入 active 时回填的总承诺故事点，用于 Velocity 趋势。
    pub committed_points_snapshot: Option<i32>,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::project::Entity",
        from = "Column::ProjectId",
        to = "super::project::Column::Id"
    )]
    Project,
    #[sea_orm(has_many = "super::work_item::Entity")]
    WorkItems,
}

impl Related<super::project::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Project.def()
    }
}
impl Related<super::work_item::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::WorkItems.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub const STATUS_PLANNED: &str = "planned";
pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_CLOSED: &str = "closed";

pub const ALL_STATUSES: &[&str] = &[STATUS_PLANNED, STATUS_ACTIVE, STATUS_CLOSED];

pub fn is_valid_status(s: &str) -> bool {
    ALL_STATUSES.contains(&s)
}
