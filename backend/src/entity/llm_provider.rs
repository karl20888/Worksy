use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "llm_providers")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub name: String,
    pub base_url: String,
    /// 不回前端
    #[serde(skip_serializing)]
    pub api_key: String,
    /// "openai" | "anthropic"
    pub protocol: String,
    /// 该供应商的默认模型名：模型绑定时默认带出（对齐 amis-ai preferred_model）
    pub preferred_model: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const PROTOCOL_OPENAI: &str = "openai";
pub const PROTOCOL_ANTHROPIC: &str = "anthropic";
pub const ALL_PROTOCOLS: &[&str] = &[PROTOCOL_OPENAI, PROTOCOL_ANTHROPIC];

pub fn is_valid_protocol(p: &str) -> bool {
    ALL_PROTOCOLS.contains(&p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_validation() {
        assert!(is_valid_protocol("openai"));
        assert!(is_valid_protocol("anthropic"));
        assert!(!is_valid_protocol("gemini"));
        assert!(!is_valid_protocol(""));
    }
}
