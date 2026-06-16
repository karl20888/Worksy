use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 统一 @ 引用边：记录"某来源(source) 引用了 某目标(target)"。
/// 由各 source 正文里的 `worksy:type:id` token 解析重建（见 services::reference）。
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "entity_references")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub org_id: i64,
    /// source 所属项目（反范式，便于按项目过滤 / 权限）
    pub project_id: i64,

    /// 引用来源： "work_item" | "comment" | "document"
    pub source_type: String,
    pub source_id: i64,

    /// 引用目标： "work_item" | "document" | "drawing" | "design" | "repo_file"
    pub target_type: String,
    /// 目标主键：除 repo_file 外为目标实体 id；repo_file 为 repository.id
    pub target_id: i64,

    /// 仅 repo_file 用：git ref（分支/标签/sha）
    pub target_ref: Option<String>,
    /// 仅 repo_file 用：仓库内文件路径
    pub target_path: Option<String>,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

// ===== source 类型（谁发起引用）=====
pub const SOURCE_WORK_ITEM: &str = "work_item";
pub const SOURCE_COMMENT: &str = "comment";
pub const SOURCE_DOCUMENT: &str = "document";

// ===== target 类型（可被引用的实体）=====
pub const TARGET_WORK_ITEM: &str = "work_item";
pub const TARGET_DOCUMENT: &str = "document";
pub const TARGET_DRAWING: &str = "drawing";
pub const TARGET_DESIGN: &str = "design";
pub const TARGET_REPO_FILE: &str = "repo_file";

pub const ALL_TARGET_TYPES: &[&str] = &[
    TARGET_WORK_ITEM,
    TARGET_DOCUMENT,
    TARGET_DRAWING,
    TARGET_DESIGN,
    TARGET_REPO_FILE,
];

pub fn is_valid_target_type(t: &str) -> bool {
    ALL_TARGET_TYPES.contains(&t)
}
