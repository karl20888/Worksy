use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 分支保护规则（仓库级，精确匹配分支名）：
/// - require_pr：禁止直接 push，必须经 PR 合并（app 的 merge 走 git2 直写 ref，不经 receive-pack，故不受影响）
/// - no_force_push：禁止非快进（强制）推送
/// - no_delete：禁止删除该分支
/// - required_approvals：合并前需要的最少 approve 数（0=不要求），且不得有未撤销的 changes_requested
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "branch_protection_rules")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub repo_id: i64,
    /// 受保护分支名（精确匹配，如 "main"；不含 refs/heads/ 前缀）
    pub branch: String,
    pub require_pr: bool,
    pub no_force_push: bool,
    pub no_delete: bool,
    pub required_approvals: i32,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
