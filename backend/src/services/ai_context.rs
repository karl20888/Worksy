//! AI 对话的业务上下文注入：把用户 @ 引用的项目实体正文拼成隐藏上下文块喂给模型。
//!
//! 与 OpenPencil 侧（apps/openpencil/.../worksy/references.ts）保持同样的
//! 8k/12k 预算与 ‹worksy-ctx› 包裹标记，但拼装放在后端——admin 走
//! "前端 → Worksy 后端 → LLM"，正文不必绕经浏览器，可见性判断也不该交给前端。

/// 单条引用允许占用的字符数：一篇长文档不能把整个预算吃光。
const PER_REF_LIMIT: usize = 8_000;
/// 所有引用合计的字符预算：连同历史消息一起要塞进上下文窗口。
const TOTAL_LIMIT: usize = 12_000;

/// 上下文块的包裹标记：模型据此区分"用户附的资料"与"用户说的话"。
const CTX_OPEN: &str = "‹worksy-ctx›";
const CTX_CLOSE: &str = "‹/worksy-ctx›";

/// 把（标签, 正文）列表拼成一个受预算约束的上下文块。
/// 单条超长截断，总预算耗尽后丢弃剩余条目并注明，避免请求体无声膨胀。
pub fn assemble_context(items: &[(String, String)], per_limit: usize, total_limit: usize) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut body = String::new();
    let mut used = 0usize;
    let mut dropped = 0usize;

    for (label, content) in items {
        // 按字符计量：中文一个字三字节，用字节数算等于把预算砍到三分之一
        let chars: Vec<char> = content.chars().collect();
        let (text, truncated) = if chars.len() > per_limit {
            (chars[..per_limit].iter().collect::<String>(), true)
        } else {
            (content.clone(), false)
        };
        let cost = text.chars().count();
        if used + cost > total_limit {
            dropped += 1;
            continue;
        }
        used += cost;
        body.push_str(&format!("\n## {label}\n{text}"));
        if truncated {
            body.push_str("\n（内容过长，已截断）");
        }
    }

    if body.is_empty() {
        return String::new();
    }
    if dropped > 0 {
        // 不声明就等于让模型以为资料是完整的，它会据此下断言
        body.push_str(&format!("\n\n（另有 {dropped} 项引用因篇幅省略）"));
    }
    format!("{CTX_OPEN}\n以下是用户附带的项目资料，回答时以此为准：\n{body}\n{CTX_CLOSE}")
}

/// 按默认预算拼装。
pub fn build_context_block(items: &[(String, String)]) -> String {
    assemble_context(items, PER_REF_LIMIT, TOTAL_LIMIT)
}

/// 解析 "work_item:12" 这类 token。非法/未知类型返回 None 而不是报错——
/// 用户可能引用了已删除的东西，不该因此让整轮对话失败。
fn parse_ref(token: &str) -> Option<(String, i64)> {
    let (tt, ids) = token.trim().split_once(':')?;
    let id = ids.trim().parse::<i64>().ok()?;
    Some((tt.trim().to_string(), id))
}

/// 取引用实体的正文。只认属于 `project_id` 的实体：会话绑哪个项目，
/// 就只能读哪个项目的资料，避免拿别处的 id 来套。
pub async fn load_ref_bodies(
    db: &sea_orm::DatabaseConnection,
    project_id: i64,
    refs: &[String],
) -> Vec<(String, String)> {
    use crate::entity::{document, work_item};
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

    let mut out = Vec::new();
    for token in refs {
        let Some((tt, id)) = parse_ref(token) else {
            continue;
        };
        match tt.as_str() {
            "work_item" => {
                let found = work_item::Entity::find_by_id(id)
                    .filter(work_item::Column::ProjectId.eq(project_id))
                    .filter(work_item::Column::DeletedAt.is_null())
                    .one(db)
                    .await
                    .ok()
                    .flatten();
                if let Some(w) = found {
                    let mut body = String::new();
                    if let Some(d) = w.description.as_deref().filter(|s| !s.trim().is_empty()) {
                        body.push_str(d);
                    }
                    if let Some(ac) = w
                        .acceptance_criteria
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        body.push_str("\n\n验收标准：\n");
                        body.push_str(ac);
                    }
                    out.push((format!("{} #{} {}", w.r#type, w.id, w.title), body));
                }
            }
            "document" => {
                let found = document::Entity::find_by_id(id)
                    .filter(document::Column::ProjectId.eq(project_id))
                    .filter(document::Column::DeletedAt.is_null())
                    .one(db)
                    .await
                    .ok()
                    .flatten();
                if let Some(d) = found {
                    out.push((
                        format!("文档 #{} {}", d.id, d.title),
                        d.content.unwrap_or_default(),
                    ));
                }
            }
            // 画板/设计是二进制画布，喂正文没有意义；repo_file 走的是另一套取数，暂不支持
            _ => continue,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, body: &str) -> (String, String) {
        (label.to_string(), body.to_string())
    }

    #[test]
    fn parses_valid_ref_token() {
        assert_eq!(parse_ref("work_item:12"), Some(("work_item".into(), 12)));
        assert_eq!(parse_ref("  document : 5 "), Some(("document".into(), 5)));
    }

    #[test]
    fn rejects_malformed_ref_token() {
        // 用户可能引用了已删的东西或手改了参数，这些都不该让整轮对话崩掉
        assert_eq!(parse_ref("work_item"), None);
        assert_eq!(parse_ref("work_item:abc"), None);
        assert_eq!(parse_ref(""), None);
        assert_eq!(parse_ref(":"), None);
    }

    #[test]
    fn empty_items_produce_no_block() {
        assert_eq!(build_context_block(&[]), "");
    }

    #[test]
    fn wraps_items_in_context_markers() {
        let got = build_context_block(&[item("需求 #12 登录", "支持手机号登录")]);
        assert!(got.starts_with(CTX_OPEN), "必须带开始标记，实际: {got}");
        assert!(got.trim_end().ends_with(CTX_CLOSE), "必须带结束标记");
        assert!(got.contains("需求 #12 登录"));
        assert!(got.contains("支持手机号登录"));
    }

    #[test]
    fn truncates_single_oversized_item() {
        let long = "正".repeat(20_000);
        let got = assemble_context(&[item("长文档", &long)], 100, 10_000);
        assert!(
            got.chars().count() < 500,
            "单条必须被截断，实际 {} 字",
            got.chars().count()
        );
        assert!(got.contains("已截断"), "截断要让模型知道内容不完整");
    }

    #[test]
    fn drops_items_beyond_total_budget() {
        let items = vec![
            item("A", &"甲".repeat(80)),
            item("B", &"乙".repeat(80)),
            item("C", &"丙".repeat(80)),
        ];
        let got = assemble_context(&items, 8_000, 100);
        assert!(got.contains('甲'), "预算内的第一条要保留");
        assert!(!got.contains('丙'), "超出总预算的条目必须丢弃");
        assert!(got.contains("省略"), "丢弃了内容就要说明，否则模型以为资料是全的");
    }

    #[test]
    fn budget_counts_characters_not_bytes() {
        // 中文按字符算：若误用字节数，同样的预算只能装三分之一内容
        let items = vec![item("中文", &"字".repeat(50))];
        let got = assemble_context(&items, 8_000, 60);
        assert!(
            got.contains(&"字".repeat(50)),
            "50 个中文字符应完整装进 60 字符预算"
        );
    }
}
