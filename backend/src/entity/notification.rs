use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "notifications")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub recipient_id: i64,

    /// 通知类型，例如 "work_item.assigned"
    pub kind: String,

    /// 一句话标题，用于铃铛下拉
    pub title: String,

    /// 详细内容（可选，未来用于卡片展开）
    #[sea_orm(column_type = "Text", nullable)]
    pub body: Option<String>,

    /// 业务元数据，例如 {"project_id":1,"work_item_id":2,"key":"DEMO-2","actor_id":1}
    #[sea_orm(column_type = "JsonBinary")]
    pub payload: JsonValue,

    pub read_at: Option<DateTime<FixedOffset>>,

    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const KIND_WORK_ITEM_ASSIGNED: &str = "work_item.assigned";
pub const KIND_WORK_ITEM_STATUS_CHANGED: &str = "work_item.status_changed";
pub const KIND_MEMBER_INVITED: &str = "member.invited";
pub const KIND_COMMENT_MENTIONED: &str = "comment.mentioned";
pub const KIND_COMMENT_REPLIED: &str = "comment.replied";
pub const KIND_BUG_ASSIGNED: &str = "bug.assigned";
pub const KIND_BUG_FIXED: &str = "bug.fixed";
pub const KIND_BUG_VERIFIED: &str = "bug.verified";
pub const KIND_BUG_CLOSED: &str = "bug.closed";
pub const KIND_DRAWING_SNAPSHOT_CREATED: &str = "drawing.snapshot.created";
pub const KIND_COMMIT_LINKED: &str = "commit.linked";
/// 统一 @ 引用：内容里引用了某条目，通知该条目负责人（iter/19）
pub const KIND_ITEM_REFERENCED: &str = "item.referenced";
