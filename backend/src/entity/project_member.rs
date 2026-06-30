use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "project_members")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub project_id: i64,

    #[sea_orm(primary_key, auto_increment = false)]
    pub user_id: i64,

    /// "owner" | "pm" | "dev" | "qa" | "po" | "guest"
    pub role: String,

    /// 自定义角色定义引用（NULL 则使用 role 的默认权限）
    pub role_definition_id: Option<i64>,

    pub joined_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::project::Entity",
        from = "Column::ProjectId",
        to = "super::project::Column::Id"
    )]
    Project,
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::UserId",
        to = "super::user::Column::Id"
    )]
    User,
}

impl Related<super::project::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Project.def()
    }
}
impl Related<super::user::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::User.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

/// 项目角色枚举值（保持字符串以便简单 patch）。
pub const ROLE_OWNER: &str = "owner";
pub const ROLE_PM: &str = "pm";
pub const ROLE_DEV: &str = "dev";
pub const ROLE_QA: &str = "qa";
pub const ROLE_PO: &str = "po";
pub const ROLE_GUEST: &str = "guest";

pub const ALL_ROLES: &[&str] = &[ROLE_OWNER, ROLE_PM, ROLE_DEV, ROLE_QA, ROLE_PO, ROLE_GUEST];

pub fn is_valid_role(role: &str) -> bool {
    ALL_ROLES.contains(&role)
}
