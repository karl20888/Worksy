use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "projects")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub org_id: i64,

    /// 项目编码，字母开头 2-20 字符（字母/数字/减号），作为工作项 key 前缀（如 "MyApp-1"）。
    #[sea_orm(unique, indexed)]
    pub key: String,

    pub name: String,

    #[sea_orm(column_type = "Text", nullable)]
    pub description: Option<String>,

    /// "active" | "archived"
    pub status: String,

    pub owner_id: i64,

    /// 下一个工作项编号种子；写入工作项时原子 +1。
    pub next_work_item_seq: i64,

    /// 下一个测试用例编号种子；写入测试用例时原子 +1。
    pub next_test_case_seq: i64,

    /// 下一个画板编号种子；新建画板时原子 +1。
    pub next_drawing_seq: i64,

    /// 下一个设计稿编号种子；新建设计时原子 +1。
    pub next_design_seq: i64,

    /// 看板 WIP 限制，结构 `{"doing": 5, "reviewing": 3}`，缺失键表示不限。
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub wip_limits: Option<JsonValue>,

    /// DoD 默认模板，结构 `["代码已合并", "单测覆盖率≥80%", ...]`。
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub dod_template: Option<JsonValue>,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::user::Entity",
        from = "Column::OwnerId",
        to = "super::user::Column::Id"
    )]
    Owner,
    #[sea_orm(has_many = "super::project_member::Entity")]
    Members,
    #[sea_orm(has_many = "super::iteration::Entity")]
    Iterations,
    #[sea_orm(has_many = "super::work_item::Entity")]
    WorkItems,
}

impl Related<super::project_member::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Members.def()
    }
}
impl Related<super::iteration::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Iterations.def()
    }
}
impl Related<super::work_item::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::WorkItems.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_ARCHIVED: &str = "archived";
