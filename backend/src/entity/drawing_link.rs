use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "drawing_links")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub drawing_id: i64,
    #[sea_orm(primary_key, auto_increment = false)]
    pub target_type: String,
    #[sea_orm(primary_key, auto_increment = false)]
    pub target_id: i64,
    pub org_id: i64,
    pub linked_by: i64,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub const TARGET_WORK_ITEM: &str = "work_item";

pub fn is_valid_target_type(t: &str) -> bool {
    t == TARGET_WORK_ITEM
}
