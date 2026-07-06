use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "model_configs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub task_type: String,
    pub provider_id: i64,
    pub model_name: String,
    pub temperature: f32,
    pub max_tokens: Option<i32>,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::llm_provider::Entity",
        from = "Column::ProviderId",
        to = "super::llm_provider::Column::Id"
    )]
    Provider,
}

impl Related<super::llm_provider::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Provider.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub const TASK_WORK_ITEM_DRAFT: &str = "work_item_draft";
pub const TASK_WORK_ITEM_BREAKDOWN: &str = "work_item_breakdown";
pub const TASK_PR_SUMMARY: &str = "pr_summary";
pub const TASK_DESIGN_ASSIST: &str = "design_assist";
pub const TASK_AI_CHAT: &str = "ai_chat";
pub const TASK_AI_IMAGE: &str = "ai_image";
pub const TASK_AI_VIDEO: &str = "ai_video";
pub const ALL_TASK_TYPES: &[&str] = &[
    TASK_WORK_ITEM_DRAFT,
    TASK_WORK_ITEM_BREAKDOWN,
    TASK_PR_SUMMARY,
    TASK_DESIGN_ASSIST,
    TASK_AI_CHAT,
    TASK_AI_IMAGE,
    TASK_AI_VIDEO,
];

pub fn is_valid_task_type(t: &str) -> bool {
    ALL_TASK_TYPES.contains(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_type_validation() {
        assert!(is_valid_task_type("work_item_draft"));
        assert!(is_valid_task_type("design_assist"));
        assert!(is_valid_task_type("ai_chat"));
        assert!(is_valid_task_type("ai_image"));
        assert!(is_valid_task_type("ai_video"));
        assert!(!is_valid_task_type("unknown"));
    }
}
