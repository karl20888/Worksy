use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "work_item_links")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    /// 源工作项（如 "A blocks B" 中的 A）
    pub from_id: i64,
    /// 目标工作项
    pub to_id: i64,

    /// "blocks" | "relates_to" | "parent_of" | "duplicates"
    pub kind: String,

    /// 反范式：方便按项目过滤 + 权限校验
    pub project_id: i64,

    pub created_by: i64,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const KIND_BLOCKS: &str = "blocks";
pub const KIND_RELATES_TO: &str = "relates_to";
pub const KIND_PARENT_OF: &str = "parent_of";
pub const KIND_DUPLICATES: &str = "duplicates";

pub const ALL_KINDS: &[&str] = &[
    KIND_BLOCKS,
    KIND_RELATES_TO,
    KIND_PARENT_OF,
    KIND_DUPLICATES,
];

pub fn is_valid_kind(k: &str) -> bool {
    ALL_KINDS.contains(&k)
}

/// 给定 kind，返回"在另一端看到的反向 kind"，用于 UI 拼接。
/// blocks ↔ blocked_by; parent_of ↔ child_of; duplicates ↔ duplicated_by
/// relates_to 是对称的，自身就是反向。
pub fn inverse_label(k: &str) -> &'static str {
    match k {
        KIND_BLOCKS => "blocked_by",
        KIND_PARENT_OF => "child_of",
        KIND_DUPLICATES => "duplicated_by",
        KIND_RELATES_TO => "relates_to",
        _ => "related",
    }
}
