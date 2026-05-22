use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "audit_logs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub org_id: i64,

    pub actor_id: i64,

    /// 形如 "work_item.create" / "work_item.status_change" / "member.add" / ...
    pub action: String,

    /// "project" | "work_item" | "iteration" | "document" | "comment" | "member" | "attachment"
    pub target_type: String,
    pub target_id: i64,

    /// 项目作用域；非项目级动作（如系统级用户）可为 NULL
    pub project_id: Option<i64>,

    /// 一句话摘要，给时间线 UI 直接展示用
    pub summary: String,

    /// 变更前快照（PATCH 类操作用），create/delete 通常为 NULL
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub before: Option<JsonValue>,

    /// 变更后快照
    #[sea_orm(column_type = "JsonBinary", nullable)]
    pub after: Option<JsonValue>,

    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
