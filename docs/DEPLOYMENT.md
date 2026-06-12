# Worksy 生产部署与备份指南

> 适用 v0.7.0+。Worksy 是单 Rust 进程 + 单 PostgreSQL 的极简架构，部署的全部心智负担就是：**一个二进制、一个数据库、一个 storage 目录**。

## 1. 生产 .env 清单

```bash
# ---- 必改 ----
DATABASE_URL=postgres://worksy:<强密码>@<db-host>:5432/worksy
JWT_SECRET=<openssl rand -hex 32 的产物>        # release 构建检测到占位值/短于32字节会拒绝启动
ALLOWED_ORIGINS=https://worksy.example.com      # CORS 白名单（逗号分隔）；不设=全放行，仅限开发

# ---- 推荐 ----
HOST=0.0.0.0
PORT=8080
STATIC_DIR=/opt/worksy/dist                     # 形态 A（单进程同域）时设置
UPLOAD_DIR=/var/lib/worksy/uploads              # 默认 ./storage/uploads，生产建议放独立数据盘

# ---- 可选：SMTP（不配则邮件停 pending，站内通知不受影响） ----
SMTP_HOST=smtp.example.com
SMTP_PORT=587
SMTP_USER=no-reply@example.com
SMTP_PASS=<密码>
SMTP_FROM=Worksy <no-reply@example.com>

RUST_LOG=worksy_backend=info,sea_orm=warn,sqlx=warn
```

构建与启动：

```bash
cd backend && cargo build --release
./target/release/worksy-backend          # 建议交给 systemd 管理
```

systemd 单元示例（`/etc/systemd/system/worksy.service`）：

```ini
[Unit]
Description=Worksy backend
After=network.target postgresql.service

[Service]
WorkingDirectory=/opt/worksy
EnvironmentFile=/opt/worksy/.env
ExecStart=/opt/worksy/worksy-backend
Restart=on-failure
User=worksy

[Install]
WantedBy=multi-user.target
```

## 2. 两种部署形态

### 形态 A：单进程同域（推荐，最省事）

前端构建产物直接交给后端托管，天然同域、无 CORS 问题：

```bash
cd apps/admin && pnpm install && pnpm build     # 产出 dist/
# .env 设 STATIC_DIR=/path/to/dist，后端自动挂 / 并做 SPA fallback
```

### 形态 B：nginx 反代

前端静态托管 + `/api`、`/git` 反代到后端：

```nginx
server {
    listen 443 ssl;
    server_name worksy.example.com;

    root /opt/worksy/dist;
    index index.html;
    location / { try_files $uri $uri/ /index.html; }

    location ~ ^/(api|git)/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        # SSE（通知长连接）必需：
        proxy_buffering off;
        proxy_read_timeout 1h;
        # git push 大包体：
        client_max_body_size 200m;
    }
}
```

> 形态 B 必须把前端域名写进 `ALLOWED_ORIGINS`（若前后端不同域）。

## 3. 备份与恢复（三处持久化数据，缺一不可）

| 数据 | 位置 | 备份手段 | 丢了会怎样 |
|---|---|---|---|
| 业务数据 | PostgreSQL | `pg_dump` | 项目/工作项/文档/通知全没 |
| 附件与图片 | `storage/uploads/`（或 UPLOAD_DIR） | 文件级备份 | 附件、头像、文档插图全裂 |
| **Git 裸仓库** | `storage/repos/` | 文件级备份 | **团队代码没了**，pg_dump 救不了 |

cron 示例（每日 3 点全量，保留 14 天）：

```bash
#!/usr/bin/env bash
# /opt/worksy/backup.sh
set -euo pipefail
TS=$(date +%Y%m%d-%H%M)
DEST=/backup/worksy
mkdir -p "$DEST"
pg_dump "$DATABASE_URL" | gzip > "$DEST/db-$TS.sql.gz"
tar czf "$DEST/uploads-$TS.tar.gz" -C /opt/worksy/storage uploads
tar czf "$DEST/repos-$TS.tar.gz"   -C /opt/worksy/storage repos
find "$DEST" -mtime +14 -delete
```

```cron
0 3 * * * /opt/worksy/backup.sh >> /var/log/worksy-backup.log 2>&1
```

恢复步骤：

1. 停服：`systemctl stop worksy`
2. 恢复库：`gunzip -c db-<TS>.sql.gz | psql "$DATABASE_URL"`（先建空库）
3. 恢复文件：把两个 tar 解回 `storage/`
4. 起服并验证：登录 → 打开带附件的工作项 → `git clone` 任一仓库

> ⚠️ `llm_providers.api_key` 在库里是明文（API 响应层已打码不回传），**备份文件本身要按密级保管**。

## 4. 上线检查清单

- [ ] `JWT_SECRET` 已换强随机值（release 构建会强制检查，但别等它拦）
- [ ] `ALLOWED_ORIGINS` 已设为前端域名（形态 B）
- [ ] 用 boss/boss123 登录后：**立即在「个人设置」改掉密码**（或在「用户管理」新建真实超管后禁用 boss）
- [ ] 「参数设置」→ 关闭「开放注册」，新成员改由「用户管理」创建
- [ ] 按需设置「AI 调用限流」（默认 0 = 不限流）
- [ ] 备份 cron 已就位并演练过一次恢复
- [ ] SMTP 已配置（可选）；未配置时邮件停 pending 属预期
- [ ] HTTPS 已启用（PAT 与 JWT 都走 Bearer/Basic，明文 HTTP 等于裸奔）

## 5. 已知边界

- 单进程架构：横向扩容需先解决 SSE 广播与 AI 限流窗口的进程内状态（当前内存态，重启清零可接受）
- `system_settings` 仅 org=1 生效（多租户预留未启用）
- 忘记密码无邮件自助链路：找超管在「用户管理」里重置
