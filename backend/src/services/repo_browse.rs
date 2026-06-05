//! git2 只读封装：浏览裸仓库的 branches/commits/tree/blob/diff/merge-base。
//! git2::Repository 非 Send/Sync —— 不跨 await 持有、不进 AppState；每请求 open 现用现 drop，
//! 阻塞调用统一包进 tokio::task::spawn_blocking。
//! M4（PR commits/累积 diff）与 M5（合并 plumbing）复用本模块的 pub 符号：
//!   CommitSummary / CommitSummary::from_commit / FileDiff / build_file_diffs /
//!   list_branches / list_commits / commit_detail / get_tree / get_blob。
use chrono::{DateTime, FixedOffset, TimeZone};
use serde::Serialize;

/// blob 文本渲染上限：超过则只给下载链接（4.2.5 约定 5 MB）。
pub const MAX_BLOB_BYTES: u64 = 5 * 1024 * 1024;
/// 单文件 diff 行数上限：超过截断标记 truncated（4.2.3 约定 2000 行）。
pub const MAX_DIFF_LINES: usize = 2000;
/// commit 列表分页固定每页条数。
pub const PER_PAGE: usize = 30;

/// git2 DiffDelta::status() → 单字母状态。A 新增 / M 修改 / D 删除 / R 重命名 / C 复制 / 其它回退 'M'。
pub fn delta_status_char(status: git2::Delta) -> &'static str {
    match status {
        git2::Delta::Added => "A",
        git2::Delta::Deleted => "D",
        git2::Delta::Renamed => "R",
        git2::Delta::Copied => "C",
        git2::Delta::Modified | git2::Delta::Typechange => "M",
        _ => "M",
    }
}

/// commit epoch 秒（UTC）→ +08:00 展示口径 RFC3339（产品选择：丢弃提交原始 offset，见 spec 4.2.2）。
pub fn commit_time_to_shanghai_rfc3339(epoch_secs: i64) -> String {
    let offset = FixedOffset::east_opt(8 * 3600).expect("static offset");
    let dt: DateTime<FixedOffset> = offset
        .timestamp_opt(epoch_secs, 0)
        .single()
        .unwrap_or_else(|| offset.timestamp_opt(0, 0).single().expect("epoch 0"));
    dt.to_rfc3339()
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct CommitSummary {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub summary: String,
    pub author_name: String,
    pub author_email: String,
    pub committed_at: String,
    pub parent_count: usize,
}

impl CommitSummary {
    /// 从 git2::Commit 构造摘要（M4 PR commits 复用此关联方法）。
    pub fn from_commit(commit: &git2::Commit) -> Self {
        let author = commit.author();
        let sha = commit.id().to_string();
        CommitSummary {
            short_sha: sha.chars().take(7).collect(),
            sha,
            message: commit.message().unwrap_or("").to_string(),
            summary: commit.summary().unwrap_or("").to_string(),
            author_name: author.name().unwrap_or("").to_string(),
            author_email: author.email().unwrap_or("").to_string(),
            committed_at: commit_time_to_shanghai_rfc3339(commit.time().seconds()),
            parent_count: commit.parent_count(),
        }
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct BranchItem {
    pub name: String,
    pub is_default: bool,
    pub target_sha: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct TreeEntry {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String, // "dir" | "file"
    pub oid: String,
    pub mode: i32,
}

#[derive(Debug, Serialize, Clone)]
pub struct DiffLine {
    pub origin: String, // "+" / "-" / " "
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub content: String,
}

#[derive(Debug, Serialize, Clone, Default)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Serialize, Clone)]
pub struct FileDiff {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: String,
    pub is_binary: bool,
    pub truncated: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Serialize, Clone)]
pub struct DiffStats {
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

#[derive(Debug, Serialize)]
pub struct CommitPage {
    pub r#ref: String,
    pub page: usize,
    pub per_page: usize,
    pub has_more: bool,
    pub commits: Vec<CommitSummary>,
}

pub fn list_branches(disk_path: &str, default_branch: &str) -> Result<Vec<BranchItem>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let mut out = Vec::new();
    for b in repo.branches(Some(git2::BranchType::Local))? {
        let (branch, _) = b?;
        let name = branch.name()?.unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let target_sha = branch.get().target().map(|o| o.to_string());
        out.push(BranchItem {
            is_default: name == default_branch,
            name,
            target_sha,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn list_commits(disk_path: &str, r#ref: &str, page: usize) -> Result<CommitPage, git2::Error> {
    let page = page.max(1);
    let repo = git2::Repository::open(disk_path)?;
    // 空仓库 / ref 不存在：返回空页（不报错，4.2.x 约定）
    let start = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c.id(),
        Err(_) => {
            return Ok(CommitPage {
                r#ref: r#ref.to_string(),
                page,
                per_page: PER_PAGE,
                has_more: false,
                commits: Vec::new(),
            });
        }
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(start)?;
    let skip = (page - 1) * PER_PAGE;
    let mut commits = Vec::with_capacity(PER_PAGE);
    let mut has_more = false;
    for (i, oid) in walk.enumerate() {
        if i < skip {
            continue;
        }
        if commits.len() == PER_PAGE {
            has_more = true; // 多探一条判 has_more
            break;
        }
        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        commits.push(CommitSummary::from_commit(&commit));
    }
    Ok(CommitPage {
        r#ref: r#ref.to_string(),
        page,
        per_page: PER_PAGE,
        has_more,
        commits,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_status_maps() {
        assert_eq!(delta_status_char(git2::Delta::Added), "A");
        assert_eq!(delta_status_char(git2::Delta::Deleted), "D");
        assert_eq!(delta_status_char(git2::Delta::Modified), "M");
        assert_eq!(delta_status_char(git2::Delta::Renamed), "R");
        // 未列举的 delta 回退为 M
        assert_eq!(delta_status_char(git2::Delta::Untracked), "M");
    }

    #[test]
    fn commit_time_shanghai_offset() {
        // 0 epoch → 1970-01-01T08:00:00+08:00
        assert_eq!(
            commit_time_to_shanghai_rfc3339(0),
            "1970-01-01T08:00:00+08:00"
        );
        // 一个固定时间点：2021-01-01T00:00:00Z = 2021-01-01T08:00:00+08:00
        assert_eq!(
            commit_time_to_shanghai_rfc3339(1609459200),
            "2021-01-01T08:00:00+08:00"
        );
    }

    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// 建一个临时裸仓库，并用真实 git 命令塞入若干提交。返回 (TempDir 守卫, 裸仓库目录)。
    /// 通过 clone 出工作区→提交→push 回裸仓库，避免手搓对象。
    fn fixture_bare_repo(commits: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(tmp.path(), &["init", "--bare", "--initial-branch=main", bare.to_str().unwrap()]);
        run_git(tmp.path(), &["clone", bare.to_str().unwrap(), work.to_str().unwrap()]);
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        for (i, msg) in commits.iter().enumerate() {
            std::fs::write(work.join(format!("f{i}.txt")), format!("content {i}\n")).unwrap();
            run_git(&work, &["add", "."]);
            run_git(&work, &["commit", "-m", msg]);
        }
        run_git(&work, &["push", "origin", "main"]);
        (tmp, bare)
    }

    fn run_git(cwd: &Path, args: &[&str]) {
        let out = Command::new("git").current_dir(cwd).args(args).output().expect("spawn git");
        assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn branches_lists_main_as_default() {
        let (_tmp, bare) = fixture_bare_repo(&["init commit"]);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("branches");
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "main");
        assert!(branches[0].is_default);
        assert!(branches[0].target_sha.as_ref().map(|s| s.len() == 40).unwrap_or(false));
    }

    #[test]
    fn commits_paginated_with_has_more() {
        let msgs: Vec<String> = (0..35).map(|i| format!("commit {i}")).collect();
        let refs: Vec<&str> = msgs.iter().map(|s| s.as_str()).collect();
        let (_tmp, bare) = fixture_bare_repo(&refs);
        let p1 = list_commits(bare.to_str().unwrap(), "main", 1).expect("page1");
        assert_eq!(p1.commits.len(), PER_PAGE);
        assert!(p1.has_more);
        assert_eq!(p1.commits[0].summary, "commit 34"); // 时间倒序，最新在前
        let p2 = list_commits(bare.to_str().unwrap(), "main", 2).expect("page2");
        assert_eq!(p2.commits.len(), 35 - PER_PAGE);
        assert!(!p2.has_more);
    }

    #[test]
    fn commits_empty_repo_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("empty.git");
        run_git(tmp.path(), &["init", "--bare", "--initial-branch=main", bare.to_str().unwrap()]);
        // 空仓库：revparse 失败应被吞为空列表，不报错
        let page = list_commits(bare.to_str().unwrap(), "main", 1).expect("empty ok");
        assert!(page.commits.is_empty());
        assert!(!page.has_more);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("empty branches");
        assert!(branches.is_empty());
    }
}
