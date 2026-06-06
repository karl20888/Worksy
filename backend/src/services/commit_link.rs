use sea_orm::DatabaseConnection;

/// 从一条 commit message 里抽取工作项 key（形如 `ABC-123`）。
/// 规则：大写字母前缀(2-6) + '-' + 数字。去重保序。M1 即实现并单测；M3/M5 复用。
pub fn extract_keys(msg: &str) -> Vec<String> {
    use once_cell::sync::Lazy;
    use regex::Regex;
    static RE: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"\b([A-Z]{2,6}-\d+)\b").expect("valid regex"));
    let mut seen: Vec<String> = Vec::new();
    for cap in RE.captures_iter(msg) {
        let k = cap[1].to_string();
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    seen
}

/// 关联单条 commit 到其 message 里提到的工作项（写 commit_links 表）。
/// **契约 C4：签名钉死，org 在前 project 在后。** M1 为骨架（no-op，返回空）；
/// M3 填实现：解析 key → 校验 key 属于本 repo.project → upsert commit_links → 返回命中的 work_item id 列表。
pub async fn link_one_commit(
    _db: &DatabaseConnection,
    _repo_id: i64,
    _repo_org_id: i64,
    _repo_project_id: i64,
    _sha: &str,
    _msg: &str,
) -> anyhow::Result<Vec<i64>> {
    // M3 实现：见 commit_links 表写入 + review_status 联动。
    Ok(Vec::new())
}

/// push 钩子入口：对比 push 前后受影响分支 ref，对新带入的 commit 逐个调 link_one_commit。
/// **契约 C7：由 git_http receive-pack 在子进程成功退出后 fire-and-forget 调用。**
/// M1 为骨架：仅记录前后 ref 差异日志，不解析提交（git2 revwalk + link 由 M3 填）。
pub async fn link_commits_for_push(
    _db: &DatabaseConnection,
    repo_id: i64,
    _repo_org_id: i64,
    _repo_project_id: i64,
    old_refs: Vec<(String, String)>,
    new_refs: Vec<(String, String)>,
) -> anyhow::Result<()> {
    // M1：只对比并打日志，证明钩子点已通；M3 在此 revwalk old..new 拿 commit 列表逐个 link_one_commit。
    let changed: Vec<&(String, String)> = new_refs
        .iter()
        .filter(|(name, new_sha)| {
            old_refs
                .iter()
                .find(|(on, _)| on == name)
                .map(|(_, old_sha)| old_sha != new_sha)
                .unwrap_or(true) // 新分支
        })
        .collect();
    tracing::info!(
        "push 钩子(repo={repo_id})：受影响分支 {} 个 — {:?}（M3 将解析提交）",
        changed.len(),
        changed.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_keys_basic() {
        assert_eq!(extract_keys("fix login [ABC-123]"), vec!["ABC-123"]);
        assert_eq!(
            extract_keys("ABC-1 and DEF-22 and ABC-1 again"),
            vec!["ABC-1", "DEF-22"]
        );
        assert!(extract_keys("no key here").is_empty());
        assert!(extract_keys("lowercase abc-1 ignored").is_empty());
    }

    #[test]
    fn parse_commit_keys() {
        // 基本命中 + 多 key 去重保序
        assert_eq!(
            extract_keys("FE-12 fix login; also relates FE-12 and BE-3"),
            vec!["FE-12".to_string(), "BE-3".to_string()]
        );
        // 无 key
        assert_eq!(extract_keys("just a normal commit"), Vec::<String>::new());
        // 小写不中
        assert_eq!(extract_keys("fe-12 lowercase"), Vec::<String>::new());
        // 1 位字母不中、7 位字母不中
        assert_eq!(extract_keys("A-1 and ABCDEFG-1 boundary"), Vec::<String>::new());
        // '-' 后非数字不中
        assert_eq!(extract_keys("FE-x not a key"), Vec::<String>::new());
        // 边界：2 位与 6 位字母都中
        assert_eq!(
            extract_keys("AB-1 and ABCDEF-99 ok"),
            vec!["AB-1".to_string(), "ABCDEF-99".to_string()]
        );
        // 方括号包裹（GitLab 风格）也能命中
        assert_eq!(extract_keys("[MSG-1] body"), vec!["MSG-1".to_string()]);
    }
}
