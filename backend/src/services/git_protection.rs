//! 分支保护落地：把规则写成裸仓库内的 conf 文件，并装一个 pre-receive 钩子读它做拦截。
//! - require_pr：拒绝任何直推（app 的 merge 走 git2 直写 ref，不经 receive-pack，故合并不受影响）
//! - no_force：拒绝非快进（强推）
//! - no_delete：拒绝删除分支
//! 钩子是 POSIX sh、零外部依赖（不需要 jq）；conf 由 app 在规则变更/建仓时重写。

use std::io::Write;
use std::path::Path;

use crate::entity::branch_protection_rule::Model as Rule;

/// conf 文件名（位于裸仓库根，钩子用 ../ 相对定位）。
pub const CONF_NAME: &str = "worksy-protect.conf";

/// pre-receive 钩子脚本（读 ../worksy-protect.conf + stdin 的 `old new ref` 三元组做拦截）。
const PRE_RECEIVE_HOOK: &str = r#"#!/bin/sh
# Worksy 分支保护钩子（自动生成，勿手改）。conf 行格式：
#   <ref> require_pr=0|1 no_force=0|1 no_delete=0|1
CONF="$(dirname "$0")/../worksy-protect.conf"
[ -f "$CONF" ] || exit 0
ZERO=0000000000000000000000000000000000000000
status=0
while read old new ref; do
  # 精确首字段相等匹配（awk，非正则）：避免分支名含 . + ( ) 等元字符时 grep 正则误配/漏配致规则静默失效
  line=$(awk -v r="$ref" '$1==r {print; exit}' "$CONF" 2>/dev/null)
  [ -n "$line" ] || continue
  case "$line" in
    *require_pr=1*)
      echo "worksy: 分支 $ref 受保护，禁止直接推送，请通过 Pull Request 合并" >&2
      status=1; continue ;;
  esac
  if [ "$new" = "$ZERO" ]; then
    case "$line" in *no_delete=1*)
      echo "worksy: 分支 $ref 受保护，禁止删除" >&2; status=1 ;;
    esac
  elif [ "$old" != "$ZERO" ]; then
    case "$line" in *no_force=1*)
      if ! git merge-base --is-ancestor "$old" "$new" 2>/dev/null; then
        echo "worksy: 分支 $ref 受保护，禁止强制（非快进）推送" >&2; status=1
      fi ;;
    esac
  fi
done
exit $status
"#;

/// 写 pre-receive 钩子（幂等，覆盖式）+ chmod 0755。
pub fn write_hook(disk_path: &str) -> std::io::Result<()> {
    let hooks_dir = Path::new(disk_path).join("hooks");
    std::fs::create_dir_all(&hooks_dir)?;
    let hook_path = hooks_dir.join("pre-receive");
    let mut f = std::fs::File::create(&hook_path)?;
    f.write_all(PRE_RECEIVE_HOOK.as_bytes())?;
    f.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook_path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// 根据规则重写 conf（仅 require_pr / no_force / no_delete 影响 push 拦截；required_approvals 是合并门、不进 conf）。
/// 空规则 → 写空文件（钩子读到空即放行）。
pub fn write_conf(disk_path: &str, rules: &[Rule]) -> std::io::Result<()> {
    let mut body = String::new();
    for r in rules {
        // 仅写有 push 拦截意义的规则行
        if r.require_pr || r.no_force_push || r.no_delete {
            body.push_str(&format!(
                "refs/heads/{} require_pr={} no_force={} no_delete={}\n",
                r.branch,
                u8::from(r.require_pr),
                u8::from(r.no_force_push),
                u8::from(r.no_delete),
            ));
        }
    }
    let conf_path = Path::new(disk_path).join(CONF_NAME);
    std::fs::write(conf_path, body)
}

/// 建仓/规则变更后一把同步：装钩子 + 写 conf。
pub fn sync(disk_path: &str, rules: &[Rule]) -> std::io::Result<()> {
    write_hook(disk_path)?;
    write_conf(disk_path, rules)?;
    Ok(())
}

/// 启动回填：给所有未软删仓库装钩子 + 按现有规则写 conf（幂等，老库平滑升级）。
pub async fn ensure_all(db: &sea_orm::DatabaseConnection) -> Result<usize, sea_orm::DbErr> {
    use crate::entity::{branch_protection_rule as bpr, repository};
    use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

    let repos = repository::Entity::find()
        .filter(repository::Column::DeletedAt.is_null())
        .all(db)
        .await?;
    let mut ok = 0usize;
    for repo in repos {
        let rules = bpr::Entity::find()
            .filter(bpr::Column::RepoId.eq(repo.id))
            .filter(bpr::Column::DeletedAt.is_null())
            .all(db)
            .await?;
        match sync(&repo.disk_path, &rules) {
            Ok(()) => ok += 1,
            Err(e) => tracing::warn!(repo_id = repo.id, "装分支保护钩子失败(忽略): {e}"),
        }
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::time;

    fn rule(branch: &str, require_pr: bool, no_force: bool, no_delete: bool) -> Rule {
        let now = time::now();
        Rule {
            id: 1,
            org_id: 1,
            repo_id: 1,
            branch: branch.to_string(),
            require_pr,
            no_force_push: no_force,
            no_delete,
            required_approvals: 0,
            created_at: now,
            updated_at: now,
            deleted_at: None,
        }
    }

    #[test]
    fn hook_and_conf_written() {
        let tmp = tempfile::tempdir().unwrap();
        let dp = tmp.path().to_str().unwrap();
        sync(dp, &[rule("main", true, true, true)]).unwrap();
        let hook = tmp.path().join("hooks").join("pre-receive");
        assert!(hook.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&hook).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "钩子须可执行");
        }
        let conf = std::fs::read_to_string(tmp.path().join(CONF_NAME)).unwrap();
        assert!(conf.contains("refs/heads/main require_pr=1 no_force=1 no_delete=1"));
    }

    #[test]
    fn conf_skips_all_false_rule() {
        let tmp = tempfile::tempdir().unwrap();
        let dp = tmp.path().to_str().unwrap();
        write_conf(dp, &[rule("dev", false, false, false)]).unwrap();
        let conf = std::fs::read_to_string(tmp.path().join(CONF_NAME)).unwrap();
        assert!(conf.trim().is_empty(), "无拦截意义的规则不写入 conf");
    }
}
