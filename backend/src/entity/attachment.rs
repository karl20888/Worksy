use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "attachments")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    /// 可选：附件可挂在工作项或文档上，亦可作为孤立上传
    pub project_id: i64,

    /// "work_item" | "document"
    pub target_type: String,
    pub target_id: i64,

    pub filename: String,
    pub mime: String,
    pub size_bytes: i64,

    /// 相对 storage 根目录的路径，例如 "2026/05/abc-def_report.pdf"
    pub storage_path: String,

    pub uploader_id: i64,

    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const TARGET_WORK_ITEM: &str = "work_item";
pub const TARGET_DOCUMENT: &str = "document";
pub const TARGET_REQUIREMENT: &str = "requirement";
pub const TARGET_WIKI_PAGE: &str = "wiki_page";
pub const TARGET_TEST_CASE: &str = "test_case";
pub const TARGET_TEST_RUN: &str = "test_run";

pub fn is_valid_target_type(t: &str) -> bool {
    t == TARGET_WORK_ITEM
        || t == TARGET_DOCUMENT
        || t == TARGET_REQUIREMENT
        || t == TARGET_WIKI_PAGE
        || t == TARGET_TEST_CASE
        || t == TARGET_TEST_RUN
}
