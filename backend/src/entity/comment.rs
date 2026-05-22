use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "comments")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    /// "work_item" | "document"
    pub target_type: String,
    pub target_id: i64,

    /// 反范式：把 project_id 挂上来，方便基于项目过滤 / 权限
    pub project_id: i64,

    pub author_id: i64,

    #[sea_orm(column_type = "Text")]
    pub content: String,

    /// 解析出的 @ 提及目标 user_id 数组（JSONB）
    #[sea_orm(column_type = "JsonBinary")]
    pub mentioned_user_ids: JsonValue,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const TARGET_WORK_ITEM: &str = "work_item";
pub const TARGET_DOCUMENT: &str = "document";

pub fn is_valid_target_type(t: &str) -> bool {
    t == TARGET_WORK_ITEM || t == TARGET_DOCUMENT
}
