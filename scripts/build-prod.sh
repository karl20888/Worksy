#!/usr/bin/env bash
# Worksy 生产构建脚手架：一把梭出 release 二进制 + 前端 dist
#
# 用法：
#   ./scripts/build-prod.sh                # 同时跑 cargo build --release + pnpm build
#   ./scripts/build-prod.sh backend        # 只构建后端
#   ./scripts/build-prod.sh admin          # 只构建前端

set -euo pipefail

WORKSY_ROOT="${WORKSY_ROOT:-/home/karl/Working/creation/working}"
BACKEND_DIR="$WORKSY_ROOT/backend"
ADMIN_DIR="$WORKSY_ROOT/apps/admin"
EXCALIDRAW_DIR="$WORKSY_ROOT/apps/excalidraw"

TARGET="${1:-all}"

build_backend() {
  echo "=== cargo build --release (worksy-backend) ==="
  (cd "$BACKEND_DIR" && cargo build --release)
  echo "✅ backend release 二进制 → $BACKEND_DIR/target/release/worksy-backend"
}

build_excalidraw() {
  echo "==> building apps/excalidraw (iter/3)..."
  if [[ ! -d "$EXCALIDRAW_DIR/node_modules" ]]; then
    echo "📦 excalidraw/node_modules 不存在，先 pnpm install --frozen-lockfile"
    (cd "$EXCALIDRAW_DIR" && pnpm install --frozen-lockfile)
  fi
  (cd "$EXCALIDRAW_DIR" && pnpm build)
  echo "✅ excalidraw dist → $EXCALIDRAW_DIR/dist"
}

build_admin() {
  echo "=== pnpm build (admin) ==="
  if [[ ! -d "$ADMIN_DIR/node_modules" ]]; then
    echo "📦 admin/node_modules 不存在，先 pnpm install"
    (cd "$ADMIN_DIR" && pnpm install)
  fi
  (cd "$ADMIN_DIR" && pnpm build)
  echo "✅ admin dist → $ADMIN_DIR/dist"
}

case "$TARGET" in
  all)
    build_backend
    build_excalidraw
    build_admin
    echo ""
    echo "🚀 接下来：./scripts/start-services.sh --prod"
    echo "提示: 启动 backend 时设置 EXCALIDRAW_STATIC_DIR=\$PWD/apps/excalidraw/dist"
    ;;
  backend|b) build_backend ;;
  excalidraw|exc|e) build_excalidraw ;;
  admin|a|front|frontend) build_admin ;;
  *)
    echo "Usage: $0 [all|backend|excalidraw|admin]"
    exit 1
    ;;
esac
