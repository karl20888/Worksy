use std::process::Stdio;

use axum::body::{Body, Bytes};
use flate2::read::GzDecoder;
use futures::StreamExt;
use std::io::Read;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};
use tokio_util::io::ReaderStream;

use crate::error::ApiError;

/// pkt-line 封装：4 字节十六进制长度前缀（含自身 4 字节）+ payload。
pub fn pkt_line(s: &str) -> Vec<u8> {
    let n = s.len() + 4;
    let mut out = format!("{:04x}", n).into_bytes();
    out.extend_from_slice(s.as_bytes());
    out
}

/// flush-pkt。
pub const FLUSH_PKT: &[u8] = b"0000";

/// 跑 `git <verb> --stateless-rpc --advertise-refs <disk_path>`，收集 stdout。
/// verb = "upload-pack" | "receive-pack"。供 GET info/refs 用。
pub async fn advertise_refs(verb: &str, disk_path: &str) -> Result<Vec<u8>, ApiError> {
    let output = Command::new("git")
        .arg(verb)
        .arg("--stateless-rpc")
        .arg("--advertise-refs")
        .arg(disk_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git {verb} 失败: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let snippet: String = stderr.chars().take(512).collect();
        tracing::error!("git {verb} --advertise-refs 失败: {snippet}");
        return Err(ApiError::Internal(anyhow::anyhow!("git {verb} 失败")));
    }
    Ok(output.stdout)
}

/// 组装 info/refs 响应体：pkt("# service=git-<verb>\n") + flush + git advertise stdout。
pub fn info_refs_body(service: &str, advertise: Vec<u8>) -> Vec<u8> {
    let mut body = pkt_line(&format!("# service={service}\n"));
    body.extend_from_slice(FLUSH_PKT);
    body.extend_from_slice(&advertise);
    body
}

/// 处理 POST git-upload-pack / git-receive-pack：把 HTTP 请求体流式喂子进程 stdin，
/// 子进程 stdout 流式作为响应 Body。is_gzip=true 时先解压再喂。
///
/// **契约 C7：本函数只 spawn「喂 stdin」的 task，不在内部 wait 子进程。**
/// 返回 (resp_body, child)，由 handler 在 stdout 流被客户端读尽后调用
/// `child.wait().await`（reap 子进程并拿退出码），receive-pack 成功（exit 0）时
/// 在 handler 层做 ref 快照对比 + fire-and-forget push 钩子。
pub async fn run_service(
    verb: &str,
    disk_path: &str,
    git_protocol: Option<String>,
    is_gzip: bool,
    req_body: Body,
) -> Result<(Body, Child), ApiError> {
    let mut cmd = Command::new("git");
    cmd.arg(verb)
        .arg("--stateless-rpc")
        .arg(disk_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(proto) = git_protocol {
        cmd.env("GIT_PROTOCOL", proto);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("spawn git {verb} 失败: {e}")))?;

    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");

    // 喂 stdin 的 task：边读 HTTP body 边写。gzip 时聚合后 spawn_blocking 解压再写。
    tokio::spawn(async move {
        let mut stream = req_body.into_data_stream();
        if is_gzip {
            let mut compressed: Vec<u8> = Vec::new();
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(b) => compressed.extend_from_slice(&b),
                    Err(e) => {
                        tracing::warn!("读取 gzip 请求体失败: {e}");
                        return;
                    }
                }
            }
            let decoded = tokio::task::spawn_blocking(move || {
                let mut d = GzDecoder::new(&compressed[..]);
                let mut out = Vec::new();
                d.read_to_end(&mut out).map(|_| out)
            })
            .await;
            match decoded {
                Ok(Ok(bytes)) => {
                    let _ = stdin.write_all(&bytes).await;
                }
                other => tracing::warn!("gzip 解压失败: {other:?}"),
            }
        } else {
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(b) => {
                        if stdin.write_all(&b).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::warn!("读取请求体失败: {e}");
                        break;
                    }
                }
            }
        }
        let _ = stdin.shutdown().await;
    });

    let resp_body = Body::from_stream(ReaderStream::new(stdout).map(|r| {
        r.map(Bytes::from)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
    }));
    Ok((resp_body, child))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkt_line_service_upload_pack() {
        // spec 4.x：pkt_line("# service=git-upload-pack\n") == "001e# service=git-upload-pack\n"
        assert_eq!(
            pkt_line("# service=git-upload-pack\n"),
            b"001e# service=git-upload-pack\n".to_vec()
        );
    }

    #[test]
    fn pkt_line_short() {
        assert_eq!(pkt_line("a"), b"0005a".to_vec());
    }

    #[test]
    fn info_refs_body_starts_with_hex_hash() {
        let body = info_refs_body("git-upload-pack", b"00aarefdata".to_vec());
        // 客户端校验前 5 字节匹配 ^[0-9a-f]{4}#
        assert_eq!(&body[..5], b"001e#");
    }
}
