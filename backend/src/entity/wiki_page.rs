use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "wiki_pages")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub slug: String,
    pub title: String,
    #[sea_orm(column_type = "Text", nullable)]
    pub content: Option<String>,
    pub updated_by: Option<i64>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// 5 页固定骨架(顺序与 UI 显示顺序一致)。
pub const WIKI_SLUGS: &[(&str, &str)] = &[
    ("vision",         "产品定位"),
    ("personas",       "用户画像"),
    ("feature-matrix", "功能矩阵"),
    ("roadmap",        "版本规划"),
    ("competitive",    "竞品分析"),
];

pub fn is_valid_slug(s: &str) -> bool {
    WIKI_SLUGS.iter().any(|(k, _)| *k == s)
}

pub fn default_title_for(slug: &str) -> Option<&'static str> {
    WIKI_SLUGS.iter().find(|(k, _)| *k == slug).map(|(_, t)| *t)
}
