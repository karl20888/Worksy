#!/usr/bin/env bash
# 实时 tail Worksy 服务日志的小帮手
# 用法：./scripts/logs.sh [backend|admin|excalidraw|all]   默认 all

exec "$(dirname "$0")/start-services.sh" logs "${1:-all}"
