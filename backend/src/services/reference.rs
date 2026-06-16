//! 统一 @ 引用系统的解析 / 同步 / 通知核心。
//!
//! token 契约：正文里嵌 `worksy:<type>:<id>` 子串（通常包在 Markdown 链接
//! `[label](worksy:type:id)` 内）。repo_file 额外带查询串：
//! `worksy:repo_file:<repo_id>?ref=<ref>&path=<url-encoded path>`。
//!
//! 任意 source（work_item / comment / document）正文更新时调用 `sync_references`
//! 幂等重建该 source 的引用集合，并对"新增"引用的目标负责人发 `item.referenced` 通知。

use std::collections::HashSet;

use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
};

use crate::{
    auth::middleware::CurrentUser,
    entity::{
        design, document, drawing,
        entity_reference::{
            self, is_valid_target_type, TARGET_DESIGN, TARGET_DOCUMENT, TARGET_DRAWING,
            TARGET_REPO_FILE, TARGET_WORK_ITEM,
        },
        notification, work_item,
    },
    services::notify::lookup_email,
    state::AppState,
    utils::time,
};

/// 一条解析出的引用。repo_file 才有 ref/path。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParsedRef {
    pub target_type: String,
    pub target_id: i64,
    pub target_ref: Option<String>,
    pub target_path: Option<String>,
}

/// 从任意文本里抽出所有 `worksy:` 引用 token，按完整身份去重、保持出现顺序。
pub fn extract_references(content: &str) -> Vec<ParsedRef> {
    const PREFIX: &str = "worksy:";
    let bytes = content.as_bytes();
    let mut out: Vec<ParsedRef> = Vec::new();
    let mut seen: HashSet<ParsedRef> = HashSet::new();

    let mut from = 0usize;
    while let Some(rel) = content[from..].find(PREFIX) {
        let body_start = from + rel + PREFIX.len();
        // token 正文：吃到 Markdown 链接/标点/空白终结符为止
        let mut end = body_start;
        while end < bytes.len() {
            let c = bytes[end];
            if matches!(c, b')' | b'(' | b']' | b'[' | b'<' | b'>' | b'"' | b'\'' | b'`')
                || (c as char).is_whitespace()
            {
                break;
            }
            end += 1;
        }
        if let Some(p) = parse_body(&content[body_start..end]) {
            if seen.insert(p.clone()) {
                out.push(p);
            }
        }
        // 始终前进（body_start 已越过本次 prefix，不会原地复读）
        from = end.max(body_start);
    }
    out
}

/// 解析 token 正文 `type:id` 或 `repo_file:id?ref=..&path=..`。
fn parse_body(body: &str) -> Option<ParsedRef> {
    let (head, query) = match body.split_once('?') {
        Some((h, q)) => (h, Some(q)),
        None => (body, None),
    };
    let (ttype, id_str) = head.split_once(':')?;
    if !is_valid_target_type(ttype) {
        return None;
    }
    let target_id: i64 = id_str.parse().ok()?;

    let mut target_ref = None;
    let mut target_path = None;
    if ttype == TARGET_REPO_FILE {
        let q = query?; // repo_file 必须带查询串
        for kv in q.split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                match k {
                    "ref" => target_ref = Some(percent_decode(v)),
                    "path" => target_path = Some(percent_decode(v)),
                    _ => {}
                }
            }
        }
        target_path.as_ref()?; // 没 path 的 repo_file 视为畸形丢弃
    }
    Some(ParsedRef {
        target_type: ttype.to_string(),
        target_id,
        target_ref,
        target_path,
    })
}

/// 极简 percent-decode（够用于 path：%XX → 字节，+ 保持原样）。非法序列原样保留。
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 幂等同步：把 (source_type, source_id) 的引用集合重建成 content 解析出的集合。
/// 策略：物理删旧行 + 插新集合（跳过自引用），返回"本次新增"的引用（供只对新引用发通知）。
pub async fn sync_references(
    db: &DatabaseConnection,
    org_id: i64,
    project_id: i64,
    source_type: &str,
    source_id: i64,
    content: &str,
) -> anyhow::Result<Vec<ParsedRef>> {
    let parsed = extract_references(content);

    // 旧集合（算新增差集用）
    let old_rows = entity_reference::Entity::find()
        .filter(entity_reference::Column::SourceType.eq(source_type))
        .filter(entity_reference::Column::SourceId.eq(source_id))
        .filter(entity_reference::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    let old_set: HashSet<ParsedRef> = old_rows
        .iter()
        .map(|r| ParsedRef {
            target_type: r.target_type.clone(),
            target_id: r.target_id,
            target_ref: r.target_ref.clone(),
            target_path: r.target_path.clone(),
        })
        .collect();

    // 物理删旧行
    entity_reference::Entity::delete_many()
        .filter(entity_reference::Column::SourceType.eq(source_type))
        .filter(entity_reference::Column::SourceId.eq(source_id))
        .exec(db)
        .await?;

    // 插新集合
    let now = time::now();
    let mut newly: Vec<ParsedRef> = Vec::new();
    for p in &parsed {
        // 跳过自引用（同类型同 id 指向自己）
        if p.target_type == source_type && p.target_id == source_id {
            continue;
        }
        let am = entity_reference::ActiveModel {
            org_id: Set(org_id),
            project_id: Set(project_id),
            source_type: Set(source_type.to_string()),
            source_id: Set(source_id),
            target_type: Set(p.target_type.clone()),
            target_id: Set(p.target_id),
            target_ref: Set(p.target_ref.clone()),
            target_path: Set(p.target_path.clone()),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        am.insert(db).await?;
        if !old_set.contains(p) {
            newly.push(p.clone());
        }
    }
    Ok(newly)
}

/// 取 target 的负责人 user_id + 展示名。target 不存在/已软删/无负责人 → None。
async fn target_owner_and_label(
    db: &DatabaseConnection,
    target_type: &str,
    target_id: i64,
) -> Option<(i64, String)> {
    match target_type {
        TARGET_WORK_ITEM => work_item::Entity::find_by_id(target_id)
            .filter(work_item::Column::DeletedAt.is_null())
            .one(db)
            .await
            .ok()
            .flatten()
            .and_then(|w| w.assignee_id.map(|a| (a, w.key))),
        TARGET_DOCUMENT => document::Entity::find_by_id(target_id)
            .filter(document::Column::DeletedAt.is_null())
            .one(db)
            .await
            .ok()
            .flatten()
            .map(|d| (d.author_id, format!("文档「{}」", d.title))),
        TARGET_DRAWING => drawing::Entity::find_by_id(target_id)
            .filter(drawing::Column::DeletedAt.is_null())
            .one(db)
            .await
            .ok()
            .flatten()
            .map(|d| (d.author_id, d.key)),
        TARGET_DESIGN => design::Entity::find_by_id(target_id)
            .filter(design::Column::DeletedAt.is_null())
            .one(db)
            .await
            .ok()
            .flatten()
            .map(|d| (d.author_id, d.key)),
        // repo_file 无负责人 → 不通知
        _ => None,
    }
}

/// 对 newly 引用目标的负责人发"被引用"通知（排除操作者本人）。fire-and-forget。
pub async fn notify_referenced(
    state: &AppState,
    actor: &CurrentUser,
    project_id: i64,
    source_type: &str,
    source_id: i64,
    source_label: &str,
    newly: &[ParsedRef],
) {
    for p in newly {
        let Some((owner_id, target_label)) =
            target_owner_and_label(&state.db, &p.target_type, p.target_id).await
        else {
            continue;
        };
        if owner_id == actor.id {
            continue;
        }
        let email = lookup_email(&state.db, owner_id).await;
        let payload = serde_json::json!({
            "project_id": project_id,
            "source_type": source_type,
            "source_id": source_id,
            "source_label": source_label,
            "target_type": p.target_type,
            "target_id": p.target_id,
            "actor_id": actor.id,
            "actor_name": actor.username,
        });
        let _ = state
            .notifier
            .emit(
                &state.db,
                owner_id,
                notification::KIND_ITEM_REFERENCED,
                &format!("{} 在 {} 中引用了 {}", actor.username, source_label, target_label),
                Some(source_label),
                payload,
                email.as_deref(),
            )
            .await;
    }
}

/// 便捷封装：sync + notify 一步到位（三处 handler 接入点共用）。
pub async fn sync_and_notify(
    state: &AppState,
    actor: &CurrentUser,
    project_id: i64,
    source_type: &str,
    source_id: i64,
    source_label: &str,
    content: &str,
) {
    match sync_references(&state.db, actor.org_id, project_id, source_type, source_id, content).await
    {
        Ok(newly) => {
            notify_referenced(state, actor, project_id, source_type, source_id, source_label, &newly)
                .await;
        }
        Err(e) => {
            tracing::warn!("sync_references 失败({source_type}#{source_id}): {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(t: &str, id: i64) -> ParsedRef {
        ParsedRef { target_type: t.into(), target_id: id, target_ref: None, target_path: None }
    }

    #[test]
    fn standard_link() {
        assert_eq!(
            extract_references("see [WEB-12](worksy:work_item:123) here"),
            vec![r("work_item", 123)]
        );
    }

    #[test]
    fn multiple_types_keep_order() {
        let c = "[a](worksy:work_item:1) [b](worksy:document:2) [c](worksy:drawing:3) [d](worksy:design:4)";
        assert_eq!(
            extract_references(c),
            vec![r("work_item", 1), r("document", 2), r("drawing", 3), r("design", 4)]
        );
    }

    #[test]
    fn dedup_identical() {
        let c = "[x](worksy:work_item:1) and again [x](worksy:work_item:1)";
        assert_eq!(extract_references(c), vec![r("work_item", 1)]);
    }

    #[test]
    fn bare_token_without_markdown() {
        assert_eq!(extract_references("ref worksy:design:3 end"), vec![r("design", 3)]);
    }

    #[test]
    fn repo_file_with_query() {
        let c = "[main.rs](worksy:repo_file:12?ref=main&path=src%2Fmain.rs)";
        assert_eq!(
            extract_references(c),
            vec![ParsedRef {
                target_type: "repo_file".into(),
                target_id: 12,
                target_ref: Some("main".into()),
                target_path: Some("src/main.rs".into()),
            }]
        );
    }

    #[test]
    fn repo_file_without_path_is_dropped() {
        assert!(extract_references("[x](worksy:repo_file:12?ref=main)").is_empty());
    }

    #[test]
    fn invalid_and_malformed_dropped() {
        assert!(extract_references("worksy:foo:1").is_empty()); // 未知类型
        assert!(extract_references("worksy:user:5").is_empty()); // user 非 target 类型
        assert!(extract_references("worksy:work_item:").is_empty()); // 无 id
        assert!(extract_references("worksy::1").is_empty()); // 无 type
        assert!(extract_references("worksy:work_item:abc").is_empty()); // 非数字 id
        assert!(extract_references("").is_empty());
        assert!(extract_references("no token at all").is_empty());
    }

    #[test]
    fn coexist_with_username_mention() {
        let c = "@alice 看看 [接口规范](worksy:document:9) 这个";
        assert_eq!(extract_references(c), vec![r("document", 9)]);
    }

    #[test]
    fn percent_decode_basic() {
        assert_eq!(percent_decode("src%2Fmain.rs"), "src/main.rs");
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("bad%2"), "bad%2"); // 截断序列原样
    }
}
