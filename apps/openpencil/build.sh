#!/usr/bin/env bash
# 构建 OpenPencil 设计子应用 dist：clone pin 版 A → apply Worksy 子路径 patch → vite build --base=/openpencil/
# 用法：./apps/openpencil/build.sh
#
# 为什么要 patch：A(open-pencil) 假设自己独占根路径 `/`，嵌进 Worksy 的 /openpencil/ 子路径会一连串 404。
# worksy-subpath.patch 修正了 3 处 base 路径假设（router / canvaskit wasm / 字体），详见该文件。
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
UPSTREAM="$DIR/upstream"
REPO="https://github.com/open-pencil/open-pencil.git"
PIN="4bc1698e9359fd395c9cc57c158c96bc19d8add4"   # open-pencil v0.13.2；patch 针对此 commit，升级前务必重新核对 patch

# 1. 准备 A 源码（pin commit，幂等）
[[ -d "$UPSTREAM/.git" ]] || git clone "$REPO" "$UPSTREAM"
git -C "$UPSTREAM" fetch origin "$PIN"
git -C "$UPSTREAM" checkout -f "$PIN"        # reset 已跟踪文件（弃上次 patch 的修改）
# 关键：清掉未跟踪文件——补丁含「新增文件」(src/app/worksy/*、tests/worksy/*)，
# 上次 apply 产出的是未跟踪文件、checkout -f 删不掉；不清则本次 apply 撞 "already exists"。
# clean -fd 只清未跟踪且非忽略的文件（node_modules/dist 被 .gitignore 保护、不受影响）；字体随后 step 2.5 重拷。
git -C "$UPSTREAM" clean -fd -q

# 2. 打 Worksy 子路径 patch
git -C "$UPSTREAM" apply "$DIR/worksy-subpath.patch"

# 2.5 自托管中文字体（修中文豆腐块）：拷进 public，被 vite 打进 dist；fonts.ts 的 BUNDLED_FONTS 引用它。
#     上游 checkout -f 会清掉工作树,故每次构建都从 Worksy 受控的 assets 复制,保证可复现。
cp -f "$DIR/assets/worksy-cjk-sc.ttf" "$UPSTREAM/public/worksy-cjk-sc.ttf"

# 3. 构建 dist（base 必须 /openpencil/，否则子路径资源全 404）
( cd "$UPSTREAM" && bun install && bun run build:packages && bunx vite build --base=/openpencil/ )

# 4. 同步 dist → apps/openpencil/dist（backend 由 OPENPENCIL_STATIC_DIR 托管）
#    先清空：vite 产物是 hash 文件名，不清会历次累积成垃圾（旧 index-*.js 越堆越多）
rm -rf "$DIR/dist"
mkdir -p "$DIR/dist"
cp -rf "$UPSTREAM/dist/." "$DIR/dist/"
echo "✅ OpenPencil dist 就绪 → $DIR/dist （open-pencil@$PIN + worksy-subpath.patch）"
