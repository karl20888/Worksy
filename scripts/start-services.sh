#!/usr/bin/env bash
# Worksy 一键启停脚本（参考 amis-ai/shared/scripts/start-services.sh）
#
# 用法：
#   ./scripts/start-services.sh                # 启动开发栈（postgres + backend + admin + excalidraw dev）
#   ./scripts/start-services.sh start          # 同上
#   ./scripts/start-services.sh stop           # 停 backend + admin + excalidraw（postgres 默认保留）
#   ./scripts/start-services.sh restart        # 停后重启
#   ./scripts/start-services.sh status         # 端口 + 健康探测
#   ./scripts/start-services.sh check          # 启动前体检（依赖、镜像、二进制等）
#   ./scripts/start-services.sh logs [backend|admin|excalidraw]   # tail 日志
#
# 模式开关：
#   --prod                  生产单端口模式：跳过 admin dev，让 backend 托管 dist
#   --no-admin              只启动 backend，不启动 admin（适合纯接口联调）
#   --no-excalidraw         不启动 excalidraw 子应用（画板编辑器会不可用）
#   --no-db                 跳过 docker compose（PG 已在跑或用别的方式管理）
#   --rebuild               强制 cargo build / pnpm build
#   --no-rebuild            跳过所有 build（哪怕二进制不存在也不 build）
#   --stop-db               stop 时连 PostgreSQL 容器一起停（默认保留数据库）
#
# 设计要点：
#   - 服务通过 nohup 启动，日志写 /tmp/worksy-logs/，关掉终端 / 关掉 Claude 会话窗口都不影响
#   - 按需 cargo build：根据 src/*.rs 与二进制 mtime 比对
#   - 端口检测优先用 ss，兜底 nc（OpenBSD nc 在 v6 优先解析时会误判 v4-only listener）
#   - 子进程用 env --chdir 切到 backend 目录，让 dotenvy 能读到 backend/.env

set -uo pipefail

WORKSY_ROOT="${WORKSY_ROOT:-/home/karl/Working/creation/working}"
LOG_DIR="${WORKSY_LOG_DIR:-/tmp/worksy-logs}"
mkdir -p "$LOG_DIR"

BACKEND_DIR="$WORKSY_ROOT/backend"
ADMIN_DIR="$WORKSY_ROOT/apps/admin"
EXCALIDRAW_DIR="$WORKSY_ROOT/apps/excalidraw"
OPENPENCIL_DIR="$WORKSY_ROOT/apps/openpencil"
BACKEND_BIN="$BACKEND_DIR/target/debug/worksy-backend"
BACKEND_BIN_RELEASE="$BACKEND_DIR/target/release/worksy-backend"

BACKEND_PORT="${BACKEND_PORT:-18090}"
ADMIN_PORT="${ADMIN_PORT:-5273}"
EXCALIDRAW_PORT="${EXCALIDRAW_PORT:-5274}"
PG_PORT="${PG_PORT:-5434}"

# REBUILD 策略：auto（默认）/ always / never
REBUILD_MODE="${WORKSY_REBUILD:-auto}"
PROD_MODE="no"
START_ADMIN="yes"
START_EXCALIDRAW="yes"
START_DB="yes"
STOP_DB="no"

# ---------- 工具函数 ----------

is_port_listening() {
  local port="$1"
  if command -v ss >/dev/null 2>&1; then
    ss -lnt "sport = :$port" 2>/dev/null | grep -q LISTEN
    return
  fi
  nc -z localhost "$port" 2>/dev/null
}

# 找出 crate 源码中最新 mtime（只看 .rs / Cargo.toml）
crate_latest_mtime() {
  local dir="$1"
  if [[ ! -d "$dir/src" ]]; then
    echo 0
    return
  fi
  find "$dir/src" "$dir/Cargo.toml" -type f \( -name '*.rs' -o -name 'Cargo.toml' \) -printf '%T@\n' 2>/dev/null \
    | sort -rn | head -1 | cut -d. -f1
}

need_rebuild_backend() {
  [[ "$REBUILD_MODE" == "always" ]] && return 0
  [[ "$REBUILD_MODE" == "never" ]] && return 1
  local bin="$BACKEND_BIN"
  [[ "$PROD_MODE" == "yes" ]] && bin="$BACKEND_BIN_RELEASE"
  [[ ! -x "$bin" ]] && return 0
  local bin_mtime src_mtime
  bin_mtime=$(stat -c '%Y' "$bin" 2>/dev/null || echo 0)
  src_mtime=$(crate_latest_mtime "$BACKEND_DIR")
  [[ "$src_mtime" -gt "$bin_mtime" ]]
}

# admin 是否需要 build（仅 prod 模式生效；dev 模式跑 vite，无需预编译）
need_rebuild_admin() {
  [[ "$PROD_MODE" != "yes" ]] && return 1
  [[ "$REBUILD_MODE" == "always" ]] && return 0
  [[ "$REBUILD_MODE" == "never" ]] && return 1
  local dist="$ADMIN_DIR/dist/index.html"
  [[ ! -f "$dist" ]] && return 0
  local dist_mtime src_mtime
  dist_mtime=$(stat -c '%Y' "$dist" 2>/dev/null || echo 0)
  src_mtime=$(find "$ADMIN_DIR/src" "$ADMIN_DIR/index.html" "$ADMIN_DIR/package.json" \
              -type f -printf '%T@\n' 2>/dev/null | sort -rn | head -1 | cut -d. -f1)
  [[ "$src_mtime" -gt "$dist_mtime" ]]
}

cargo_build_backend() {
  if need_rebuild_backend; then
    local args=""
    [[ "$PROD_MODE" == "yes" ]] && args="--release"
    echo "🔨 [rebuild] worksy-backend（$([ -n "$args" ] && echo release || echo debug)）"
    if ! (cd "$BACKEND_DIR" && cargo build $args); then
      echo "❌ cargo build 失败"
      exit 1
    fi
  else
    echo "✓  worksy-backend 二进制是新的（跳过 cargo build）"
  fi
}

pnpm_build_admin() {
  if need_rebuild_admin; then
    echo "🔨 [rebuild] admin dist（pnpm build）"
    if ! (cd "$ADMIN_DIR" && pnpm build); then
      echo "❌ pnpm build 失败"
      exit 1
    fi
  else
    [[ "$PROD_MODE" == "yes" ]] && echo "✓  admin dist 是新的（跳过 pnpm build）"
  fi
}

# ---------- 启动 ----------

start_db() {
  if [[ "$START_DB" != "yes" ]]; then
    echo "=== 跳过 PostgreSQL 启动（--no-db）==="
    return
  fi
  if is_port_listening "$PG_PORT"; then
    echo "=== PostgreSQL :$PG_PORT 已在跑，跳过 ==="
    return
  fi
  echo "=== 启动 PostgreSQL (docker compose, :$PG_PORT) ==="
  (cd "$WORKSY_ROOT" && docker compose up -d postgres)
  # 等 pg ready
  local elapsed=0
  while (( elapsed < 30 )); do
    if PGPASSWORD=worksy pg_isready -h localhost -p "$PG_PORT" -U worksy >/dev/null 2>&1; then
      echo "  ⏱  PostgreSQL ready in ${elapsed}s"
      return 0
    fi
    sleep 1
    elapsed=$((elapsed + 1))
  done
  echo "  ⚠️  PostgreSQL 等了 30s 仍未 ready，继续启动后续服务（backend 可能首次连接失败）"
}

start_backend() {
  if is_port_listening "$BACKEND_PORT"; then
    echo "⚠️  backend 端口 :$BACKEND_PORT 已被占用，跳过启动"
    return
  fi
  local bin="$BACKEND_BIN"
  [[ "$PROD_MODE" == "yes" ]] && bin="$BACKEND_BIN_RELEASE"
  if [[ ! -x "$bin" ]]; then
    echo "❌ backend 二进制不存在：$bin"
    echo "   先 cargo build$([ "$PROD_MODE" == "yes" ] && echo " --release")"
    return 1
  fi

  # prod 模式：自动注入 STATIC_DIR 让 backend 托管前端
  # OpenPencil 设计子应用：dev+prod 都由 backend 托管 vendored 静态 dist（无独立 dev server）
  local extra_env="OPENPENCIL_STATIC_DIR=$OPENPENCIL_DIR/dist"
  if [[ "$PROD_MODE" == "yes" ]]; then
    extra_env="$extra_env STATIC_DIR=$ADMIN_DIR/dist EXCALIDRAW_STATIC_DIR=$EXCALIDRAW_DIR/dist"
  fi

  # nohup + env --chdir：会话关闭也不影响；cwd 切到 backend 让 dotenvy 读 .env
  nohup env --chdir="$BACKEND_DIR" \
    $extra_env \
    "$bin" \
    > "$LOG_DIR/backend.log" 2>&1 &
  local pid=$!
  disown "$pid" 2>/dev/null || true
  echo "✅ backend 启动 (PID $pid, log $LOG_DIR/backend.log, port $BACKEND_PORT$([ "$PROD_MODE" == "yes" ] && echo ", 单端口托管 dist"))"
  sleep 1
}

start_admin() {
  if [[ "$START_ADMIN" != "yes" ]]; then
    echo "=== 跳过 admin 启动（--no-admin 或 --prod）==="
    return
  fi
  if is_port_listening "$ADMIN_PORT"; then
    echo "⚠️  admin 端口 :$ADMIN_PORT 已被占用，跳过启动"
    return
  fi
  if [[ ! -d "$ADMIN_DIR/node_modules" ]]; then
    echo "❌ admin 依赖未安装：$ADMIN_DIR/node_modules 不存在"
    echo "   先 cd $ADMIN_DIR && pnpm install"
    return 1
  fi
  if ! command -v pnpm >/dev/null 2>&1; then
    echo "❌ 找不到 pnpm，先 npm i -g pnpm 或用 corepack enable"
    return 1
  fi

  # 注意：vite dev 默认会拉起一堆子进程；用 setsid 起一个独立进程组方便 stop 整组干掉
  nohup setsid env --chdir="$ADMIN_DIR" \
    pnpm dev \
    > "$LOG_DIR/admin.log" 2>&1 &
  local pid=$!
  disown "$pid" 2>/dev/null || true
  echo "✅ admin 启动 (PID $pid, log $LOG_DIR/admin.log, port $ADMIN_PORT)"
  sleep 2
}

start_excalidraw() {
  if [[ "$START_EXCALIDRAW" != "yes" ]]; then
    echo "=== 跳过 excalidraw 启动（--no-excalidraw 或 --prod）==="
    return
  fi
  if is_port_listening "$EXCALIDRAW_PORT"; then
    echo "⚠️  excalidraw 端口 :$EXCALIDRAW_PORT 已被占用，跳过启动"
    return
  fi
  if [[ ! -d "$EXCALIDRAW_DIR/node_modules" ]]; then
    echo "❌ excalidraw 依赖未安装：$EXCALIDRAW_DIR/node_modules 不存在"
    echo "   先 cd $EXCALIDRAW_DIR && pnpm install"
    return 1
  fi
  if ! command -v pnpm >/dev/null 2>&1; then
    echo "❌ 找不到 pnpm，先 npm i -g pnpm 或用 corepack enable"
    return 1
  fi

  # 画板编辑器：独立 React + Vite 子应用，跑在 :$EXCALIDRAW_PORT；admin 的 vite 把 /excalidraw
  # 代理到这里。漏启动则 admin 代理连不上 → /excalidraw 返 500，前端表现为"画板功能失效"。
  # predev 钩子会自动把字体/语言包从 node_modules 复制到 public（自托管，不依赖外网 CDN）。
  nohup setsid env --chdir="$EXCALIDRAW_DIR" \
    pnpm dev \
    > "$LOG_DIR/excalidraw.log" 2>&1 &
  local pid=$!
  disown "$pid" 2>/dev/null || true
  echo "✅ excalidraw 启动 (PID $pid, log $LOG_DIR/excalidraw.log, port $EXCALIDRAW_PORT)"
  sleep 2
}

wait_for_health() {
  local label="$1" url="$2" pattern="$3" max="${4:-30}"
  local elapsed=0
  while (( elapsed < max )); do
    if curl -s --max-time 1 "$url" 2>/dev/null | grep -q "$pattern"; then
      echo "  ⏱  $label warmed in ${elapsed}s"
      return 0
    fi
    sleep 1
    elapsed=$((elapsed + 1))
  done
  echo "  ⚠️  $label 等了 ${elapsed}s 仍未 ready（$url 没命中 \"$pattern\"）"
  return 1
}

start_all() {
  [[ "$PROD_MODE" == "yes" ]] && START_ADMIN="no"
  [[ "$PROD_MODE" == "yes" ]] && START_EXCALIDRAW="no"

  echo "=== Worksy 启动 (mode=$([ "$PROD_MODE" == "yes" ] && echo prod || echo dev), rebuild=$REBUILD_MODE) ==="
  if [[ "$REBUILD_MODE" != "never" ]]; then
    cargo_build_backend
    pnpm_build_admin
  fi
  start_db
  start_backend
  start_admin
  start_excalidraw

  echo ""
  wait_for_health "backend" "http://localhost:$BACKEND_PORT/api/health" '"ok"' 30
  if [[ "$START_ADMIN" == "yes" ]]; then
    wait_for_health "admin"   "http://localhost:$ADMIN_PORT/"               "<!" 30
  fi
  if [[ "$START_EXCALIDRAW" == "yes" ]]; then
    wait_for_health "excalidraw" "http://localhost:$EXCALIDRAW_PORT/excalidraw/" "<!" 30
  fi
  echo ""
  status
  echo ""
  echo "📂 日志目录：$LOG_DIR"
  echo "   tail -f $LOG_DIR/backend.log"
  [[ "$START_ADMIN" == "yes" ]] && echo "   tail -f $LOG_DIR/admin.log"
  [[ "$START_EXCALIDRAW" == "yes" ]] && echo "   tail -f $LOG_DIR/excalidraw.log"
  if [[ "$PROD_MODE" == "yes" ]]; then
    echo "🌐 访问入口：http://localhost:$BACKEND_PORT/"
  else
    echo "🌐 访问入口：http://localhost:$ADMIN_PORT/"
  fi
}

# ---------- 停止 ----------

stop_all() {
  echo "=== 停止 Worksy 服务 ==="
  # backend：按二进制名杀
  for name in worksy-backend; do
    if pkill -x "$name" 2>/dev/null; then
      echo "🛑 已停 $name"
    fi
  done
  # admin / vite：按端口释放（vite 是 node 子进程，名字不稳）
  if fuser -k -n tcp "$ADMIN_PORT" 2>/dev/null; then
    echo "🛑 已释放 admin :$ADMIN_PORT"
  fi
  if fuser -k -n tcp "$EXCALIDRAW_PORT" 2>/dev/null; then
    echo "🛑 已释放 excalidraw :$EXCALIDRAW_PORT"
  fi
  if fuser -k -n tcp "$BACKEND_PORT" 2>/dev/null; then
    echo "🛑 已释放 backend :$BACKEND_PORT"
  fi
  # 兜底清残留 vite / esbuild 子进程（admin 是 setsid 起的，按 PGID 杀更稳但 fuser 已覆盖端口）
  pkill -f "vite.*$ADMIN_DIR" 2>/dev/null && echo "🛑 兜底清掉 admin vite 残留" || true
  pkill -f "vite.*$EXCALIDRAW_DIR" 2>/dev/null && echo "🛑 兜底清掉 excalidraw vite 残留" || true

  if [[ "$STOP_DB" == "yes" ]]; then
    echo "🛑 停 PostgreSQL 容器"
    (cd "$WORKSY_ROOT" && docker compose stop postgres)
  fi
  echo "✅ 停止完成"
}

# ---------- 状态 ----------

status() {
  echo "=== 端口状态 ==="
  # PostgreSQL
  if is_port_listening "$PG_PORT"; then
    if PGPASSWORD=worksy pg_isready -h localhost -p "$PG_PORT" -U worksy >/dev/null 2>&1; then
      echo "  ✅ :$PG_PORT postgres UP (pg_isready OK)"
    else
      echo "  ⚠️  :$PG_PORT postgres 端口 UP 但 pg_isready 失败"
    fi
  else
    echo "  ❌ :$PG_PORT postgres DOWN"
  fi
  # Backend
  if is_port_listening "$BACKEND_PORT"; then
    local body
    body=$(curl -s --max-time 2 "http://localhost:$BACKEND_PORT/api/health" 2>/dev/null || true)
    if echo "$body" | grep -q '"ok"'; then
      echo "  ✅ :$BACKEND_PORT backend UP (/api/health OK)"
    elif [[ -z "$body" ]]; then
      echo "  ⚠️  :$BACKEND_PORT backend 端口 UP 但 /api/health 无响应（启动中？）"
    else
      echo "  ⚠️  :$BACKEND_PORT 被其他进程占用：$body"
    fi
  else
    echo "  ❌ :$BACKEND_PORT backend DOWN"
  fi
  # Admin (vite dev)
  if is_port_listening "$ADMIN_PORT"; then
    echo "  ✅ :$ADMIN_PORT admin UP"
  else
    echo "  ❌ :$ADMIN_PORT admin DOWN"
  fi
  # Excalidraw (画板子应用 vite dev)
  if is_port_listening "$EXCALIDRAW_PORT"; then
    echo "  ✅ :$EXCALIDRAW_PORT excalidraw UP"
  else
    echo "  ❌ :$EXCALIDRAW_PORT excalidraw DOWN（画板编辑器不可用）"
  fi
}

# ---------- 体检 ----------

check() {
  local fail=0
  echo "=== Worksy 启动依赖体检 ==="

  # 1. Docker daemon
  if docker info >/dev/null 2>&1; then
    echo "  ✅ Docker daemon 可达"
  else
    echo "  ❌ Docker daemon 不可达。systemctl start docker / 启动 Docker Desktop"
    fail=1
  fi

  # 2. PostgreSQL（容器是否在跑）
  if docker ps --filter "name=worksy-postgres" --format '{{.Status}}' 2>/dev/null | grep -q Up; then
    echo "  ✅ worksy-postgres 容器 running"
  else
    echo "  ⚠️  worksy-postgres 容器未启动（首次启动会自动 docker compose up -d）"
  fi

  # 3. Rust 工具链
  if command -v cargo >/dev/null 2>&1; then
    echo "  ✅ cargo 可用：$(cargo --version 2>&1 | head -1)"
  else
    echo "  ❌ cargo 不可用，先装 rustup"
    fail=1
  fi

  # 4. Backend 二进制
  if [[ -x "$BACKEND_BIN" ]] || [[ -x "$BACKEND_BIN_RELEASE" ]]; then
    [[ -x "$BACKEND_BIN" ]] && echo "  ✅ worksy-backend (debug) 存在"
    [[ -x "$BACKEND_BIN_RELEASE" ]] && echo "  ✅ worksy-backend (release) 存在"
  else
    echo "  ⚠️  worksy-backend 二进制都不存在（启动时会自动 cargo build）"
  fi

  # 5. Backend .env
  if [[ -f "$BACKEND_DIR/.env" ]]; then
    echo "  ✅ backend/.env 存在"
  else
    echo "  ❌ backend/.env 缺失。cp backend/.env.example backend/.env"
    fail=1
  fi

  # 6. pnpm + node_modules
  if command -v pnpm >/dev/null 2>&1; then
    echo "  ✅ pnpm 可用：$(pnpm --version 2>&1 | head -1)"
  else
    echo "  ❌ pnpm 不可用。npm i -g pnpm 或 corepack enable"
    fail=1
  fi
  if [[ -d "$ADMIN_DIR/node_modules" ]]; then
    echo "  ✅ admin/node_modules 已安装"
  else
    echo "  ❌ admin/node_modules 缺失。cd apps/admin && pnpm install"
    fail=1
  fi
  if [[ -d "$EXCALIDRAW_DIR/node_modules" ]]; then
    echo "  ✅ excalidraw/node_modules 已安装"
  else
    echo "  ❌ excalidraw/node_modules 缺失。cd apps/excalidraw && pnpm install"
    fail=1
  fi

  # 7. 端口冲突提示
  for port in "$PG_PORT" "$BACKEND_PORT" "$ADMIN_PORT" "$EXCALIDRAW_PORT"; do
    if is_port_listening "$port"; then
      echo "  ⚠️  :$port 已被占用（如要 fresh start 先 stop）"
    fi
  done

  echo ""
  if [[ $fail -eq 0 ]]; then
    echo "✅ 体检通过，可以 ./scripts/start-services.sh start"
    return 0
  else
    echo "❌ 体检发现 $fail 项致命问题，先修了再启动"
    return 1
  fi
}

# ---------- 日志 ----------

logs() {
  local target="${1:-all}"
  case "$target" in
    backend|b)
      tail -F "$LOG_DIR/backend.log"
      ;;
    admin|a|front|frontend)
      tail -F "$LOG_DIR/admin.log"
      ;;
    excalidraw|exc|e)
      tail -F "$LOG_DIR/excalidraw.log"
      ;;
    all|"")
      tail -F "$LOG_DIR/backend.log" "$LOG_DIR/admin.log" "$LOG_DIR/excalidraw.log" 2>/dev/null
      ;;
    *)
      echo "未知日志目标: $target（可选 backend / admin / excalidraw / all）"
      return 1
      ;;
  esac
}

# ---------- 参数解析 ----------

CMD="start"
LOG_TARGET=""
for arg in "$@"; do
  case "$arg" in
    --prod)       PROD_MODE="yes" ;;
    --no-admin)   START_ADMIN="no" ;;
    --no-excalidraw) START_EXCALIDRAW="no" ;;
    --no-db)      START_DB="no" ;;
    --rebuild)    REBUILD_MODE="always" ;;
    --no-rebuild) REBUILD_MODE="never" ;;
    --stop-db)    STOP_DB="yes" ;;
    start|stop|restart|status|check|logs) CMD="$arg" ;;
    backend|admin|excalidraw|all|b|a|exc|e)
      [[ "$CMD" == "logs" ]] && LOG_TARGET="$arg" || { echo "未知参数: $arg"; exit 1; }
      ;;
    *)
      echo "未知参数: $arg"
      echo "Usage: $0 {start|stop|restart|status|check|logs} [--prod|--no-admin|--no-excalidraw|--no-db|--rebuild|--no-rebuild|--stop-db]"
      exit 1
      ;;
  esac
done

case "$CMD" in
  start)   start_all ;;
  stop)    stop_all ;;
  restart) stop_all; sleep 1; start_all ;;
  status)  status ;;
  check)   check ;;
  logs)    logs "$LOG_TARGET" ;;
  *) echo "Usage: $0 {start|stop|restart|status|check|logs}"; exit 1 ;;
esac
