use std::process::Stdio;

use tokio::process::Command;

use crate::error::{ApiError, ApiResult};

/// `git merge-tree --write-tree --name-only` 的解析结果。
pub enum MergeTreeOutcome {
    /// clean：stdout 第一行即合并后 toplevel tree OID。
    Clean { tree_oid: String },
    /// conflict：OID 行之后、首个空行之前的每行是冲突路径。
    Conflict { files: Vec<String> },
}

/// 合并身份（从 users 表反查得到的真实 display_name/email + 业务时间）。
pub struct MergeIdentity {
    pub name: String,
    pub email: String,
    /// RFC2822 字符串，git 接受；由 time::now().to_rfc2822() 产出。
    pub date: String,
}

/// 解析 `merge-tree --write-tree --name-only` 的 stdout 文件段。
/// 第一行是 tree OID，跳过；其后到首个空行之间每行是冲突文件路径。
/// 注意：**不可**用「文件列表为空」判 clean —— 必须由 exit code 区分
/// （官方明确警告存在无法用冲突标记表示的冲突类型）。本函数仅在 exit=1 时被调。
pub fn parse_conflict_files(stdout: &str) -> Vec<String> {
    let mut lines = stdout.lines();
    let _ = lines.next(); // 跳过第一行（tree OID）
    let mut files = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            break; // 首个空行终止文件段
        }
        files.push(line.trim().to_string());
    }
    files
}

/// 第一步：冲突试探。clean → Clean{tree_oid}；conflict → Conflict{files}。
pub async fn merge_tree(
    disk_path: &str,
    target_branch: &str,
    source_branch: &str,
) -> ApiResult<MergeTreeOutcome> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("merge-tree")
        .arg("--write-tree")
        .arg("--name-only")
        .arg(format!("refs/heads/{target_branch}"))
        .arg(format!("refs/heads/{source_branch}"))
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git merge-tree: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    match out.status.code() {
        Some(0) => {
            let tree_oid = stdout.lines().next().unwrap_or("").trim().to_string();
            if tree_oid.is_empty() {
                return Err(ApiError::Internal(anyhow::anyhow!(
                    "merge-tree clean 但无 tree OID"
                )));
            }
            Ok(MergeTreeOutcome::Clean { tree_oid })
        }
        Some(1) => Ok(MergeTreeOutcome::Conflict {
            files: parse_conflict_files(&stdout),
        }),
        other => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let snippet: String = stderr.chars().take(512).collect();
            tracing::error!(code = ?other, "git merge-tree failed: {snippet}");
            Err(ApiError::Internal(anyhow::anyhow!("git merge-tree 失败")))
        }
    }
}

/// 读取某 branch 的当前 tip SHA（rev-parse）；分支不存在 → BadRequest。
pub async fn rev_parse(disk_path: &str, branch: &str) -> ApiResult<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("rev-parse")
        .arg(format!("refs/heads/{branch}"))
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git rev-parse: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::error!(
            "git rev-parse {branch} failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::BadRequest(format!("分支不存在: {branch}")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// 第二步：用 merged tree 造双父 merge commit（no-ff），target 为第一父。
/// commit message 用多个 -m 拼段落，不在 Rust 侧写 \n\n；身份用环境变量注入。
#[allow(clippy::too_many_arguments)]
pub async fn commit_tree(
    disk_path: &str,
    merged_tree: &str,
    target_sha: &str,
    source_sha: &str,
    subject: &str,
    body: &str,
    ident: &MergeIdentity,
) -> ApiResult<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("commit-tree")
        .arg(merged_tree)
        .arg("-p")
        .arg(target_sha)
        .arg("-p")
        .arg(source_sha)
        .arg("-m")
        .arg(subject)
        .arg("-m")
        .arg(body)
        .env("GIT_AUTHOR_NAME", &ident.name)
        .env("GIT_AUTHOR_EMAIL", &ident.email)
        .env("GIT_AUTHOR_DATE", &ident.date)
        .env("GIT_COMMITTER_NAME", &ident.name)
        .env("GIT_COMMITTER_EMAIL", &ident.email)
        .env("GIT_COMMITTER_DATE", &ident.date)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git commit-tree: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::error!(
            "git commit-tree failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::Internal(anyhow::anyhow!("git commit-tree 失败")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// squash 合并：用 merged tree 造**单父** commit（parent 仅 target），把源分支改动压成一条提交。
/// 与 commit_tree 的区别仅在父数量（squash 不留 source 为父，故 source 不进 target 历史）。
pub async fn commit_tree_squash(
    disk_path: &str,
    merged_tree: &str,
    target_sha: &str,
    subject: &str,
    body: &str,
    ident: &MergeIdentity,
) -> ApiResult<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("commit-tree")
        .arg(merged_tree)
        .arg("-p")
        .arg(target_sha)
        .arg("-m")
        .arg(subject)
        .arg("-m")
        .arg(body)
        .env("GIT_AUTHOR_NAME", &ident.name)
        .env("GIT_AUTHOR_EMAIL", &ident.email)
        .env("GIT_AUTHOR_DATE", &ident.date)
        .env("GIT_COMMITTER_NAME", &ident.name)
        .env("GIT_COMMITTER_EMAIL", &ident.email)
        .env("GIT_COMMITTER_DATE", &ident.date)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git commit-tree(squash): {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::error!(
            "git commit-tree(squash) failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::Internal(anyhow::anyhow!(
            "git commit-tree(squash) 失败"
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// 第三步：CAS 推进目标分支（带 old-value）；target 已被改动则失败 → Conflict。
pub async fn update_ref_cas(
    disk_path: &str,
    target_branch: &str,
    new_sha: &str,
    old_sha: &str,
) -> ApiResult<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(disk_path)
        .arg("update-ref")
        .arg(format!("refs/heads/{target_branch}"))
        .arg(new_sha)
        .arg(old_sha)
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git update-ref: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        tracing::warn!(
            "update-ref CAS failed: {}",
            stderr.chars().take(512).collect::<String>()
        );
        return Err(ApiError::Conflict("目标分支已变更，请重试合并"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_clean_has_no_files() {
        // clean：仅一行 tree OID（exit=0 路径不会调本函数，这里仅证明解析鲁棒）
        let out = "cb8033a28a859e5330ec022faf94411afe21f692\n";
        assert!(parse_conflict_files(out).is_empty());
    }

    #[test]
    fn parse_conflict_extracts_files_before_blank_line() {
        // conflict：OID 行 + 文件清单 + 空行 + CONFLICT 信息行
        let out = "b3878d186c7549db317c7443e777b085067a2a9e\n\
                   f.txt\n\
                   src/a.rs\n\
                   \n\
                   Auto-merging f.txt\n\
                   CONFLICT (content): Merge conflict in f.txt\n";
        let files = parse_conflict_files(out);
        assert_eq!(files, vec!["f.txt".to_string(), "src/a.rs".to_string()]);
    }

    #[test]
    fn parse_conflict_stops_at_first_blank_line() {
        // 文件段后即使没有 CONFLICT 行也应在空行处停
        let out = "deadbeef\npath/with space.txt\n\n";
        assert_eq!(
            parse_conflict_files(out),
            vec!["path/with space.txt".to_string()]
        );
    }
}
