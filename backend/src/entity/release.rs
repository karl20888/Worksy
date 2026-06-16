use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 发布（Release）：挂在某个 git tag 之上的版本说明 + 产物附件。
/// 产物附件复用 attachments 表（target_type="release", target_id=release.id）。
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "releases")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub repo_id: i64,
    /// 关联的 git tag 名（建发布时校验该 tag 存在）
    pub tag_name: String,
    /// 发布标题
    pub name: String,
    /// 发布说明（Markdown）
    #[sea_orm(column_type = "Text", nullable)]
    pub body: Option<String>,
    /// 预发布标记（beta/rc 等，非正式版）
    pub is_prerelease: bool,
    pub created_by: i64,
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
        from = "Column::CreatedBy",
        to = "super::user::Column::Id"
    )]
    Creator,
}

impl Related<super::repository::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Repository.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
