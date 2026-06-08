use base64::Engine;
use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
};
use uuid::Uuid;

use crate::{
    auth::{middleware::CurrentUser, password},
    entity::{git_access_token, user},
    error::ApiError,
    utils::time,
};

/// 明文 token 前缀长度（`wsy_<prefix>_<secret>` 的 prefix 段）。
pub const TOKEN_PREFIX_LEN: usize = 12;

/// 生成一枚 PAT 明文：`wsy_<prefix>_<secret>`。
/// prefix = 12 位 hex（来自一个 uuid），secret = 32 位 hex（来自另一个 uuid）。
/// 返回 (明文, prefix)。明文只在此刻可见，库里只存 hash + prefix。
pub fn generate_token() -> (String, String) {
    let prefix: String = Uuid::new_v4().simple().to_string()[..TOKEN_PREFIX_LEN].to_string();
    let secret: String = Uuid::new_v4().simple().to_string();
    let plain = format!("wsy_{}_{}", prefix, secret);
    (plain, prefix)
}

/// 从一枚明文 token 还原其 12 位 prefix（用于鉴权时缩小候选集）。
/// 形如 `wsy_<prefix>_<secret>`；不符则返回 None。
pub fn prefix_of(plain: &str) -> Option<String> {
    let rest = plain.strip_prefix("wsy_")?;
    let mut chars = rest.chars();
    let prefix: String = chars.by_ref().take(TOKEN_PREFIX_LEN).collect();
    if prefix.len() == TOKEN_PREFIX_LEN && chars.next() == Some('_') {
        Some(prefix)
    } else {
        None
    }
}

/// 从 HTTP `Authorization: Basic base64(user:token)` 头里取出冒号后的 token 段。
/// 用户名段任意（仅展示）；解析失败返回 None。
pub fn parse_basic_token(header: &str) -> Option<String> {
    let b64 = header.strip_prefix("Basic ")?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let s = String::from_utf8(decoded).ok()?;
    let (_user, token) = s.split_once(':')?;
    Some(token.to_string())
}

/// 过期判定（纯函数，便于单测）：expires 非空且早于 now → 已过期。
pub fn is_expired(expires_at: Option<DateTime<FixedOffset>>, now: DateTime<FixedOffset>) -> bool {
    matches!(expires_at, Some(exp) if exp < now)
}

/// 校验 git basic auth，命中返回等价 CurrentUser。任何失败一律 Unauthorized（401）。
/// 调用方负责在 401 时补 `WWW-Authenticate: Basic realm="Worksy Git"` 头。
pub async fn authenticate(
    db: &DatabaseConnection,
    auth_header: Option<&str>,
) -> Result<CurrentUser, ApiError> {
    let header = auth_header.ok_or(ApiError::Unauthorized)?;
    let token = parse_basic_token(header).ok_or(ApiError::Unauthorized)?;
    let prefix = prefix_of(&token).ok_or(ApiError::Unauthorized)?;

    let candidates = git_access_token::Entity::find()
        .filter(git_access_token::Column::TokenPrefix.eq(&prefix))
        .filter(git_access_token::Column::DeletedAt.is_null())
        .all(db)
        .await?;

    let now = time::now();
    for row in candidates {
        if !password::verify_password(&token, &row.token_hash) {
            continue;
        }
        if is_expired(row.expires_at, now) {
            return Err(ApiError::Unauthorized);
        }
        // 命中：取归属用户，构造等价 CurrentUser。
        let u = user::Entity::find_by_id(row.user_id)
            .one(db)
            .await?
            .ok_or(ApiError::Unauthorized)?;
        if !u.is_active || u.deleted_at.is_some() {
            return Err(ApiError::Unauthorized);
        }
        // fire-and-forget 更新 last_used_at（失败不阻断）。
        let mut am: git_access_token::ActiveModel = row.into();
        am.last_used_at = Set(Some(now));
        am.updated_at = Set(now);
        if let Err(e) = am.update(db).await {
            tracing::warn!("更新 git token last_used_at 失败: {e}");
        }
        return Ok(CurrentUser {
            id: u.id,
            username: u.username,
            system_role: u.system_role,
            org_id: u.org_id,
        });
    }
    Err(ApiError::Unauthorized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn generate_token_has_wsy_prefix_and_12_char_prefix() {
        let (plain, prefix) = generate_token();
        assert!(plain.starts_with("wsy_"));
        assert_eq!(prefix.len(), 12);
        // 明文中段（去掉 "wsy_" 与 12 位 prefix 与其后的 '_'）即 secret。
        assert_eq!(
            plain,
            format!("wsy_{}_{}", prefix, &plain["wsy_".len() + 13..])
        );
        assert_eq!(prefix_of(&plain).as_deref(), Some(prefix.as_str()));
    }

    #[test]
    fn prefix_of_rejects_non_wsy() {
        assert_eq!(prefix_of("ghp_xxxxxxxxxxxx"), None);
        assert_eq!(prefix_of("wsy_short"), None); // 不足 12 位
    }

    #[test]
    fn parse_basic_token_takes_after_colon() {
        let raw =
            base64::engine::general_purpose::STANDARD.encode("git:wsy_abcdef012345_thesecret");
        let header = format!("Basic {raw}");
        assert_eq!(
            parse_basic_token(&header).as_deref(),
            Some("wsy_abcdef012345_thesecret")
        );
        assert_eq!(parse_basic_token("Bearer xxx"), None);
    }

    #[test]
    fn is_expired_judges_by_time() {
        let now = time::now();
        assert!(!is_expired(None, now)); // 永不过期
        assert!(!is_expired(Some(now + Duration::hours(1)), now)); // 未来不算过期
        assert!(is_expired(Some(now - Duration::hours(1)), now)); // 过去算过期
    }
}
