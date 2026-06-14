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
    /// 解析后的 Worksy 用户（git 邮箱→用户），由 handler 层 enrich；纯 git2 构造时为 None。
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
    /// 与首父的 +/- 统计（仅 list_commits 填充，PR commits/file_history 为 None）。
    pub stats: Option<DiffStats>,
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
            author_user: None,
            stats: None,
        }
    }
}

/// 提交与首父的 +/- 统计（首提交对空树）；异常返回 None 不阻断列表。
fn commit_diff_stats(repo: &git2::Repository, commit: &git2::Commit) -> Option<DiffStats> {
    let tree = commit.tree().ok()?;
    let parent = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let diff = repo
        .diff_tree_to_tree(parent.as_ref(), Some(&tree), None)
        .ok()?;
    let s = diff.stats().ok()?;
    Some(DiffStats {
        files_changed: s.files_changed(),
        insertions: s.insertions(),
        deletions: s.deletions(),
    })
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

#[derive(Debug, Serialize, Clone, PartialEq)]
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

pub fn list_branches(
    disk_path: &str,
    default_branch: &str,
) -> Result<Vec<BranchItem>, git2::Error> {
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
        let mut cs = CommitSummary::from_commit(&commit);
        cs.stats = commit_diff_stats(&repo, &commit);
        commits.push(cs);
    }
    Ok(CommitPage {
        r#ref: r#ref.to_string(),
        page,
        per_page: PER_PAGE,
        has_more,
        commits,
    })
}

#[derive(Debug, Serialize)]
pub struct CommitDetail {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author_name: String,
    pub author_email: String,
    pub committed_at: String,
    pub parents: Vec<String>,
    pub stats: DiffStats,
    pub files: Vec<FileDiff>,
    /// 解析后的 Worksy 用户（git 邮箱→用户），由 handler 层 enrich。
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
}

#[derive(Debug, Serialize)]
pub struct BlobContent {
    pub path: String,
    pub size: u64,
    pub is_binary: bool,
    pub too_large: bool,
    pub content: Option<String>,
}

/// 把 git2 Diff 收集为结构化 files[]（hunk/line），含二进制 / 超行截断。
/// pub：M4 的 PR 累积 diff（merge-base→head）复用本函数。
pub fn build_file_diffs(diff: &git2::Diff) -> Result<Vec<FileDiff>, git2::Error> {
    use std::cell::RefCell;
    use std::rc::Rc;
    let files: Rc<RefCell<Vec<FileDiff>>> = Rc::new(RefCell::new(Vec::new()));
    let f_file = files.clone();
    let f_bin = files.clone();
    let f_hunk = files.clone();
    let f_line = files.clone();
    diff.foreach(
        &mut |delta, _| {
            let is_binary = delta.flags().contains(git2::DiffFlags::BINARY);
            f_file.borrow_mut().push(FileDiff {
                old_path: delta
                    .old_file()
                    .path()
                    .map(|p| p.to_string_lossy().into_owned()),
                new_path: delta
                    .new_file()
                    .path()
                    .map(|p| p.to_string_lossy().into_owned()),
                status: delta_status_char(delta.status()).to_string(),
                is_binary,
                truncated: false,
                hunks: Vec::new(),
            });
            true
        },
        Some(&mut |_delta, _binary| {
            if let Some(f) = f_bin.borrow_mut().last_mut() {
                f.is_binary = true;
            }
            true
        }),
        Some(&mut |_delta, hunk| {
            if let Some(f) = f_hunk.borrow_mut().last_mut() {
                if f.is_binary {
                    return true;
                }
                let header = String::from_utf8_lossy(hunk.header()).into_owned();
                f.hunks.push(DiffHunk {
                    header: header.trim_end().to_string(),
                    lines: Vec::new(),
                });
            }
            true
        }),
        Some(&mut |_delta, _hunk, line| {
            let mut guard = f_line.borrow_mut();
            if let Some(f) = guard.last_mut() {
                if f.is_binary || f.truncated {
                    return true;
                }
                let total: usize = f.hunks.iter().map(|h| h.lines.len()).sum();
                if total >= MAX_DIFF_LINES {
                    f.truncated = true;
                    return true;
                }
                let origin = match line.origin() {
                    '+' | '>' => "+",
                    '-' | '<' => "-",
                    _ => " ",
                };
                if let Some(h) = f.hunks.last_mut() {
                    h.lines.push(DiffLine {
                        origin: origin.to_string(),
                        old_lineno: line.old_lineno(),
                        new_lineno: line.new_lineno(),
                        content: String::from_utf8_lossy(line.content())
                            .trim_end_matches('\n')
                            .to_string(),
                    });
                }
            }
            true
        }),
    )?;
    // 必须先 drop 四个 clone，Rc 引用计数才能降到 1，try_unwrap 才能成功
    drop(f_file);
    drop(f_bin);
    drop(f_hunk);
    drop(f_line);
    Ok(Rc::try_unwrap(files)
        .map(|c| c.into_inner())
        .unwrap_or_default())
}

pub fn commit_detail(disk_path: &str, sha: &str) -> Result<CommitDetail, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let oid = git2::Oid::from_str(sha).or_else(|_| repo.revparse_single(sha).map(|o| o.id()))?;
    let commit = repo.find_commit(oid)?;
    let this_tree = commit.tree()?;
    let parent_tree = if commit.parent_count() > 0 {
        Some(commit.parent(0)?.tree()?)
    } else {
        None
    };
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&this_tree), Some(&mut opts))?;
    let s = diff.stats()?;
    let files = build_file_diffs(&diff)?;
    let author = commit.author();
    let sha_full = commit.id().to_string();
    Ok(CommitDetail {
        short_sha: sha_full.chars().take(7).collect(),
        sha: sha_full,
        message: commit.message().unwrap_or("").to_string(),
        author_name: author.name().unwrap_or("").to_string(),
        author_email: author.email().unwrap_or("").to_string(),
        committed_at: commit_time_to_shanghai_rfc3339(commit.time().seconds()),
        parents: commit.parent_ids().map(|o| o.to_string()).collect(),
        stats: DiffStats {
            files_changed: s.files_changed(),
            insertions: s.insertions(),
            deletions: s.deletions(),
        },
        files,
        author_user: None,
    })
}

#[derive(Debug, Serialize)]
pub struct CompareResult {
    pub base: String,
    pub head: String,
    pub merge_base_sha: String,
    pub stats: DiffStats,
    pub files: Vec<FileDiff>,
}

/// 比较任意两点 base..head（默认三点：merge_base(base,head) → head；无共同祖先回退两点 base → head）。
/// base/head 可为分支/tag/sha（revparse_single）。
pub fn compare(disk_path: &str, base: &str, head: &str) -> Result<CompareResult, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let base_commit = repo.revparse_single(base)?.peel_to_commit()?;
    let head_commit = repo.revparse_single(head)?.peel_to_commit()?;
    // 三点：以 merge_base 为左侧；无共同祖先时回退两点（直接用 base 树）
    let (left_tree, mb_sha) = match repo.merge_base(base_commit.id(), head_commit.id()) {
        Ok(mb) => (repo.find_commit(mb)?.tree()?, mb.to_string()),
        Err(_) => (base_commit.tree()?, base_commit.id().to_string()),
    };
    let head_tree = head_commit.tree()?;
    let mut opts = git2::DiffOptions::new();
    opts.context_lines(3);
    let diff = repo.diff_tree_to_tree(Some(&left_tree), Some(&head_tree), Some(&mut opts))?;
    let s = diff.stats()?;
    let files = build_file_diffs(&diff)?;
    Ok(CompareResult {
        base: base.to_string(),
        head: head.to_string(),
        merge_base_sha: mb_sha,
        stats: DiffStats {
            files_changed: s.files_changed(),
            insertions: s.insertions(),
            deletions: s.deletions(),
        },
        files,
    })
}

pub fn get_tree(disk_path: &str, r#ref: &str, path: &str) -> Result<Vec<TreeEntry>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let root = commit.tree()?;
    let tree = if path.trim().is_empty() {
        root
    } else {
        let entry = root.get_path(std::path::Path::new(path))?;
        repo.find_tree(entry.id())?
    };
    let prefix = if path.trim().is_empty() {
        String::new()
    } else {
        format!("{}/", path.trim_end_matches('/'))
    };
    let mut out = Vec::new();
    for e in tree.iter() {
        let name = e.name().unwrap_or("").to_string();
        let is_dir = matches!(e.kind(), Some(git2::ObjectType::Tree));
        out.push(TreeEntry {
            path: format!("{}{}", prefix, name),
            name,
            kind: if is_dir { "dir".into() } else { "file".into() },
            oid: e.id().to_string(),
            mode: e.filemode(),
        });
    }
    out.sort_by(|a, b| match (a.kind.as_str(), b.kind.as_str()) {
        ("dir", "file") => std::cmp::Ordering::Less,
        ("file", "dir") => std::cmp::Ordering::Greater,
        _ => a.name.cmp(&b.name),
    });
    Ok(out)
}

/// 单个 tree entry 的"最后改动它的提交"（author_user 由 handler enrich）。
#[derive(Debug, Serialize, Clone)]
pub struct EntryLastCommit {
    pub short_sha: String,
    pub summary: String,
    pub committed_at: String,
    pub author_name: String,
    pub author_email: String,
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
}

impl EntryLastCommit {
    fn from_commit(c: &git2::Commit) -> Self {
        let a = c.author();
        let sha = c.id().to_string();
        EntryLastCommit {
            short_sha: sha.chars().take(7).collect(),
            summary: c.summary().unwrap_or("").to_string(),
            committed_at: commit_time_to_shanghai_rfc3339(c.time().seconds()),
            author_name: a.name().unwrap_or("").to_string(),
            author_email: a.email().unwrap_or("").to_string(),
            author_user: None,
        }
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct TreeEntryRich {
    pub name: String,
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub oid: String,
    pub mode: i32,
    pub last_commit: Option<EntryLastCommit>,
}

/// tree_with_last_commits 的 revwalk 上限：扫满即停，未解析的 entry last_commit=None。
pub const TREE_LASTCOMMIT_SCAN_LIMIT: usize = 2000;
/// commit 计数上限：超过显示 "N+"，避免超大仓库 revwalk 跑满。
pub const COMMIT_COUNT_CAP: usize = 10_000;

#[derive(Debug, Serialize)]
pub struct RepoOverview {
    pub branch_count: usize,
    pub tag_count: usize,
    pub commit_count: usize,
    pub commit_count_capped: bool,
    pub last_commit: Option<EntryLastCommit>,
}

#[derive(Debug, Serialize, Clone)]
pub struct LanguageStat {
    pub lang: String,
    pub bytes: u64,
    pub percent: f64,
}

/// 语言统计扫描文件上限。
pub const LANG_SCAN_FILE_CAP: usize = 10_000;

/// 扩展名 → 语言名（linguist-lite，覆盖常见语言）。
fn ext_to_lang(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "rs" => "Rust",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "vue" => "Vue",
        "py" => "Python",
        "go" => "Go",
        "java" => "Java",
        "rb" => "Ruby",
        "php" => "PHP",
        "c" | "h" => "C",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" => "C++",
        "cs" => "C#",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "scala" => "Scala",
        "css" | "scss" | "sass" | "less" => "CSS",
        "html" | "htm" => "HTML",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "md" | "markdown" => "Markdown",
        "sh" | "bash" | "zsh" => "Shell",
        "sql" => "SQL",
        "xml" => "XML",
        _ => return None,
    })
}

/// 仓库语言占比（按 blob 字节聚合，文本文件）。空仓返回空。
pub fn language_stats(disk_path: &str, r#ref: &str) -> Result<Vec<LanguageStat>, git2::Error> {
    use std::collections::HashMap;
    let repo = git2::Repository::open(disk_path)?;
    let commit = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c,
        Err(_) => return Ok(Vec::new()),
    };
    let tree = commit.tree()?;
    // 先收集 (name, oid)，再查 blob 体积（避免 walk 闭包里借用 repo）
    let mut files: Vec<(String, git2::Oid)> = Vec::new();
    tree.walk(git2::TreeWalkMode::PreOrder, |_root, entry| {
        if entry.kind() == Some(git2::ObjectType::Blob) {
            if files.len() >= LANG_SCAN_FILE_CAP {
                return git2::TreeWalkResult::Abort;
            }
            files.push((entry.name().unwrap_or("").to_string(), entry.id()));
        }
        git2::TreeWalkResult::Ok
    })?;

    let mut by_lang: HashMap<&'static str, u64> = HashMap::new();
    for (name, oid) in files {
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let lang = if name.eq_ignore_ascii_case("dockerfile") {
            Some("Dockerfile")
        } else {
            ext_to_lang(&ext)
        };
        if let Some(l) = lang {
            if let Ok(b) = repo.find_blob(oid) {
                if !b.is_binary() {
                    *by_lang.entry(l).or_insert(0) += b.size() as u64;
                }
            }
        }
    }
    let total: u64 = by_lang.values().sum();
    let mut out: Vec<LanguageStat> = by_lang
        .into_iter()
        .map(|(lang, bytes)| LanguageStat {
            lang: lang.to_string(),
            bytes,
            percent: if total > 0 {
                bytes as f64 * 100.0 / total as f64
            } else {
                0.0
            },
        })
        .collect();
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    Ok(out)
}

#[derive(Debug, Serialize, Clone)]
pub struct Contributor {
    pub author_name: String,
    /// 暴露 git 邮箱（前端按它做稳定 key；与 EntryLastCommit 口径一致——git 邮箱本就在历史里公开）
    pub author_email: String,
    pub author_user: Option<crate::services::git_identity::ResolvedUser>,
    pub commits: usize,
}

/// 仓库贡献者（按 author 邮箱聚合提交数，降序）。author_user 由 handler enrich。空仓返回空。
pub fn contributors(
    disk_path: &str,
    default_branch: &str,
) -> Result<Vec<Contributor>, git2::Error> {
    use std::collections::HashMap;
    let repo = git2::Repository::open(disk_path)?;
    let tip = match repo
        .revparse_single(default_branch)
        .and_then(|o| o.peel_to_commit())
    {
        Ok(c) => c,
        Err(_) => return Ok(Vec::new()),
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(tip.id())?;
    // email → (代表名, 次数)
    let mut agg: HashMap<String, (String, usize)> = HashMap::new();
    let mut scanned = 0usize;
    for oid in walk {
        if scanned >= COMMIT_COUNT_CAP {
            break;
        }
        scanned += 1;
        let oid = oid?;
        let c = repo.find_commit(oid)?;
        let a = c.author();
        let email = crate::services::git_identity::email_key(a.email().unwrap_or(""));
        let name = a.name().unwrap_or("").to_string();
        let e = agg.entry(email).or_insert((name, 0));
        e.1 += 1;
    }
    let mut out: Vec<Contributor> = agg
        .into_iter()
        .map(|(email, (name, commits))| Contributor {
            author_name: name,
            author_email: email,
            author_user: None,
            commits,
        })
        .collect();
    out.sort_by(|a, b| b.commits.cmp(&a.commits));
    Ok(out)
}

/// 单次开仓内算 (target, source) 的提交数（target..source）。
fn count_between_in_repo(repo: &git2::Repository, target: &str, source: &str) -> Option<usize> {
    let s = repo
        .revparse_single(source)
        .and_then(|o| o.peel_to_commit())
        .ok()?;
    let mut walk = repo.revwalk().ok()?;
    walk.push(s.id()).ok()?;
    if let Ok(t) = repo
        .revparse_single(target)
        .and_then(|o| o.peel_to_commit())
    {
        let _ = walk.hide(t.id());
    }
    Some(walk.count())
}

/// 批量算多个 (target, source) 的提交数，复用单次开仓（避免每 PR 重开 Repository）。
/// 仓库打不开时返回等长 None 向量。
pub fn count_commits_between_batch(
    disk_path: &str,
    pairs: &[(String, String)],
) -> Vec<Option<usize>> {
    let repo = match git2::Repository::open(disk_path) {
        Ok(r) => r,
        Err(_) => return vec![None; pairs.len()],
    };
    pairs
        .iter()
        .map(|(target, source)| count_between_in_repo(&repo, target, source))
        .collect()
}

/// 仅取默认分支最后提交（仓库列表卡片用，比 repo_overview 轻，不做 revwalk 计数）。
/// 打不开/空仓返回 None（不报错，列表不因单仓异常整体失败）。
pub fn repo_last_commit(disk_path: &str, default_branch: &str) -> Option<EntryLastCommit> {
    let repo = git2::Repository::open(disk_path).ok()?;
    let c = repo
        .revparse_single(default_branch)
        .and_then(|o| o.peel_to_commit())
        .ok()?;
    Some(EntryLastCommit::from_commit(&c))
}

/// 仓库概览统计（分支/标签/提交数 + 默认分支最后提交）。last_commit.author_user 由 handler enrich。
pub fn repo_overview(disk_path: &str, default_branch: &str) -> Result<RepoOverview, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let branch_count = repo
        .branches(Some(git2::BranchType::Local))
        .map(|it| it.count())
        .unwrap_or(0);
    let tag_count = repo.tag_names(None).map(|n| n.len()).unwrap_or(0);

    // 默认分支 tip + revwalk 计数（封顶）
    let tip = repo
        .revparse_single(default_branch)
        .and_then(|o| o.peel_to_commit())
        .ok();
    let (commit_count, commit_count_capped, last_commit) = match tip {
        Some(c) => {
            let last = EntryLastCommit::from_commit(&c);
            let mut walk = repo.revwalk()?;
            walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
            walk.push(c.id())?;
            let mut n = 0usize;
            let mut capped = false;
            for oid in walk {
                let _ = oid?;
                n += 1;
                if n >= COMMIT_COUNT_CAP {
                    capped = true;
                    break;
                }
            }
            (n, capped, Some(last))
        }
        None => (0, false, None),
    };
    Ok(RepoOverview {
        branch_count,
        tag_count,
        commit_count,
        commit_count_capped,
        last_commit,
    })
}

/// 目录列表 + 每个 entry 的"最后改动提交"（仿 GitHub 文件列表）。
/// 一次 revwalk 最新→旧，按"改动路径的当前层段名"匹配未解析 entry，命中即定其 last_commit。
pub fn tree_with_last_commits(
    disk_path: &str,
    r#ref: &str,
    path: &str,
) -> Result<Vec<TreeEntryRich>, git2::Error> {
    use std::collections::HashMap;
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let root = commit.tree()?;
    let dir_tree = if path.trim().is_empty() {
        root
    } else {
        let entry = root.get_path(std::path::Path::new(path))?;
        repo.find_tree(entry.id())?
    };
    let prefix = if path.trim().is_empty() {
        String::new()
    } else {
        format!("{}/", path.trim_end_matches('/'))
    };

    let mut entries: Vec<TreeEntryRich> = Vec::new();
    for e in dir_tree.iter() {
        let name = e.name().unwrap_or("").to_string();
        let is_dir = matches!(e.kind(), Some(git2::ObjectType::Tree));
        entries.push(TreeEntryRich {
            path: format!("{}{}", prefix, name),
            name,
            kind: if is_dir { "dir".into() } else { "file".into() },
            oid: e.id().to_string(),
            mode: e.filemode(),
            last_commit: None,
        });
    }
    entries.sort_by(|a, b| match (a.kind.as_str(), b.kind.as_str()) {
        ("dir", "file") => std::cmp::Ordering::Less,
        ("file", "dir") => std::cmp::Ordering::Greater,
        _ => a.name.cmp(&b.name),
    });

    // 待解析：当前层 entry 名 → 下标
    let mut unresolved: HashMap<String, usize> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        unresolved.insert(e.name.clone(), i);
    }
    if unresolved.is_empty() {
        return Ok(entries);
    }

    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(commit.id())?;
    let mut scanned = 0usize;
    for oid in walk {
        if unresolved.is_empty() || scanned >= TREE_LASTCOMMIT_SCAN_LIMIT {
            break;
        }
        scanned += 1;
        let oid = oid?;
        let c = repo.find_commit(oid)?;
        let ctree = c.tree()?;
        let ptree = c.parent(0).ok().and_then(|p| p.tree().ok());
        let mut opts = git2::DiffOptions::new();
        if !path.trim().is_empty() {
            opts.pathspec(path); // 子目录：只 diff 该目录，省算力
        }
        let diff = repo.diff_tree_to_tree(ptree.as_ref(), Some(&ctree), Some(&mut opts))?;
        // 收集本提交命中的当前层 entry 名（去重）
        let mut hits: Vec<String> = Vec::new();
        for delta in diff.deltas() {
            let p = delta.new_file().path().or_else(|| delta.old_file().path());
            let Some(p) = p else { continue };
            let ps = p.to_string_lossy();
            let rel = if prefix.is_empty() {
                ps.as_ref()
            } else if let Some(r) = ps.strip_prefix(prefix.as_str()) {
                r
            } else {
                continue;
            };
            let seg = rel.split('/').next().unwrap_or("");
            if !seg.is_empty() && unresolved.contains_key(seg) && !hits.contains(&seg.to_string()) {
                hits.push(seg.to_string());
            }
        }
        for name in hits {
            if let Some(idx) = unresolved.remove(&name) {
                entries[idx].last_commit = Some(EntryLastCommit::from_commit(&c));
            }
        }
    }
    Ok(entries)
}

pub fn get_blob(disk_path: &str, r#ref: &str, path: &str) -> Result<BlobContent, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let entry = commit.tree()?.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    let size = blob.size() as u64;
    if blob.is_binary() {
        return Ok(BlobContent {
            path: path.to_string(),
            size,
            is_binary: true,
            too_large: false,
            content: None,
        });
    }
    if size > MAX_BLOB_BYTES {
        return Ok(BlobContent {
            path: path.to_string(),
            size,
            is_binary: false,
            too_large: true,
            content: None,
        });
    }
    Ok(BlobContent {
        path: path.to_string(),
        size,
        is_binary: false,
        too_large: false,
        content: Some(String::from_utf8_lossy(blob.content()).into_owned()),
    })
}

/// 全仓文件路径列表上限：超过则截断（前端文件查找用，避免超大仓库拉爆）。
pub const MAX_FILE_LIST: usize = 5000;

#[derive(Debug, Serialize)]
pub struct FileList {
    pub r#ref: String,
    pub paths: Vec<String>,
    pub truncated: bool,
}

/// 递归收集全部文件路径（封顶 MAX_FILE_LIST）。空仓返回空。
pub fn list_all_files(disk_path: &str, r#ref: &str) -> Result<FileList, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c,
        Err(_) => {
            return Ok(FileList {
                r#ref: r#ref.to_string(),
                paths: Vec::new(),
                truncated: false,
            })
        }
    };
    let tree = commit.tree()?;
    let mut paths = Vec::new();
    let mut truncated = false;
    tree.walk(git2::TreeWalkMode::PreOrder, |root, entry| {
        if entry.kind() == Some(git2::ObjectType::Blob) {
            if paths.len() >= MAX_FILE_LIST {
                truncated = true;
                return git2::TreeWalkResult::Abort;
            }
            let name = entry.name().unwrap_or("");
            paths.push(format!("{root}{name}"));
        }
        git2::TreeWalkResult::Ok
    })?;
    Ok(FileList {
        r#ref: r#ref.to_string(),
        paths,
        truncated,
    })
}

/// 提交是否改动了 path（对比首父；无父则看 path 是否存在于该提交树）。
fn commit_touches_path(
    repo: &git2::Repository,
    commit: &git2::Commit,
    path: &std::path::Path,
) -> Result<bool, git2::Error> {
    let tree = commit.tree()?;
    let parent_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
    let mut opts = git2::DiffOptions::new();
    opts.pathspec(path);
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts))?;
    Ok(diff.deltas().len() > 0)
}

/// 改动过指定 path 的提交（分页，结构同 CommitPage）。author_user 由 handler enrich。
pub fn file_history(
    disk_path: &str,
    r#ref: &str,
    path: &str,
    page: usize,
) -> Result<CommitPage, git2::Error> {
    let page = page.max(1);
    let repo = git2::Repository::open(disk_path)?;
    let head = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c,
        Err(_) => {
            return Ok(CommitPage {
                r#ref: r#ref.to_string(),
                page,
                per_page: PER_PAGE,
                has_more: false,
                commits: Vec::new(),
            })
        }
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
    walk.push(head.id())?;
    let target = std::path::Path::new(path);
    let skip = (page - 1) * PER_PAGE;
    let mut commits = Vec::with_capacity(PER_PAGE);
    // seen = 命中 path 的提交总数（含被 skip 的），单一职责，对齐 list_commits 的 i<skip 写法
    let mut seen = 0usize;
    let mut has_more = false;
    for oid in walk {
        let oid = oid?;
        let commit = repo.find_commit(oid)?;
        if !commit_touches_path(&repo, &commit, target)? {
            continue;
        }
        if seen < skip {
            seen += 1;
            continue;
        }
        if commits.len() == PER_PAGE {
            has_more = true;
            break;
        }
        commits.push(CommitSummary::from_commit(&commit));
        seen += 1;
    }
    Ok(CommitPage {
        r#ref: r#ref.to_string(),
        page,
        per_page: PER_PAGE,
        has_more,
        commits,
    })
}

#[derive(Debug, Serialize, Clone)]
pub struct TagItem {
    pub name: String,
    pub target_sha: String,
    pub short_sha: String,
    pub message: Option<String>,
    pub tagged_at: Option<String>,
}

/// 列出全部 tag（轻量 tag 与 annotated tag 均支持），按名排序。空仓返回空。
pub fn list_tags(disk_path: &str) -> Result<Vec<TagItem>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let names = repo.tag_names(None)?;
    let mut out = Vec::new();
    for name in names.iter().flatten() {
        let obj = match repo
            .revparse_single(&format!("refs/tags/{name}"))
            .or_else(|_| repo.revparse_single(name))
        {
            Ok(o) => o,
            Err(_) => continue,
        };
        // annotated tag：取 tag message + tagger 时间；轻量 tag：peel 到 commit。
        let (message, tagged_at) = match obj.as_tag() {
            Some(tag) => (
                tag.message()
                    .map(|m| m.trim().to_string())
                    .filter(|m| !m.is_empty()),
                tag.tagger()
                    .map(|sig| commit_time_to_shanghai_rfc3339(sig.when().seconds())),
            ),
            None => (None, None),
        };
        let commit = obj.peel_to_commit()?;
        let sha = commit.id().to_string();
        out.push(TagItem {
            name: name.to_string(),
            short_sha: sha.chars().take(7).collect(),
            target_sha: sha,
            message,
            tagged_at,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// 根目录 README（大小写不敏感，优先 .md/.markdown）。无 / 二进制 / 空仓返回 None。
pub fn get_readme(disk_path: &str, r#ref: &str) -> Result<Option<(String, String)>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    // 空仓 / ref 不存在：吞为 None
    let commit = match repo.revparse_single(r#ref).and_then(|o| o.peel_to_commit()) {
        Ok(c) => c,
        Err(_) => return Ok(None),
    };
    let tree = commit.tree()?;
    let mut candidate: Option<(String, git2::Oid)> = None;
    for entry in tree.iter() {
        if entry.kind() != Some(git2::ObjectType::Blob) {
            continue;
        }
        let name = match entry.name() {
            Some(n) => n.to_string(),
            None => continue,
        };
        let lower = name.to_lowercase();
        let is_readme = lower == "readme"
            || lower == "readme.md"
            || lower == "readme.markdown"
            || lower == "readme.txt";
        if !is_readme {
            continue;
        }
        // 优先 .md/.markdown：若已有候选且非 markdown 而当前是，则替换
        let cur_is_md = candidate
            .as_ref()
            .map(|(n, _)| {
                let l = n.to_lowercase();
                l.ends_with(".md") || l.ends_with(".markdown")
            })
            .unwrap_or(false);
        let new_is_md = lower.ends_with(".md") || lower.ends_with(".markdown");
        if candidate.is_none() || (!cur_is_md && new_is_md) {
            candidate = Some((name, entry.id()));
        }
    }
    let (path, oid) = match candidate {
        Some(c) => c,
        None => return Ok(None),
    };
    let blob = repo.find_blob(oid)?;
    if blob.is_binary() {
        return Ok(None);
    }
    let content = String::from_utf8_lossy(blob.content()).into_owned();
    Ok(Some((path, content)))
}

#[derive(Debug, Serialize, Clone)]
pub struct BlameLine {
    pub line_no: usize,
    pub content: String,
    pub commit_sha: String,
    pub short_sha: String,
    pub author_name: String,
    pub committed_at: String,
}

#[derive(Debug, Serialize)]
pub struct BlameResult {
    pub path: String,
    pub r#ref: String,
    pub too_large: bool,
    pub lines: Vec<BlameLine>,
}

/// 文件逐行 blame。二进制 / 超 MAX_BLOB_BYTES 返回 too_large=true、空 lines。
pub fn blame_file(disk_path: &str, r#ref: &str, path: &str) -> Result<BlameResult, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let entry = commit.tree()?.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    if blob.is_binary() || blob.size() as u64 > MAX_BLOB_BYTES {
        return Ok(BlameResult {
            path: path.to_string(),
            r#ref: r#ref.to_string(),
            too_large: true,
            lines: Vec::new(),
        });
    }
    let text = String::from_utf8_lossy(blob.content()).into_owned();
    let mut opts = git2::BlameOptions::new();
    opts.newest_commit(commit.id());
    let blame = repo.blame_file(std::path::Path::new(path), Some(&mut opts))?;
    let mut lines = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line_no = i + 1;
        match blame.get_line(line_no) {
            Some(hunk) => {
                let sig = hunk.final_signature();
                let oid = hunk.final_commit_id();
                let sha = oid.to_string();
                lines.push(BlameLine {
                    line_no,
                    content: line.to_string(),
                    short_sha: sha.chars().take(7).collect(),
                    commit_sha: sha,
                    author_name: sig.name().unwrap_or("").to_string(),
                    committed_at: commit_time_to_shanghai_rfc3339(sig.when().seconds()),
                });
            }
            None => lines.push(BlameLine {
                line_no,
                content: line.to_string(),
                commit_sha: String::new(),
                short_sha: String::new(),
                author_name: String::new(),
                committed_at: String::new(),
            }),
        }
    }
    Ok(BlameResult {
        path: path.to_string(),
        r#ref: r#ref.to_string(),
        too_large: false,
        lines,
    })
}

/// 原始下载用：直接返回 blob 字节（不受 5MB 文本限制；二进制/超限走流式下载）。
pub fn raw_blob_bytes(disk_path: &str, r#ref: &str, path: &str) -> Result<Vec<u8>, git2::Error> {
    let repo = git2::Repository::open(disk_path)?;
    let commit = repo.revparse_single(r#ref)?.peel_to_commit()?;
    let entry = commit.tree()?.get_path(std::path::Path::new(path))?;
    let blob = repo.find_blob(entry.id())?;
    Ok(blob.content().to_vec())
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
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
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
        let out = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn branches_lists_main_as_default() {
        let (_tmp, bare) = fixture_bare_repo(&["init commit"]);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("branches");
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "main");
        assert!(branches[0].is_default);
        assert!(branches[0]
            .target_sha
            .as_ref()
            .map(|s| s.len() == 40)
            .unwrap_or(false));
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
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        // 空仓库：revparse 失败应被吞为空列表，不报错
        let page = list_commits(bare.to_str().unwrap(), "main", 1).expect("empty ok");
        assert!(page.commits.is_empty());
        assert!(!page.has_more);
        let branches = list_branches(bare.to_str().unwrap(), "main").expect("empty branches");
        assert!(branches.is_empty());
    }

    #[test]
    fn commit_detail_has_diff_against_parent() {
        let (_tmp, bare) = fixture_bare_repo(&["first", "second"]);
        let page = list_commits(bare.to_str().unwrap(), "main", 1).unwrap();
        let head_sha = page.commits[0].sha.clone();
        let detail = commit_detail(bare.to_str().unwrap(), &head_sha).expect("detail");
        assert_eq!(detail.sha, head_sha);
        assert_eq!(detail.parents.len(), 1);
        assert!(detail
            .files
            .iter()
            .any(|f| f.new_path.as_deref() == Some("f1.txt") && f.status == "A"));
        assert!(detail.stats.files_changed >= 1);
        assert!(detail.stats.insertions >= 1);
    }

    #[test]
    fn first_commit_diffs_against_empty_tree() {
        let (_tmp, bare) = fixture_bare_repo(&["only"]);
        let page = list_commits(bare.to_str().unwrap(), "main", 1).unwrap();
        let sha = page.commits[0].sha.clone();
        let detail = commit_detail(bare.to_str().unwrap(), &sha).expect("first detail");
        assert!(detail.parents.is_empty());
        assert!(detail
            .files
            .iter()
            .any(|f| f.new_path.as_deref() == Some("f0.txt")));
    }

    #[test]
    fn tree_lists_root_entries() {
        let (_tmp, bare) = fixture_bare_repo(&["a", "b"]);
        let t = get_tree(bare.to_str().unwrap(), "main", "").expect("tree");
        assert!(t.iter().any(|e| e.name == "f0.txt" && e.kind == "file"));
        assert!(t.iter().any(|e| e.name == "f1.txt"));
    }

    #[test]
    fn blob_reads_text_content() {
        let (_tmp, bare) = fixture_bare_repo(&["x"]);
        let b = get_blob(bare.to_str().unwrap(), "main", "f0.txt").expect("blob");
        assert!(!b.is_binary);
        assert!(!b.too_large);
        assert_eq!(b.content.as_deref(), Some("content 0\n"));
        assert_eq!(b.size, 10);
    }

    #[test]
    fn blob_missing_path_errors() {
        let (_tmp, bare) = fixture_bare_repo(&["x"]);
        assert!(get_blob(bare.to_str().unwrap(), "main", "no-such.txt").is_err());
    }

    /// 建带指定根文件的裸仓库（用于 README / tag / blame 等针对性测试）。
    fn fixture_repo_with_files(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        for (name, content) in files {
            std::fs::write(work.join(name), content).unwrap();
        }
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "seed"]);
        run_git(&work, &["push", "origin", "main"]);
        (tmp, bare)
    }

    #[test]
    fn readme_found_case_insensitive_prefers_md() {
        let (_tmp, bare) = fixture_repo_with_files(&[
            ("README.md", "# Hello\n\nworld\n"),
            ("readme.txt", "plain"),
        ]);
        let (path, content) = get_readme(bare.to_str().unwrap(), "main")
            .expect("ok")
            .expect("some");
        assert_eq!(path, "README.md"); // .md 优先于 .txt
        assert!(content.contains("# Hello"));
    }

    #[test]
    fn readme_none_when_absent() {
        let (_tmp, bare) = fixture_bare_repo(&["no readme"]);
        assert!(get_readme(bare.to_str().unwrap(), "main")
            .unwrap()
            .is_none());
    }

    #[test]
    fn readme_empty_repo_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("empty.git");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        assert!(get_readme(bare.to_str().unwrap(), "main")
            .unwrap()
            .is_none());
    }

    #[test]
    fn tags_lists_lightweight_and_annotated() {
        let (tmp, bare) = fixture_bare_repo(&["c0"]);
        let work = tmp.path().join("tagwork");
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        run_git(&work, &["tag", "v1.0"]); // 轻量 tag
        run_git(&work, &["tag", "-a", "v2.0", "-m", "release two"]); // annotated
        run_git(&work, &["push", "origin", "--tags"]);
        let tags = list_tags(bare.to_str().unwrap()).expect("tags");
        assert_eq!(tags.len(), 2);
        // 按名排序：v1.0 在前
        assert_eq!(tags[0].name, "v1.0");
        assert_eq!(tags[1].name, "v2.0");
        assert_eq!(tags[0].short_sha.len(), 7);
        // annotated 带 message
        assert_eq!(tags[1].message.as_deref(), Some("release two"));
        assert!(tags[1].tagged_at.is_some());
    }

    #[test]
    fn tags_empty_when_none() {
        let (_tmp, bare) = fixture_bare_repo(&["c0"]);
        assert!(list_tags(bare.to_str().unwrap()).unwrap().is_empty());
    }

    #[test]
    fn blame_maps_each_line_to_commit() {
        // f0.txt 内容 "content 0\n"（fixture 写法），单行
        let (_tmp, bare) = fixture_bare_repo(&["c0"]);
        let r = blame_file(bare.to_str().unwrap(), "main", "f0.txt").expect("blame");
        assert!(!r.too_large);
        assert_eq!(r.lines.len(), 1);
        assert_eq!(r.lines[0].line_no, 1);
        assert_eq!(r.lines[0].content, "content 0");
        assert_eq!(r.lines[0].commit_sha.len(), 40);
        assert_eq!(r.lines[0].author_name, "Tester");
    }

    #[test]
    fn blame_missing_path_errors() {
        let (_tmp, bare) = fixture_bare_repo(&["c0"]);
        assert!(blame_file(bare.to_str().unwrap(), "main", "no-such.txt").is_err());
    }

    #[test]
    fn file_history_only_commits_touching_path() {
        // a.txt 改两次、b.txt 改一次：a 的历史应是 2 条，b 是 1 条
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        std::fs::write(work.join("a.txt"), "v1\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "a v1"]);
        std::fs::write(work.join("b.txt"), "b\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "add b"]);
        std::fs::write(work.join("a.txt"), "v2\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "a v2"]);
        run_git(&work, &["push", "origin", "main"]);

        let a = file_history(bare.to_str().unwrap(), "main", "a.txt", 1).expect("a hist");
        assert_eq!(a.commits.len(), 2);
        assert_eq!(a.commits[0].summary, "a v2"); // 最新在前
        assert_eq!(a.commits[1].summary, "a v1");
        assert!(!a.has_more);

        let b = file_history(bare.to_str().unwrap(), "main", "b.txt", 1).expect("b hist");
        assert_eq!(b.commits.len(), 1);
        assert_eq!(b.commits[0].summary, "add b");
    }

    #[test]
    fn file_history_paginates_across_pages() {
        // 同一文件改 PER_PAGE+3 次：page1 满页 has_more，page2 余 3 条
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        let total = PER_PAGE + 3;
        for i in 0..total {
            std::fs::write(work.join("a.txt"), format!("v{i}\n")).unwrap();
            run_git(&work, &["add", "."]);
            run_git(&work, &["commit", "-m", &format!("a v{i}")]);
        }
        run_git(&work, &["push", "origin", "main"]);

        let p1 = file_history(bare.to_str().unwrap(), "main", "a.txt", 1).expect("p1");
        assert_eq!(p1.commits.len(), PER_PAGE);
        assert!(p1.has_more);
        assert_eq!(p1.commits[0].summary, format!("a v{}", total - 1)); // 最新在前
        let p2 = file_history(bare.to_str().unwrap(), "main", "a.txt", 2).expect("p2");
        assert_eq!(p2.commits.len(), 3);
        assert!(!p2.has_more);
        // page1 末条与 page2 首条相邻、不重不漏
        assert_eq!(
            p1.commits[PER_PAGE - 1].summary,
            format!("a v{}", total - PER_PAGE)
        );
        assert_eq!(
            p2.commits[0].summary,
            format!("a v{}", total - PER_PAGE - 1)
        );
    }

    #[test]
    fn repo_overview_counts_branches_tags_commits() {
        let (tmp, bare) = fixture_bare_repo(&["c0", "c1", "c2"]); // 3 commits on main
        let work = tmp.path().join("ovwork");
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        run_git(&work, &["tag", "v1.0"]);
        run_git(&work, &["checkout", "-b", "feature"]);
        run_git(&work, &["push", "origin", "feature"]);
        run_git(&work, &["push", "origin", "--tags"]);
        let ov = repo_overview(bare.to_str().unwrap(), "main").expect("overview");
        assert_eq!(ov.branch_count, 2); // main + feature
        assert_eq!(ov.tag_count, 1);
        assert_eq!(ov.commit_count, 3);
        assert!(!ov.commit_count_capped);
        assert_eq!(ov.last_commit.as_ref().unwrap().summary, "c2");
    }

    #[test]
    fn contributors_aggregates_by_author() {
        // Tester 提 2 次，Other 提 1 次
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "tester@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        std::fs::write(work.join("a"), "1\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c1"]);
        std::fs::write(work.join("a"), "2\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c2"]);
        run_git(&work, &["config", "user.email", "other@example.com"]);
        run_git(&work, &["config", "user.name", "Other"]);
        std::fs::write(work.join("a"), "3\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c3"]);
        run_git(&work, &["push", "origin", "main"]);

        let cs = contributors(bare.to_str().unwrap(), "main").expect("contributors");
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].author_name, "Tester"); // 2 次排第一
        assert_eq!(cs[0].commits, 2);
        assert_eq!(cs[1].commits, 1);
    }

    #[test]
    fn language_stats_aggregates_by_extension() {
        let (_tmp, bare) = fixture_repo_with_files(&[
            ("main.rs", "fn main() { println!(\"hi\"); }\n"),
            ("lib.rs", "pub fn x() {}\n"),
            ("app.ts", "export const a = 1\n"),
            ("README.md", "# doc\n"),
        ]);
        let langs = language_stats(bare.to_str().unwrap(), "main").expect("langs");
        // Rust 两文件字节最多，应排第一
        assert_eq!(langs[0].lang, "Rust");
        assert!(langs.iter().any(|l| l.lang == "TypeScript"));
        assert!(langs.iter().any(|l| l.lang == "Markdown"));
        // 百分比合计约 100
        let sum: f64 = langs.iter().map(|l| l.percent).sum();
        assert!((sum - 100.0).abs() < 0.01);
    }

    #[test]
    fn repo_overview_empty_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("empty.git");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        let ov = repo_overview(bare.to_str().unwrap(), "main").expect("overview");
        assert_eq!(ov.branch_count, 0);
        assert_eq!(ov.commit_count, 0);
        assert!(ov.last_commit.is_none());
    }

    #[test]
    fn compare_shows_head_changes_against_base() {
        // main: c0; feature 从 c0 分出加 b.txt
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@e.com"]);
        run_git(&work, &["config", "user.name", "T"]);
        std::fs::write(work.join("a.txt"), "1\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c0"]);
        run_git(&work, &["checkout", "-b", "feature"]);
        std::fs::write(work.join("b.txt"), "new\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "add b"]);
        run_git(&work, &["push", "origin", "main"]);
        run_git(&work, &["push", "origin", "feature"]);

        let r = compare(bare.to_str().unwrap(), "main", "feature").expect("compare");
        assert!(r
            .files
            .iter()
            .any(|f| f.new_path.as_deref() == Some("b.txt") && f.status == "A"));
        assert!(r.stats.files_changed >= 1);
        assert_eq!(r.merge_base_sha.len(), 40);
    }

    #[test]
    fn tree_with_last_commits_assigns_newest_touching_commit() {
        // 提交序：c0 建 a.txt+dir/x.txt；c1 改 a.txt；c2 改 dir/x.txt
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let work = tmp.path().join("work");
        run_git(
            tmp.path(),
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        std::fs::create_dir_all(work.join("dir")).unwrap();
        std::fs::write(work.join("a.txt"), "1\n").unwrap();
        std::fs::write(work.join("dir/x.txt"), "1\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c0 init"]);
        std::fs::write(work.join("a.txt"), "2\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c1 edit a"]);
        std::fs::write(work.join("dir/x.txt"), "2\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c2 edit dir"]);
        run_git(&work, &["push", "origin", "main"]);

        let rows = tree_with_last_commits(bare.to_str().unwrap(), "main", "").expect("rich tree");
        let a = rows.iter().find(|e| e.name == "a.txt").expect("a.txt");
        let d = rows.iter().find(|e| e.name == "dir").expect("dir");
        // 目录排在文件前
        assert_eq!(rows[0].name, "dir");
        // a.txt 最后被 c1 改；dir 最后被 c2（改 dir/x.txt）触达
        assert_eq!(a.last_commit.as_ref().unwrap().summary, "c1 edit a");
        assert_eq!(d.last_commit.as_ref().unwrap().summary, "c2 edit dir");
        assert_eq!(a.last_commit.as_ref().unwrap().author_name, "Tester");
    }

    #[test]
    fn list_all_files_collects_nested_paths() {
        let (tmp, bare) = fixture_bare_repo(&["c0"]); // 含 f0.txt
        let work = tmp.path().join("fileswork");
        run_git(
            tmp.path(),
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@example.com"]);
        run_git(&work, &["config", "user.name", "Tester"]);
        std::fs::create_dir_all(work.join("src/sub")).unwrap();
        std::fs::write(work.join("src/main.rs"), "fn main(){}\n").unwrap();
        std::fs::write(work.join("src/sub/util.rs"), "// u\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "nested"]);
        run_git(&work, &["push", "origin", "main"]);
        let r = list_all_files(bare.to_str().unwrap(), "main").expect("files");
        assert!(!r.truncated);
        assert!(r.paths.contains(&"f0.txt".to_string()));
        assert!(r.paths.contains(&"src/main.rs".to_string()));
        assert!(r.paths.contains(&"src/sub/util.rs".to_string()));
    }
}
