# scripts/

Worksy 一键启停 & 构建脚本。参考邻居 `amis-ai/shared/scripts/start-services.sh` 的设计。

**核心好处**：服务通过 `nohup` + `setsid` 启动并 reparent 到 init，关掉终端 / 关掉 Claude 会话窗口都不会带走服务。

## 一览

| 脚本 | 作用 |
|---|---|
| `start-services.sh` | 主控：start / stop / restart / status / check / logs |
| `build-prod.sh`    | 生产构建：`cargo build --release` + `pnpm build` |
| `logs.sh`          | tail 后端 / 前端日志的快捷入口 |
| `seed-demo.py`     | 既有的 demo 数据种子（独立工具） |

## 日常用法

```bash
# 启动开发栈（PG + backend + admin + excalidraw dev）
./scripts/start-services.sh

# 看状态（端口 + /api/health 探测）
./scripts/start-services.sh status

# tail 日志
./scripts/logs.sh                 # 同时 tail backend + admin + excalidraw
./scripts/logs.sh backend         # 只看后端
./scripts/logs.sh admin           # 只看前端
./scripts/logs.sh excalidraw      # 只看画板子应用

# 改完代码重启（自动 mtime 比对、按需 cargo build）
./scripts/start-services.sh restart

# 停服务（PostgreSQL 默认保留）
./scripts/start-services.sh stop
./scripts/start-services.sh stop --stop-db    # 连 PG 容器一起停
```

## 模式开关

| 开关 | 作用 |
|---|---|
| `--prod` | 跳过 admin dev，让 backend 用 `STATIC_DIR` 单端口托管 `apps/admin/dist`（访问入口变为 `:18090`） |
| `--no-admin` | 只起后端，不起 vite dev |
| `--no-excalidraw` | 不起 excalidraw 画板子应用（画板编辑器将不可用） |
| `--no-db` | 跳过 docker compose（PG 已在跑或用别的方式管理） |
| `--rebuild` | 强制 cargo build / pnpm build（忽略 mtime 判断） |
| `--no-rebuild` | 跳过所有 build（哪怕二进制不存在） |
| `--stop-db` | stop 时连 PostgreSQL 容器一起停 |

环境变量 `WORKSY_REBUILD=always|never|auto` 等价于上面三个 rebuild 开关。

## 生产单端口部署演示

```bash
./scripts/build-prod.sh                       # 一把梭出 release 二进制 + 前端 dist
./scripts/start-services.sh --prod            # 单端口托管，访问 http://localhost:18090
```

## 日志位置

`/tmp/worksy-logs/`（可通过 `WORKSY_LOG_DIR` 覆盖）：
- `backend.log` — Rust backend stdout/stderr
- `admin.log`   — Vite dev server 日志

## 端口约定

- `:5434` — PostgreSQL（docker compose）
- `:18090` — Rust backend
- `:5273` — Admin Vite dev
- `:5274` — Excalidraw 画板子应用（admin 代理 `/excalidraw` 到这里；漏启动则画板报 500）

## 启动前体检

```bash
./scripts/start-services.sh check
```

会逐项检查 Docker、PG 容器、cargo、backend 二进制、backend/.env、pnpm、node_modules、端口冲突。

## 设计要点

- **会话独立**：用 `nohup + setsid + disown`，子进程脱离当前 shell 进程组与会话
- **按需 rebuild**：比对 `src/*.rs` 和 `Cargo.toml` 的 mtime 与二进制 mtime，源码新则自动 `cargo build`
- **端口检测优先 `ss`**：兜底 `nc`，规避 OpenBSD nc 在 v6 优先解析时误判 v4-only listener 的已知 bug
- **cwd 切到 backend**：用 `env --chdir`，让 `dotenvy` 能正确读到 `backend/.env`
- **健康探测**：start_all 结尾会 poll `/api/health` 与 admin 首页，最多等 30s 等服务真正暖
