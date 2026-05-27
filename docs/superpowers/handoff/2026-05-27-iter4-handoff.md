# iter/4 接力文档（给新会话窗口的 Claude）

> 📌 你（新会话的 Claude）正在接手 Worksy 的 iter/4 实施。本文档自包含 — 看完它 + spec + plan + memory，就能立刻干活，不需要任何历史对话上下文。

---

## 0. 一句话总结

撤回 iter/1 引入的产品文档子系统主体 + 给 work_items 加 `review_status` 极简评审列 + 顺路把 iter/3 上 5 个跟 drawings 无关的真 bug fix cherry-pick 进来。**12 个 Task 已规划好，直接进 subagent-driven-development 执行。**

## 1. 你接手时的状态

| 项 | 值 |
|---|---|
| 当前分支 | `iter/4`（从 `dev` 切出，未合 dev） |
| 最新 commit | `4f9c7ed` docs(iter/4): plan |
| 上一 commit | `09f2006` docs(iter/4): spec |
| dev base | `bd8367b` merge: iter/2 完成 |
| iter/3 状态 | 分支保留，包含 drawings 实施 + 5 个 bug fix；**暂搁不合 dev** |

git 拓扑：
```
main      dd7d5c7  (冰封 @ v0.1.0)
release   dd7d5c7  (等下次封版)
dev       bd8367b  (iter/1+2 已合)
iter/3    cc46db8 etc. (drawings 实施 + 5 fix，搁置中)
iter/4 ★  4f9c7ed   (你在这里，spec + plan 已写好)
```

## 2. 关键文档 — 看完这 3 个就齐了

| 文档 | 路径 | 用途 |
|---|---|---|
| 项目总览 | `CLAUDE.md`（项目根） | 必读：栈、约定、demo 账号 |
| iter/4 spec | `docs/superpowers/specs/2026-05-27-iter4-revert-iter1-design.md` | 298 行，11 节，定义"做什么/为什么/边界" |
| iter/4 plan | `docs/superpowers/plans/2026-05-27-iter4-revert-iter1.md` | 990 行，12 个 Task，每 Task 含步骤+代码+验证命令 |

加上 memory 索引：`~/.claude/projects/-home-karl-Working-creation-working/memory/MEMORY.md`，里面有：
- `feedback_git_flow.md`：main 冰封/release 封版/dev 长跑/iter/N 短跑
- `project_roadmap_post_v0_1.md`：路线图 6 大方向 + 已完成进度
- `feedback_iter1_revisit.md`：用户 2026-05-27 反馈 iter/1 不符预期的语境
- `feedback_iter4_handoff.md`：本文档的指针（如果你看到这条）

## 3. 用户决定的所有事（brainstorming 已收齐）

| # | 决策 | 落地方式 |
|---|---|---|
| A | Story 现有 RichEditor 描述区**够用**作为需求文档载体 | 不加模板、不扩大独占整页 |
| B | 评审实现 | work_items 加独立列 `review_status` (`pending`/`approved`/NULL) |
| C | 项目 Wiki | **整删**，用现有 `documents` 子系统替代 |
| 工作流 | iter/4 短跑分支 | spec → plan → 执行 → 合 dev |
| DB 清理 | bootstrap P8 启动时 `DROP TABLE IF EXISTS` + `DROP COLUMN IF EXISTS` | 一口气清干净（不可逆，demo 数据是 seed 出来的） |
| iter/3 5 个 fix | 顺路 cherry-pick 进 iter/4，一并合 dev | 见下方 §5 |
| 撤回按钮 | **不做**（YAGNI）| 误提交直接改 Story 文档 |

## 4. iter/3 上 5 个 bug fix（cherry-pick 用，Task 1）

按提交时间顺序：

```
cc46db8  chore(backend): ALL_BUG_STATUSES / is_valid_bug_status dead_code allow
186d3ec  fix(admin): UiSelect 兼容空值 placeholder option
1f13458  fix(admin): vite dev 加 Cache-Control: no-store
b224a61  fix(admin): RichEditor 改同步 import
957570e  fix(admin): router 全部改同步 import
```

这 5 个跟 drawings 主线无关，是浏览器/dev 稳定性修复。cherry-pick 命令在 plan Task 1。

## 5. 怎么开干

```
你: "我是新会话，接手 iter/4，先看现状"
```

按这个顺序：

1. **`cat docs/superpowers/handoff/2026-05-27-iter4-handoff.md`**（这个文档）
2. **`cat CLAUDE.md`**（项目栈+约定）
3. **`cat docs/superpowers/specs/2026-05-27-iter4-revert-iter1-design.md`**（spec 全文）
4. **`cat docs/superpowers/plans/2026-05-27-iter4-revert-iter1.md`**（plan 全文，每个 Task 都有完整代码）
5. **`git log --oneline -5`**（确认 git 状态）

确认无误后：

6. 调用 `superpowers:subagent-driven-development` skill
7. 按 plan 的 12 个 Task 顺序派 implementer subagent
8. Task 间走双关 review（spec compliance + code quality）
9. 完成全部 12 个 Task 后用 `superpowers:finishing-a-development-branch` skill 走合 dev 流程

## 6. 用户工作风格 / 习惯

- 中文对话，**亲切、活泼、可爱**风格，可以带点风趣的成语/谚语
- 决策快但喜欢逐步打磨，愿意慢工出细活
- 喜欢"边点边修"的 fast feedback loop
- 偶尔会从浏览器贴报错给你，期望你立刻定位 + 修
- 他用 `./scripts/start-services.sh start/stop/restart [--no-db]` 管理本地服务（不要主动重启）

## 7. 已知环境陷阱

| 现象 | 应对 |
|---|---|
| Docker daemon 在 WSL2 偶发挂 | 跑不起 PG 就跳过 DB 验证，cargo check + grep + git diff 静态校验顶上 |
| `Edit`/`Write` hook 经常误报"failed"但实际成功 | 用 `grep` 或 `Read` 验证文件内容确认 |
| bash `cd` 持久跨 Bash 调用 | 每个 Bash 调用前 `cd /home/karl/Working/creation/working` 或用绝对路径 |
| Vite HMR 偶发不热 reload `vite.config.ts` 变化 | 让用户 `./scripts/start-services.sh restart --no-db` 即可 |
| WorkItemDialog.vue 是大文件（900+ 行） | 修改时用 grep 定位行号，精确 Edit 避免误改 |
| 项目 hook 拦 commit message 含 `storage/uploads/` 字面量 | 描述附件目录改用"upload 目录"或"附件目录" |

## 8. 不要做（重要）

- ❌ **不要主动合 iter/4 → dev** — plan Task 12 是用户决策点，必须等他批准
- ❌ **不要把 iter/3 合 dev** — iter/3 暂搁，待 iter/4 稳定后用户再决定 rebase / 重做 / 丢弃
- ❌ **不要 commit 到 main 分支** — main 冰封于 v0.1.0
- ❌ **不要尝试 `docker compose up -d` 后期望它一定能起** — WSL2 上 daemon 可能挂；起不来就静态校验顶上
- ❌ **不要重复用户已经做过的工作**（spec、plan、cherry-pick commits 都已就位）
- ❌ **不要忘了每个 Task 后跑 cargo check + pnpm type-check 验证编译**

## 9. 进度跟踪（你接手时 todo 状态）

```
✅ iter/3 暂停（已决定，未合 dev）
✅ 浏览器端走遍前端 + bug fix 5 个（已 commit 在 iter/3 分支）
✅ iter/1 产品形态 review + iter/4 范围（用户反馈已收齐）
✅ iter/4 spec 落地 + self-review + 验收（commit 09f2006）
✅ writing-plans 起草实施计划（commit 4f9c7ed）
🔲 12 个 Task 执行（你来跑）
🔲 合 dev 提议（Task 12，等用户决定）
```

## 10. 接手第一条消息建议

如果用户对你说"开始干 iter/4" 或类似话，你的第一条回复应该：

1. 复述当前现状（iter/4 分支、spec + plan 已就位、12 task 待跑）
2. 启动 `superpowers:subagent-driven-development` skill
3. 不要急着派 Task 1 之前问"准备好了吗" — 直接开干，用户已经在等

如果用户对你说"接力"或"接手"，可以先做 git log -3 + cat 这个 handoff 文档来确认现场，然后报告"现状如上，开干？"

---

**祝你工作愉快，老板挺好相处的。慢工出细活，别急。** 🎯
