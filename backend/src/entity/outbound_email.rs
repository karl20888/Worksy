use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "outbound_emails")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub to_address: String,
    pub subject: String,

    #[sea_orm(column_type = "Text")]
    pub body_html: String,

    /// "pending" | "sent" | "failed" | "dead"
    pub status: String,

    pub attempts: i32,

    pub next_retry_at: DateTime<FixedOffset>,

    #[sea_orm(column_type = "Text", nullable)]
    pub last_error: Option<String>,

    /// 业务回查用，例如 { "notification_id": 12 }
    #[sea_orm(column_type = "JsonBinary")]
    pub payload: JsonValue,

    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

pub const STATUS_PENDING: &str = "pending";
pub const STATUS_SENT: &str = "sent";
pub const STATUS_FAILED: &str = "failed";
pub const STATUS_DEAD: &str = "dead";
