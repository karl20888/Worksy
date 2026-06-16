//! 分支写操作（git2）：网页建/删分支，供 RefSwitcher 旁入口与「工作项→建分支」复用。
//! 同步阻塞，调用方包 spawn_blocking。

use crate::error::{ApiError, ApiResult};

/// 从 from_ref 创建分支 name（不存在才建）。返回新分支指向的 commit sha。
pub fn create_branch(disk_path: &str, name: &str, from_ref: &str) -> ApiResult<String> {
    let repo = git2::Repository::open(disk_path)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("打开仓库失败: {e}")))?;
    let commit = repo
        .revparse_single(from_ref)
        .and_then(|o| o.peel_to_commit())
        .map_err(|_| ApiError::BadRequest(format!("起点 ref 不存在: {from_ref}")))?;
    repo.branch(name, &commit, false).map_err(|e| {
        if e.code() == git2::ErrorCode::Exists {
            ApiError::Conflict("分支已存在")
        } else {
            ApiError::Internal(anyhow::anyhow!("创建分支失败: {e}"))
        }
    })?;
    Ok(commit.id().to_string())
}

/// 删除本地分支 name。不存在 → 404。
pub fn delete_branch(disk_path: &str, name: &str) -> ApiResult<()> {
    let repo = git2::Repository::open(disk_path)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("打开仓库失败: {e}")))?;
    let mut branch = repo
        .find_branch(name, git2::BranchType::Local)
        .map_err(|_| ApiError::NotFound("分支"))?;
    branch
        .delete()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("删除分支失败: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn run_git(cwd: &Path, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {:?}: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// 建带一条提交的裸仓库。
    fn fixture(tmp: &Path) -> std::path::PathBuf {
        let bare = tmp.join("repo.git");
        let work = tmp.join("work");
        run_git(
            tmp,
            &[
                "init",
                "--bare",
                "--initial-branch=main",
                bare.to_str().unwrap(),
            ],
        );
        run_git(
            tmp,
            &["clone", bare.to_str().unwrap(), work.to_str().unwrap()],
        );
        run_git(&work, &["config", "user.email", "t@e.com"]);
        run_git(&work, &["config", "user.name", "T"]);
        std::fs::write(work.join("a"), "1\n").unwrap();
        run_git(&work, &["add", "."]);
        run_git(&work, &["commit", "-m", "c0"]);
        run_git(&work, &["push", "origin", "main"]);
        bare
    }

    #[test]
    fn create_then_delete_branch() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = fixture(tmp.path());
        let dp = bare.to_str().unwrap();
        let sha = create_branch(dp, "feature/x", "main").expect("create");
        assert_eq!(sha.len(), 40);
        // 重复创建 → Conflict
        assert!(create_branch(dp, "feature/x", "main").is_err());
        // 删除
        delete_branch(dp, "feature/x").expect("delete");
        // 删不存在 → 404
        assert!(delete_branch(dp, "feature/x").is_err());
    }

    #[test]
    fn create_from_bad_ref_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let bare = fixture(tmp.path());
        assert!(create_branch(bare.to_str().unwrap(), "b", "no-such-ref").is_err());
    }
}
