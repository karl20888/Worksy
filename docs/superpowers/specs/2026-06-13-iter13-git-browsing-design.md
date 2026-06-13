# iter/13 设计：代码托管「门面与浏览」做厚（套餐①）

> 2026-06-13 · 由用户"git 这块太敷衍，仿照 GitHub/GitLab/Gitee"驱动。先做了 85 项能力差距矩阵盘点，用户选定从「门面与浏览」套餐开刀（套餐② 评审治理 / 套餐③ 闭环差异化留后续迭代）。

## 背景

Worksy 内置 Git Server 主干（建仓/clone-push/文件浏览/提交历史/PR 全生命周期/三态评审/PAT/commit 关联工作项）端到端可用，table-stakes 基本全绿。但缺"让仓库看着像个成熟代码站"的门面层：打开仓库一片空（无 README）、不知道怎么 clone（无地址展示）、到处显示"用户#id"（git 身份没映射到真人）、无 tag/blame/文件历史/文件查找。本迭代补齐这一层。

## 目标范围（9 项）

### 1. README 渲染
- **后端**：`GET /repos/:id/readme?ref=<可选,默认仓库默认分支>` → `{ path, content }` 或 404。大小写不敏感查根目录 `README.md` / `readme.md` / `README`（优先 .md）。复用 `repo_browse` 的 tree+blob 能力，新增薄封装。权限：`ensure_member`。
- **前端**：RepoDetail.vue 代码 tab 顶部（文件树上方）渲染 README，复用文档模块现成 markdown 渲染组件 + 净化（防 XSS）。无 README 不显示该区。
- **取舍**：v1 不重写 README 内相对路径图片（少见，留后续）。

### 2. clone 地址一键复制
- **后端**：无需改（clone URL = `{origin}/git/{project_key}/{repo_slug}.git`）。
- **前端**：RepoDetail.vue 头部显示 HTTP clone 地址（`项目key` 取自 projectStore.current.key，`slug` 取自 repo）+ 复制按钮 + 一行提示"用户名任意、密码用个人访问令牌"并链到 `/settings/git-tokens`。

### 3. 身份映射（干掉"用户#id"）
- **后端**：新增 `services/git_identity.rs`（或在 repo_browse 内）批量解析工具：
  - commit：`author_email` 大小写不敏感匹配 `users.email`（未软删），命中回 `{ id, display_name, username, avatar_url }`，否则 None。
  - PR：`pr_review.reviewer_id` / `pr_comment.author_id` / `pull_request.author_id` 按 id 批量查 users。
  - 在以下响应 DTO 增字段（**只增不改原字段**，向后兼容）：
    - CommitItem / CommitDetail 增 `author_user: ResolvedUser | null`
    - PrDetail 的 reviews 项增 `reviewer_user`，overview_comments / 行内 comments 项增 `author_user`，PR 本身增 `author_user`
  - `ResolvedUser = { id, display_name, username, avatar_url }`
- **前端**：PrDetail.vue（评审汇总/概览评论/行内评论/PR 作者）、CommitList.vue / CommitDetail.vue 把 `用户#id` 换成 `UiAvatar(:src=avatar_url) + display_name`，回退显示 git 原始名（commit）或"未知用户"（孤儿 id）。
- **取舍**：不做"一个人绑多个 git 邮箱"的认领 UI。

### 4. tag / Release 列表
- **后端**：`GET /repos/:id/tags` → `[{ name, target_sha, short_sha, message?, tagger_name?, tagged_at? }]`（git2 枚举 `refs/tags/*`，轻量 tag 与 annotated tag 都支持，按时间或名排序）。权限 `ensure_member`。
- **前端**：RepoDetail.vue 加「标签」子 tab 或区段，列出 tag，点击可按该 tag 浏览代码（走 ref 切换）。
- **取舍**：只做 tag 列表 + 按 tag 浏览，**不做** 完整 Release 页（发版说明 + 产物附件上传）。

### 5. 按 tag / 任意 commit 浏览
- **后端**：现有浏览接口（tree/blob/commits/commit_detail）的 `ref` 参数确认走 `revparse_single`，能解析分支/tag/sha；如当前仅按分支名 lookup，需扩展到通用 ref 解析。
- **前端**：BranchSwitcher.vue → RefSwitcher（分支 + 标签分组下拉，并允许粘贴 sha）。currentRef 贯穿文件浏览/提交列表。

### 6. blame 逐行追溯
- **后端**：`GET /repos/:id/blame?ref=&path=` → `{ path, ref, lines: [{ line_no, content, commit_sha, short_sha, author_name, author_user?, committed_at }] }`。git2 `Repository::blame_file`。超大文件（沿用 blob 的 5MB 阈值）拒绝并回提示。权限 `ensure_member`。
- **前端**：BlobViewer.vue 加「blame」切换，逐行左侧显示提交短 sha + 作者（hover 显完整信息），连续同提交的行合并显示。

### 7. 单文件历史
- **后端**：`GET /repos/:id/file-history?ref=&path=&page=` → 与 commits 列表同结构，但只含改动过该 path 的提交（revwalk + 逐提交 diff 过滤 path，或 git2 等价）。分页同 commits（PER_PAGE=30 + has_more）。权限 `ensure_member`。
- **前端**：BlobViewer.vue / 文件视图加「历史」入口，复用 CommitList 展示。

### 8. 仓库内文件名查找
- **后端**：`GET /repos/:id/files?ref=` → `{ ref, paths: string[], truncated: bool }`，递归遍历 tree 收集全部文件路径，封顶（如 5000 条，超则 truncated=true 并 log）。权限 `ensure_member`。
- **前端**：RepoFileBrowser.vue 顶部加文件查找框（仿 GitHub 按 `t`），前端对返回路径做模糊过滤，点击跳到该文件。

### 9. 行号锚点 / 选区永久链接
- **前端**（纯前端）：BlobViewer.vue 每行带行号 + `id="L{n}"` 锚点；点击行号选中并写 URL hash `#L10`，shift 点选区 `#L10-L20`；进入时按 hash 高亮并滚动到位。

## 受影响文件

**后端**：
- `entity/` 无新表（git_identity 是查询逻辑，非新表）
- 新增 `services/git_identity.rs`（身份批量解析）
- 改 `services/repo_browse.rs`（tags / blame / file-history / files / 通用 ref 解析；CommitItem/CommitDetail 加 author_user）
- 改 `handlers/repos.rs`（新增 readme / tags / blame / file-history / files handler）
- 改 `handlers/pulls.rs`（PR / review / comment DTO 加 resolved user）
- 改 `lib.rs`（注册 5 个新路由）

**前端**：
- 改 `api/repos.ts`（getReadme / listTags / getBlame / getFileHistory / listFiles + CommitItem 加 author_user 类型）
- 改 `api/pulls.ts`（DTO 加 resolved user 类型）
- 改 `views/project/RepoDetail.vue`（README 区 / clone 地址 / 标签区 / RefSwitcher 接线）
- 改 `views/project/RepoFileBrowser.vue`（文件查找框）
- 改 `views/project/BlobViewer.vue`（blame 切换 / 文件历史入口 / 行号锚点）
- 改 `views/project/CommitList.vue`、`CommitDetail.vue`（身份映射展示）
- 改 `views/project/PrDetail.vue`（身份映射展示）
- 改/升级 `views/project/BranchSwitcher.vue` → RefSwitcher（分支+标签）
- 复用 `@/ui` 的 UiAvatar、文档模块 markdown 渲染组件

## 明确不做（本迭代边界）
保护分支 / 合并审批门 / squash（→ 套餐②）；完整 Release 页（说明+产物）；compare 任意两点 diff；网页建/删分支；语言统计 / 贡献图 / 热力图；代码全文搜索；SSH；Webhook；Web IDE；Fork；LFS；多 git 邮箱认领 UI；README 相对路径图片重写。

## 测试与交付
- 后端：新接口/纯函数全带单测——README 大小写查找、tags 解析、blame 行映射、file-history path 过滤、files 封顶、身份映射（命中/未命中/孤儿 id）。现有测试保持绿，验证用 `cargo test --lib`。
- 前端：`pnpm type-check` / `lint` / `build` 全退出码 0。
- **浏览器实测每个入口真能点到用到**（README 渲染出来、clone 能复制、用户显示真名头像、tag 能切、blame 能看、文件历史能开、文件查找能定位、行锚点能分享）——不验到能用不算完。
- 双 reviewer（rust-axum-reviewer / vue-ui-reviewer）审，发现项修复后重跑硬信号。
- 切 iter/13，小步提交（feat/fix(iter/13) 前缀），完工等用户浏览器验收 → ff 回 dev。

## 风险
- ref 通用解析若现有浏览接口写死按分支 lookup，需小心改造别破坏既有分支浏览（单测 + 浏览器双保险）。
- 身份映射 DTO 加字段须只增不改，前端老路径不受影响。
- blame / file-history 在大仓大文件上有性能开销，靠大小/分页封顶兜底。
