use std::process::Command;

use serde::Serialize;

use crate::error::ApiError;

#[derive(Debug, Serialize, PartialEq)]
pub struct GrepLine {
    pub line_no: u32,
    pub text: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct GrepFileMatch {
    pub path: String,
    pub lines: Vec<GrepLine>,
}

#[derive(Debug, Serialize)]
pub struct GrepResult {
    pub r#ref: String,
    pub query: String,
    pub files: Vec<GrepFileMatch>,
    /// 命中行总数（截断前的实际收集数 = 截断后展示数）
    pub total_lines: usize,
    /// 是否因达到上限而截断
    pub truncated: bool,
}

/// 在裸仓库指定 ref 上做 `git grep`（同步阻塞，调用方包 spawn_blocking）。
/// - 用 `-F` 固定字符串匹配（防正则注入/ReDoS）、`-i` 忽略大小写、`-I` 跳过二进制、`-n` 带行号。
/// - 单行文本超长截断到 max_line_len 字节，命中行总数封顶 max_lines。
/// - git grep 退出码语义：0=有命中，1=无命中（非错误），>1=真错误。
///
/// ⚠️ 安全：`query` 经 `-e <query>` 隔离（git 始终当搜索词，绝不解释为 option，已实测）。
/// 但 `r#ref` 是位置参数，git grep 会把以 `-` 开头者当 option 解析——`--open-files-in-pager=<cmd>`
/// 可致命令注入 RCE。故调用方（handler）**必须**先用 `is_valid_branch_name` 白名单校验 ref
/// （拒空/拒 leading `-`/限字符集）再传进来；此处再以 `--` 结尾兜底，杜绝后续误加 pathspec。
pub fn grep(
    disk_path: &str,
    query: &str,
    r#ref: &str,
    max_lines: usize,
) -> Result<GrepResult, ApiError> {
    const MAX_LINE_LEN: usize = 400;

    let output = Command::new("git")
        // 用 --git-dir 显式指定裸仓库（git -C 在 safe.bareRepository=explicit 下会拒绝裸仓库）
        .arg("--git-dir")
        .arg(disk_path)
        .arg("grep")
        .arg("--no-color")
        .arg("-n") // 行号
        .arg("-I") // 跳过二进制
        .arg("-F") // 固定字符串，不当正则
        .arg("-i") // 忽略大小写
        .arg("-e")
        .arg(query)
        .arg(r#ref)
        .arg("--") // 显式无 pathspec，防后续误加 path 参数被歧义解析
        .output()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git grep 失败: {e}")))?;

    // 无命中：git grep 返回 1，stdout 空
    let code = output.status.code().unwrap_or(-1);
    if code == 1 {
        return Ok(GrepResult {
            r#ref: r#ref.to_string(),
            query: query.to_string(),
            files: Vec::new(),
            total_lines: 0,
            truncated: false,
        });
    }
    if code != 0 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // 空仓库 / ref 不存在等：当无命中处理，不报 500
        if stderr.contains("bad revision")
            || stderr.contains("ambiguous argument")
            || stderr.contains("does not have any commits")
        {
            return Ok(GrepResult {
                r#ref: r#ref.to_string(),
                query: query.to_string(),
                files: Vec::new(),
                total_lines: 0,
                truncated: false,
            });
        }
        // 真错误：只记服务端日志，不把 git stderr 透传前端（避免泄漏路径等内部信息）
        let snippet: String = stderr.chars().take(300).collect();
        tracing::error!("git grep 失败 ref={ref}: {}", snippet.trim(), ref = r#ref);
        return Err(ApiError::Internal(anyhow::anyhow!("代码搜索失败")));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let ref_prefix = format!("{ref}:", r#ref = r#ref);
    let mut files: Vec<GrepFileMatch> = Vec::new();
    let mut total_lines = 0usize;
    let mut truncated = false;

    for line in stdout.lines() {
        if total_lines >= max_lines {
            truncated = true;
            break;
        }
        // 形如 "<ref>:<path>:<lineno>:<text>"，先剥掉已知的 ref 前缀
        let rest = line.strip_prefix(&ref_prefix).unwrap_or(line);
        let parts: Vec<&str> = rest.splitn(3, ':').collect();
        if parts.len() != 3 {
            continue;
        }
        let path = parts[0];
        let line_no: u32 = match parts[1].parse() {
            Ok(n) => n,
            Err(_) => continue, // 路径含冒号等罕见情况，跳过
        };
        let mut text = parts[2].to_string();
        if text.len() > MAX_LINE_LEN {
            // 按字节截断后修到合法 UTF-8 边界
            let mut cut = MAX_LINE_LEN;
            while cut > 0 && !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push('…');
        }

        match files.last_mut() {
            Some(f) if f.path == path => f.lines.push(GrepLine { line_no, text }),
            _ => files.push(GrepFileMatch {
                path: path.to_string(),
                lines: vec![GrepLine { line_no, text }],
            }),
        }
        total_lines += 1;
    }

    Ok(GrepResult {
        r#ref: r#ref.to_string(),
        query: query.to_string(),
        files,
        total_lines,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn run(dir: &std::path::Path, args: &[&str]) {
        let st = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t.io")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t.io")
            .output()
            .unwrap();
        assert!(st.status.success(), "git {:?} 失败", args);
    }

    #[test]
    fn grep_finds_matches_at_ref() {
        // 造一个裸仓库（与生产一致）：先在工作区提交，再 push 进 bare
        let tmp = tempfile::tempdir().unwrap();
        let bare = tmp.path().join("repo.git");
        let wd = tmp.path().join("work");
        std::fs::create_dir_all(&wd).unwrap();
        run(
            tmp.path(),
            &["init", "--bare", "-q", "-b", "main", "repo.git"],
        );
        run(&wd, &["init", "-q", "-b", "main"]);
        std::fs::write(
            wd.join("a.txt"),
            "hello WORLD\nthe world spins\nhello again\n",
        )
        .unwrap();
        std::fs::write(wd.join("b.rs"), "fn main() { let world = 1; }\n").unwrap();
        run(&wd, &["add", "-A"]);
        run(&wd, &["commit", "-qm", "init"]);
        run(&wd, &["remote", "add", "origin", bare.to_str().unwrap()]);
        run(&wd, &["push", "-q", "origin", "main"]);

        let disk = bare.to_str().unwrap();
        // 大小写不敏感命中 a.txt 两行 + b.rs 一行
        let r = grep(disk, "world", "main", 100).unwrap();
        assert_eq!(r.total_lines, 3, "应命中 3 行, got {:?}", r.files);
        let a = r.files.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!(a.lines.len(), 2);
        assert_eq!(a.lines[0].line_no, 1);

        // 无命中返回空、不报错
        let none = grep(disk, "zzz-no-such", "main", 100).unwrap();
        assert!(none.files.is_empty());
        assert_eq!(none.total_lines, 0);

        // 截断生效
        let capped = grep(disk, "world", "main", 2).unwrap();
        assert!(capped.truncated);
        assert_eq!(capped.total_lines, 2);
    }
}
