use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 系统级参数（org 内 key 唯一）：通用 KV，value 为 JSONB，结构由各 key 自定义。
/// upsert 语义，无软删需求（对齐 project_members 的"系统表豁免"先例）。
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "system_settings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub key: String,
    pub value: Json,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

/// AI 接口限流：每用户每分钟最多 N 次（起草+拆解合计）；0 = 不限流（默认）。
pub const KEY_AI_RATE_LIMIT_PER_MINUTE: &str = "ai_rate_limit_per_minute";

/// 注册开关：false 时 /auth/register 拒绝新注册（超管仍可经 /admin/users 建用户）；未设置 = 开。
pub const KEY_REGISTRATION_ENABLED: &str = "registration_enabled";

/// AI 对话头像 URL：为空时前端显示默认 Worksy 品牌样式。
pub const KEY_AI_AVATAR_URL: &str = "ai_avatar_url";

/// 允许通过管理接口读写的 key 白名单。
pub const ALLOWED_KEYS: &[&str] = &[KEY_AI_RATE_LIMIT_PER_MINUTE, KEY_REGISTRATION_ENABLED, KEY_AI_AVATAR_URL];

pub fn is_allowed_key(k: &str) -> bool {
    ALLOWED_KEYS.contains(&k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_whitelist() {
        assert!(is_allowed_key("ai_rate_limit_per_minute"));
        assert!(is_allowed_key("registration_enabled"));
        assert!(!is_allowed_key("evil_key"));
        assert!(!is_allowed_key(""));
    }
}
