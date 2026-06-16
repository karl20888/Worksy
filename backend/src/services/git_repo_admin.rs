use std::path::{Path, PathBuf};

use crate::error::ApiError;

/// slug 合法：1-64 字符，小写字母/数字/连字符，且不以连字符开头结尾。
pub fn is_valid_slug(s: &str) -> bool {
    let len = s.chars().count();
    if !(1..=64).contains(&len) {
        return false;
    }
    if s.starts_with('-') || s.ends_with('-') {
        return false;
    }
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// 分支名合法性（简化版 git check-ref-format）：1-255 字符，禁空白/控制字符/
/// `~^:?*[\`、`..`、`//`，不以 `-` `/` `.` 开头、不以 `/` `.` 结尾。
pub fn is_valid_branch_name(s: &str) -> bool {
    let len = s.chars().count();
    if !(1..=255).contains(&len) {
        return false;
    }
    if s.starts_with('-') || s.starts_with('/') || s.starts_with('.') {
        return false;
    }
    if s.ends_with('/') || s.ends_with('.') {
        return false;
    }
    if s.contains("..") || s.contains("//") {
        return false;
    }
    s.chars().all(|c| {
        !c.is_whitespace()
            && !c.is_control()
            && !matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    })
}

/// 算裸仓库根目录：{upload_dir 的父目录}/repos（对齐 bootstrap::ensure_upload_dir）。
pub fn repos_root(upload_dir: &str) -> PathBuf {
    Path::new(upload_dir)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("repos")
}

/// 算裸仓库落盘路径：{repos_root}/{project_key}/{slug}.git。
pub fn disk_path_for(upload_dir: &str, project_key: &str, slug: &str) -> PathBuf {
    repos_root(upload_dir)
        .join(project_key)
        .join(format!("{slug}.git"))
}

/// 在 disk_path 处执行 `git init --bare --initial-branch <default_branch>`（同步阻塞，调用方包 spawn_blocking）。
/// 已存在则幂等。--initial-branch 让裸仓库 HEAD 指向 default_branch（否则默认 master，与 main 不符致 clone 空 working tree）。
pub fn init_bare(disk_path: &Path, default_branch: &str) -> Result<(), ApiError> {
    if let Some(parent) = disk_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("建仓库父目录失败: {e}")))?;
    }
    let output = std::process::Command::new("git")
        .arg("init")
        .arg("--bare")
        .arg("--initial-branch")
        .arg(default_branch)
        .arg(disk_path)
        .output()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git init 失败: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.chars().take(512).collect();
        tracing::error!("git init --bare 失败: {snippet}");
        return Err(ApiError::Internal(anyhow::anyhow!("git init --bare 失败")));
    }
    tracing::info!(path = %disk_path.display(), "git init --bare 完成");
    Ok(())
}

/// 脱敏 URL 里的 userinfo（`scheme://user:pass@host` → `scheme://***@host`），用于回显/日志/审计。
pub fn redact_url(url: &str) -> String {
    if let Some(scheme_end) = url.find("://") {
        let after = scheme_end + 3;
        let rest = &url[after..];
        let authority_end = rest.find('/').unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at) = authority.find('@') {
            return format!(
                "{}***@{}{}",
                &url[..after],
                &authority[at + 1..],
                &rest[authority_end..]
            );
        }
    }
    url.to_string()
}

/// `git clone --bare <url> <disk_path>`（同步阻塞，调用方包 spawn_blocking）。仅供导入外部仓库用。
/// ⚠️ 安全：仅校验 scheme=http/https，**不挡内网地址**——团队从内网 GitLab/Gitea 导入是本功能的主用例，
/// 故内网可达按设计放行；触发者须有项目写权限（owner/pm/dev）。回显/日志/审计前对 URL userinfo 脱敏。
pub fn clone_bare(url: &str, disk_path: &Path) -> Result<(), ApiError> {
    if let Some(parent) = disk_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("建仓库父目录失败: {e}")))?;
    }
    let output = std::process::Command::new("git")
        .arg("clone")
        .arg("--bare")
        .arg(url)
        .arg(disk_path)
        // 关掉交互式凭据提示，避免私有仓库 URL 卡住进程等输入
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git clone 失败: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // stderr 常含完整 URL（带 user:token），回显/日志前把原 URL 替成脱敏形式
        let redacted_url = redact_url(url);
        let snippet: String = stderr
            .replace(url, &redacted_url)
            .chars()
            .take(300)
            .collect();
        tracing::warn!("git clone --bare 失败: {snippet}");
        return Err(ApiError::BadRequest(format!(
            "克隆失败：{}",
            snippet.trim()
        )));
    }
    Ok(())
}

/// 读裸仓库 HEAD 指向的默认分支短名（克隆后探测；失败回退 "main"）。
pub fn detect_default_branch(disk_path: &Path) -> String {
    git2::Repository::open(disk_path)
        .ok()
        .and_then(|repo| {
            repo.head()
                .ok()
                .and_then(|h| h.shorthand().map(String::from))
        })
        .unwrap_or_else(|| "main".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_validation() {
        assert!(is_valid_slug("backend"));
        assert!(is_valid_slug("my-repo-2"));
        assert!(!is_valid_slug("Backend")); // 大写不可
        assert!(!is_valid_slug("-x")); // 连字符开头
        assert!(!is_valid_slug("x-")); // 连字符结尾
        assert!(!is_valid_slug("")); // 空
        assert!(!is_valid_slug("a/b")); // 斜杠不可（防穿越）
    }

    #[test]
    fn disk_path_layout() {
        let p = disk_path_for("./storage/uploads", "FE", "web");
        assert!(p.ends_with("repos/FE/web.git"));
    }

    #[test]
    fn branch_name_validation() {
        assert!(is_valid_branch_name("main"));
        assert!(is_valid_branch_name("feature/x-1"));
        assert!(!is_valid_branch_name(""));
        assert!(!is_valid_branch_name("a b")); // 空格
        assert!(!is_valid_branch_name("-x")); // 连字符开头
        assert!(!is_valid_branch_name("a..b")); // 双点
        assert!(!is_valid_branch_name("x/")); // 斜杠结尾
        assert!(!is_valid_branch_name("a~b")); // 非法字符
    }

    #[test]
    fn redact_url_strips_credentials() {
        assert_eq!(
            redact_url("https://user:token@github.com/o/r.git"),
            "https://***@github.com/o/r.git"
        );
        assert_eq!(
            redact_url("http://bob:pw@10.0.0.5/x.git"),
            "http://***@10.0.0.5/x.git"
        );
        // 无凭据原样返回
        assert_eq!(
            redact_url("https://github.com/o/r.git"),
            "https://github.com/o/r.git"
        );
    }

    #[test]
    fn init_bare_creates_repo() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("FE").join("web.git");
        init_bare(&path, "main").expect("init ok");
        assert!(path.join("HEAD").exists());
        let head = std::fs::read_to_string(path.join("HEAD")).unwrap();
        assert!(
            head.contains("refs/heads/main"),
            "HEAD 应指向 main，实际: {head}"
        );
    }
}
