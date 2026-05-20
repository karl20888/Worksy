use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "documents")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub project_id: i64,

    /// 父目录文档 id；null 表示根
    pub parent_id: Option<i64>,

    pub title: String,

    /// "doc" | "folder"
    pub kind: String,

    #[sea_orm(column_type = "Text", nullable)]
    pub content: Option<String>,

    pub version: i32,

    pub author_id: i64,

    /// 排序权重（同一父目录下越小越靠前）
    pub sort_order: i32,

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
    #[sea_orm(has_many = "super::document_revision::Entity")]
    Revisions,
}

impl Related<super::document_revision::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Revisions.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub const KIND_DOC: &str = "doc";
pub const KIND_FOLDER: &str = "folder";

pub fn is_valid_kind(k: &str) -> bool {
    k == KIND_DOC || k == KIND_FOLDER
}
