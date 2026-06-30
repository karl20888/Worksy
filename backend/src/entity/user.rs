use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "users")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub org_id: i64,

    #[sea_orm(unique, indexed)]
    pub username: String,

    #[sea_orm(unique, indexed)]
    pub email: String,

    #[serde(skip_serializing)]
    pub password_hash: String,

    pub display_name: String,

    pub avatar_url: Option<String>,

    /// 系统角色: "super_admin" | "member"
    pub system_role: String,

    pub is_active: bool,

    /// 用户偏好设置（JSONB），键值对自由扩展。
    #[sea_orm(column_type = "JsonBinary")]
    pub preferences: JsonValue,

    pub last_login_at: Option<DateTime<FixedOffset>>,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::organization::Entity",
        from = "Column::OrgId",
        to = "super::organization::Column::Id"
    )]
    Organization,
}

impl Related<super::organization::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Organization.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

/// 公开返回给前端的用户信息（不含密码哈希）。
#[derive(Debug, Serialize)]
pub struct PublicUser {
    pub id: i64,
    pub username: String,
    pub email: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub system_role: String,
    pub is_active: bool,
    pub preferences: JsonValue,
}

impl From<Model> for PublicUser {
    fn from(m: Model) -> Self {
        PublicUser {
            id: m.id,
            username: m.username,
            email: m.email,
            display_name: m.display_name,
            avatar_url: m.avatar_url,
            system_role: m.system_role,
            is_active: m.is_active,
            preferences: m.preferences,
        }
    }
}

pub const ROLE_SUPER_ADMIN: &str = "super_admin";
pub const ROLE_MEMBER: &str = "member";
