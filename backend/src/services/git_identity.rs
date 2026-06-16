//! Git 身份映射：把 commit 的 git author email、PR 的 user_id 批量解析成 Worksy 用户。
//! 纯查询，无写入。匹配不上返回 None，由调用方回退到 git 原始名。

use std::collections::HashMap;

use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde::Serialize;

use crate::entity::user;

/// 解析后的精简用户视图，挂进各响应 DTO。
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResolvedUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

impl From<user::Model> for ResolvedUser {
    fn from(m: user::Model) -> Self {
        ResolvedUser {
            id: m.id,
            username: m.username,
            display_name: m.display_name,
            avatar_url: m.avatar_url,
        }
    }
}

/// email 归一键：去空格 + 转小写（git 提交邮箱大小写不敏感匹配）。
pub fn email_key(raw: &str) -> String {
    raw.trim().to_lowercase()
}

/// 批量按 email 解析（未软删用户）。返回 key=归一邮箱 的映射。
///
/// 实现取舍：SeaORM 跨库 `lower(email)` 不便，且 Worksy 单租户内网用户量小，
/// 这里拉未软删用户全表在内存归一匹配；若日后用户量大，改 raw SQL `WHERE lower(email)=ANY($1)`。
pub async fn resolve_by_emails(
    db: &DatabaseConnection,
    emails: &[String],
) -> Result<HashMap<String, ResolvedUser>, sea_orm::DbErr> {
    let mut keys: Vec<String> = emails.iter().map(|e| email_key(e)).collect();
    keys.sort();
    keys.dedup();
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = user::Entity::find()
        .filter(user::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    let mut out = HashMap::new();
    for r in rows {
        let k = email_key(&r.email);
        if keys.binary_search(&k).is_ok() {
            out.insert(k, ResolvedUser::from(r));
        }
    }
    Ok(out)
}

/// 批量按 user_id 解析（含已软删/禁用——PR 历史里的人即便离职也要显示名字）。
pub async fn resolve_by_ids(
    db: &DatabaseConnection,
    ids: &[i64],
) -> Result<HashMap<i64, ResolvedUser>, sea_orm::DbErr> {
    let mut ids: Vec<i64> = ids.to_vec();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = user::Entity::find()
        .filter(user::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.id, ResolvedUser::from(r)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_key_is_lowercased_trimmed() {
        assert_eq!(email_key("  Bob@Example.COM "), "bob@example.com");
        assert_eq!(email_key("a@b.c"), "a@b.c");
    }
}
