use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "ai_conversations")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub user_id: i64,
    /// 绑定的项目：有值时这个会话能 @ 引用该项目的实体作为上下文；
    /// 为空则是不挂项目的通用会话（历史会话也都是空）。
    pub project_id: Option<i64>,
    pub title: String,
    /// "chat" | "image" | "video"
    pub agent_type: String,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const AGENT_CHAT: &str = "chat";
pub const AGENT_IMAGE: &str = "image";
pub const AGENT_VIDEO: &str = "video";
pub const ALL_AGENT_TYPES: &[&str] = &[AGENT_CHAT, AGENT_IMAGE, AGENT_VIDEO];

pub fn is_valid_agent_type(t: &str) -> bool {
    ALL_AGENT_TYPES.contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_type_validation() {
        assert!(is_valid_agent_type("chat"));
        assert!(is_valid_agent_type("image"));
        assert!(is_valid_agent_type("video"));
        assert!(!is_valid_agent_type("code"));
        assert!(!is_valid_agent_type(""));
    }
}
