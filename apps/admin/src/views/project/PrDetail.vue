<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GitPullRequest, MessageSquare, Check, GitMerge, AlertTriangle, Pencil, XCircle, ArrowLeft } from 'lucide-vue-next'
import { DiffView, DiffModeEnum } from '@git-diff-view/vue'
import '@git-diff-view/vue/styles/diff-view.css'
import { UiButton, UiInput, UiTextarea, UiDialog, UiBadge, UiAvatar, toast, confirmDialog } from '@/ui'
import {
  getPull, listPullCommits, getPullDiff, createReview, listPullComments, createComment,
  setCommentResolved, mergePull, updatePull, PR_STATUS_LABEL, REVIEW_STATE_LABEL, prStatusColor,
  type MergeConflictError, type MergeStrategy,
  type PrDetail as PrDetailDto, type PrComment, type ReviewState,
} from '@/api/pulls'
import { getRepo, type CommitItem, type FileDiff, type RepoListItem } from '@/api/repos'
import { streamPrSummary } from '@/api/ai'
import { errMsg } from '@/api/client'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import RichViewer from '@/components/rich/RichViewer.vue'
import RepoTabs from './RepoTabs.vue'
import { Sparkles } from 'lucide-vue-next'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))
const repoId = computed(() => Number(route.params.repoId))
const prId = computed(() => Number(route.params.prId))
const repo = ref<RepoListItem | null>(null)

function backToList() {
  router.push({ name: 'project-repo-pulls', params: { id: projectId.value, repoId: repoId.value } })
}

const projectStore = useProjectStore()
const authStore = useAuthStore()

const tab = ref<'overview' | 'commits' | 'changes' | 'review'>('overview')
const pull = ref<PrDetailDto | null>(null)
const commits = ref<CommitItem[]>([])
const files = ref<FileDiff[]>([])
const comments = ref<PrComment[]>([])

const newOverviewComment = ref('')
const reviewState = ref<ReviewState>('approved')
const reviewBody = ref('')
const submitting = ref(false)

// 当前用户在该项目的角色 ≥ ROLE_DEV 才可写（审批/评论/合并）。
// 复用 projectStore.memberOf(userId) 取当前用户成员行 + authStore.isSuperAdmin。
const ROLE_RANK: Record<string, number> = {
  owner: 5, pm: 4, dev: 3, qa: 3, po: 2, guest: 1,
}
const canWrite = computed(() => {
  if (authStore.isSuperAdmin) return true
  const m = projectStore.memberOf(authStore.user?.id)
  return !!m && (ROLE_RANK[m.role] ?? 0) >= ROLE_RANK.dev
})

// 编辑标题/描述：后端 update_pull 仅需 member（本页仅成员可达，故 open 即可编辑）。
// 关闭 PR：后端限「作者本人 / owner / pm / 超管」，与编辑拆开门控。
const isAuthor = computed(() => !!pull.value && pull.value.author_id === authStore.user?.id)
const canClose = computed(
  () => authStore.isSuperAdmin || isAuthor.value || projectStore.canManage,
)

const hasChangesRequested = computed(() =>
  (pull.value?.reviews ?? []).some((r) => r.state === 'changes_requested'),
)
const overviewComments = computed(() => comments.value.filter((c) => !c.file_path))

// 行内评论按 file_path 聚合，供 Changes 视图展示。
const inlineByFile = computed(() => {
  const map: Record<string, PrComment[]> = {}
  for (const c of comments.value) {
    if (c.file_path) (map[c.file_path] ??= []).push(c)
  }
  return map
})

// 重新拉取详情 + 评论（M5 合并后也复用此函数刷新状态）。
async function reload() {
  pull.value = await getPull(prId.value)
  comments.value = await listPullComments(prId.value)
  // 确保当前项目上下文（含成员）已进，供 canWrite 计算。enter 内部按 current.id 幂等。
  if (pull.value) {
    await projectStore.enter(pull.value.project_id)
  }
  if (!repo.value) {
    getRepo(repoId.value).then((r) => (repo.value = r)).catch(() => {})
  }
}
async function loadCommits() {
  commits.value = (await listPullCommits(prId.value)).commits
}
async function loadDiff() {
  files.value = (await getPullDiff(prId.value)).files
}

function switchTab(t: typeof tab.value) {
  tab.value = t
  if (t === 'commits' && !commits.value.length) loadCommits()
  if (t === 'changes' && !files.value.length) loadDiff()
}

async function submitOverviewComment() {
  if (!newOverviewComment.value.trim()) return
  submitting.value = true
  try {
    await createComment(prId.value, { body: newOverviewComment.value.trim() })
    newOverviewComment.value = ''
    comments.value = await listPullComments(prId.value)
    toast.success('已评论')
  } catch (e) {
    toast.error(errMsg(e, '评论失败'))
  } finally {
    submitting.value = false
  }
}

// ── 行内评论新增 + resolve（iter/15）────────────────────
// 每个文件一个新增表单态：{ line, body }
const inlineDraft = ref<Record<string, { line: string; body: string }>>({})
function draftFor(path: string) {
  if (!inlineDraft.value[path]) inlineDraft.value[path] = { line: '', body: '' }
  return inlineDraft.value[path]
}
async function submitInlineComment(path: string) {
  const d = draftFor(path)
  const line = Number(d.line)
  if (!Number.isInteger(line) || line < 1) {
    toast.warning('请填写有效的行号')
    return
  }
  if (!d.body.trim()) {
    toast.warning('评论内容不能为空')
    return
  }
  submitting.value = true
  try {
    await createComment(prId.value, { body: d.body.trim(), file_path: path, line_number: line })
    inlineDraft.value[path] = { line: '', body: '' }
    comments.value = await listPullComments(prId.value)
    toast.success('已添加行内评论')
  } catch (e) {
    toast.error(errMsg(e, '评论失败'))
  } finally {
    submitting.value = false
  }
}
// ── PR AI 摘要（iter/16）────────────────────────────────
const aiSummary = ref('')
const aiLoading = ref(false)
let aiAbort: AbortController | null = null
async function runAiSummary() {
  aiAbort?.abort() // 防重复点击叠加多条 SSE
  aiAbort = new AbortController()
  aiSummary.value = ''
  aiLoading.value = true
  try {
    await streamPrSummary(
      prId.value,
      {
        onDelta: (t) => (aiSummary.value += t),
        onDone: () => (aiLoading.value = false),
        onError: (m) => {
          toast.error(m)
          aiLoading.value = false
        },
      },
      aiAbort.signal,
    )
  } catch {
    aiLoading.value = false
  } finally {
    aiLoading.value = false
  }
}

async function toggleResolved(c: PrComment) {
  try {
    await setCommentResolved(c.id, !c.resolved)
    comments.value = await listPullComments(prId.value)
  } catch (e) {
    toast.error(errMsg(e, '操作失败'))
  }
}

async function submitReview() {
  submitting.value = true
  try {
    await createReview(prId.value, {
      state: reviewState.value,
      body: reviewBody.value.trim() || undefined,
    })
    reviewBody.value = ''
    await reload()
    toast.success('已提交审批')
    tab.value = 'overview'
  } catch (e) {
    toast.error(errMsg(e, '提交失败'))
  } finally {
    submitting.value = false
  }
}

// 把后端 FileDiff 转成 @git-diff-view 的 data 入参（unified hunks 字符串模式）。
// diffData 形如 { oldFile:{fileName,content}, newFile:{fileName,content}, hunks: string[] }。
function toDiffData(f: FileDiff) {
  const hunkStrs = f.hunks.map((h) => {
    const lines = h.lines.map((l) => `${l.origin}${l.content}`).join('\n')
    return `${h.header}\n${lines}`
  })
  return {
    oldFile: { fileName: f.old_path, content: '' },
    newFile: { fileName: f.new_path, content: '' },
    hunks: hunkStrs,
  }
}

onMounted(reload)
onBeforeUnmount(() => aiAbort?.abort()) // 离开页面中断未完成的 AI 摘要 SSE，防连接泄漏

// ── 合并区交互态（M5）────────────────────────────────────────
const merging = ref(false)
const conflictFiles = ref<string[]>([])
const showConflict = ref(false)
const mergeStrategy = ref<MergeStrategy>('merge')

async function onMerge() {
  merging.value = true
  try {
    const res = await mergePull(pull.value!.id, mergeStrategy.value)
    toast.success('合并成功')
    if (res.work_item_review_approved) {
      toast.success('关联工作项已标记代码评审通过')
    }
    await reload()
  } catch (e) {
    const conflict = e as MergeConflictError
    if (conflict && conflict.kind === 'conflict') {
      conflictFiles.value = conflict.files
      showConflict.value = true
    }
    // 其它错误已由 client 拦截器 toast，无需重复
  } finally {
    merging.value = false
  }
}

// ── 编辑 / 关闭 PR（M5 补缺）──────────────────────────
const editOpen = ref(false)
const editForm = ref({ title: '', description: '' })

function openEdit() {
  if (!pull.value) return
  editForm.value = { title: pull.value.title, description: pull.value.description ?? '' }
  editOpen.value = true
}

async function onSaveEdit() {
  if (!pull.value) return
  if (!editForm.value.title.trim()) {
    toast.warning('标题不能为空')
    return
  }
  submitting.value = true
  try {
    await updatePull(pull.value.id, {
      title: editForm.value.title.trim(),
      description: editForm.value.description.trim() || null,
    })
    editOpen.value = false
    await reload()
    toast.success('已保存')
  } catch (e) {
    toast.error(errMsg(e, '保存失败'))
  } finally {
    submitting.value = false
  }
}

async function onClose() {
  if (!pull.value) return
  const ok = await confirmDialog({
    title: '关闭 PR',
    message: `确定关闭 #${pull.value.number}「${pull.value.title}」？关闭后可由作者重新开启需另行处理，且不会合并任何代码。`,
    confirmText: '关闭 PR',
    type: 'warning',
  })
  if (!ok) return
  submitting.value = true
  try {
    await updatePull(pull.value.id, { status: 'closed' })
    await reload()
    toast.success('PR 已关闭')
  } catch (e) {
    toast.error(errMsg(e, '关闭失败'))
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="p-6 space-y-4">
    <RepoTabs
      :project-id="projectId"
      :repo-id="repoId"
      :repo-name="repo?.name"
      :repo-slug="repo?.slug"
      active="pulls"
    />

    <template v-if="pull">
      <button
        type="button"
        class="inline-flex items-center gap-1 text-xs text-[var(--color-primary)] hover:underline"
        @click="backToList"
      >
        <ArrowLeft :size="13" /> 返回 PR 列表
      </button>

      <div class="flex items-center gap-2 flex-wrap">
        <GitPullRequest class="w-5 h-5 shrink-0" :class="prStatusColor(pull.status)" />
        <h2 class="text-lg font-medium text-[var(--color-text)]">
          <span class="text-[var(--color-text-faint)] mr-1">#{{ pull.number }}</span>{{ pull.title }}
        </h2>
        <UiBadge>{{ PR_STATUS_LABEL[pull.status] }}</UiBadge>
        <div class="flex-1" />
        <template v-if="pull.status === 'open'">
          <UiButton variant="ghost" size="sm" :disabled="submitting" @click="openEdit">
            <Pencil :size="14" /> 编辑
          </UiButton>
          <UiButton
            v-if="canClose"
            variant="ghost"
            size="sm"
            class="!text-[var(--color-danger)]"
            :disabled="submitting"
            @click="onClose"
          >
            <XCircle :size="14" /> 关闭
          </UiButton>
        </template>
      </div>
      <div class="text-sm text-[var(--color-text-muted)] font-mono">{{ pull.source_branch }} → {{ pull.target_branch }}</div>

      <div class="flex gap-1 border-b border-[var(--color-border)]">
        <button
          v-for="t in (['overview','commits','changes','review'] as const)"
          :key="t"
          type="button"
          class="px-3 py-2 text-sm -mb-px border-b-2 transition-colors"
          :class="tab === t
            ? 'border-[var(--color-primary)] text-[var(--color-primary)]'
            : 'border-transparent text-[var(--color-text-muted)] hover:text-[var(--color-text)]'"
          @click="switchTab(t)"
        >
          {{ { overview: '概览', commits: '提交', changes: '变更', review: '评审' }[t] }}
        </button>
      </div>

      <!-- 概览 -->
      <section v-if="tab === 'overview'" class="space-y-4">
        <!-- AI 摘要 -->
        <div class="flex items-center gap-2">
          <UiButton variant="secondary" size="sm" :loading="aiLoading" @click="runAiSummary">
            <Sparkles :size="14" /> AI 摘要
          </UiButton>
          <span class="text-xs text-[var(--color-text-faint)]">根据代码 diff 生成变更摘要/风险/评审建议</span>
        </div>
        <div
          v-if="aiSummary || aiLoading"
          class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface-soft)] p-4"
        >
          <RichViewer v-if="aiSummary" :model-value="aiSummary" />
          <span v-else class="text-sm text-[var(--color-text-faint)]">AI 生成中…</span>
        </div>

        <p v-if="pull.description" class="whitespace-pre-wrap text-sm text-[var(--color-text-soft)]">{{ pull.description }}</p>
        <RouterLink
          v-if="pull.work_item_key"
          :to="{ name: 'work-item-page', params: { id: pull.work_item_id } }"
          class="inline-block text-sm text-[var(--color-primary)] hover:underline"
        >
          关联工作项：{{ pull.work_item_key }}
        </RouterLink>

        <div>
          <h4 class="text-sm font-medium mb-1 text-[var(--color-text)]">审批汇总</h4>
          <div v-if="!pull.reviews.length" class="text-xs text-[var(--color-text-faint)]">暂无审批</div>
          <ul v-else class="space-y-1">
            <li v-for="r in pull.reviews" :key="r.reviewer_id" class="text-sm flex items-center gap-2">
              <Check v-if="r.state === 'approved'" class="w-4 h-4 text-emerald-600" />
              <UiAvatar :name="r.reviewer_user?.display_name ?? ('用户' + r.reviewer_id)" :src="r.reviewer_user?.avatar_url ?? null" :size="18" />
              <span :class="r.state === 'changes_requested' ? 'text-amber-600' : 'text-[var(--color-text-muted)]'">
                {{ r.reviewer_user?.display_name ?? ('用户#' + r.reviewer_id) }}：{{ REVIEW_STATE_LABEL[r.state] ?? r.state }}
              </span>
            </li>
          </ul>
          <p v-if="hasChangesRequested" class="text-xs text-amber-600 mt-1">存在「请求修改」，合并需谨慎</p>
        </div>

        <div>
          <h4 class="text-sm font-medium mb-1 flex items-center gap-1 text-[var(--color-text)]">
            <MessageSquare class="w-4 h-4" /> 概览评论
          </h4>
          <ul class="space-y-2">
            <li v-for="c in overviewComments" :key="c.id" class="text-sm bg-[var(--color-surface-soft)] rounded-lg px-3 py-2">
              <div class="text-xs text-[var(--color-text-faint)] flex items-center gap-1">
                <UiAvatar :name="c.author_user?.display_name ?? ('用户' + c.author_id)" :src="c.author_user?.avatar_url ?? null" :size="16" />
                {{ c.author_user?.display_name ?? ('用户#' + c.author_id) }} · {{ c.created_at }}
              </div>
              <div class="whitespace-pre-wrap text-[var(--color-text)] mt-1">{{ c.body }}</div>
            </li>
          </ul>
          <div v-if="canWrite" class="mt-2 space-y-2">
            <UiTextarea v-model="newOverviewComment" placeholder="写下评论…" :rows="2" />
            <div class="text-right">
              <UiButton variant="primary" size="sm" :disabled="submitting" @click="submitOverviewComment">评论</UiButton>
            </div>
          </div>
        </div>

        <!-- 合并区 -->
        <div class="mt-4 rounded-lg border border-[var(--color-border)] p-4 bg-[var(--color-surface)]">
          <template v-if="pull.status === 'open'">
            <div v-if="hasChangesRequested" class="mb-2 flex items-center gap-1 text-sm text-amber-600">
              <AlertTriangle :size="16" />
              <span>有评审要求修改，请确认后再合并</span>
            </div>
            <div v-if="canWrite" class="flex items-center gap-3 flex-wrap">
              <UiButton variant="primary" :loading="merging" @click="onMerge">
                <GitMerge :size="16" /> {{ mergeStrategy === 'squash' ? 'Squash 合并' : '合并 PR' }}
              </UiButton>
              <label class="flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]">
                <input
                  type="checkbox"
                  :checked="mergeStrategy === 'squash'"
                  @change="mergeStrategy = ($event.target as HTMLInputElement).checked ? 'squash' : 'merge'"
                />
                squash（压成一条提交）
              </label>
            </div>
            <p v-else class="text-sm text-[var(--color-text-muted)]">仅开发及以上角色可合并</p>
          </template>
          <template v-else-if="pull.status === 'merged'">
            <div class="flex items-center gap-2 text-sm text-violet-600">
              <GitMerge :size="16" />
              <span>已合并</span>
              <code v-if="pull.merge_commit_sha" class="rounded bg-[var(--color-surface-soft)] px-1.5 py-0.5 text-xs text-[var(--color-text-muted)]">
                {{ pull.merge_commit_sha.slice(0, 8) }}
              </code>
            </div>
          </template>
          <template v-else>
            <UiBadge>已关闭</UiBadge>
          </template>
        </div>

        <!-- 冲突对话框 -->
        <UiDialog :open="showConflict" title="存在合并冲突" @update:open="showConflict = $event">
          <div class="space-y-3 text-sm">
            <p class="text-[var(--color-text-muted)]">以下文件存在冲突，请在本地解决后 push 到源分支再合并：</p>
            <ul class="max-h-48 overflow-auto rounded bg-[var(--color-surface-soft)] p-2 font-mono text-xs">
              <li v-for="f in conflictFiles" :key="f" class="text-rose-600">{{ f }}</li>
            </ul>
            <pre class="rounded bg-[var(--color-surface-soft)] border border-[var(--color-border)] p-3 text-xs text-[var(--color-text)] overflow-auto">git fetch origin
git checkout {{ pull.source_branch }}
git merge origin/{{ pull.target_branch }}
# 解决冲突后
git push origin {{ pull.source_branch }}</pre>
          </div>
          <template #footer>
            <UiButton variant="ghost" @click="showConflict = false">知道了</UiButton>
          </template>
        </UiDialog>
      </section>

      <!-- 提交 -->
      <section v-else-if="tab === 'commits'" class="space-y-1">
        <div v-if="!commits.length" class="text-sm text-[var(--color-text-faint)]">无提交</div>
        <ul v-else class="divide-y divide-[var(--color-border)] border border-[var(--color-border)] rounded-lg overflow-hidden">
          <li v-for="c in commits" :key="c.sha" class="px-3 py-2 text-sm text-[var(--color-text)]">
            <span class="font-mono text-xs text-[var(--color-text-faint)] mr-2">{{ c.short_sha }}</span>{{ c.summary }}
            <span class="text-xs text-[var(--color-text-faint)] ml-2">{{ c.author_user?.display_name ?? c.author_name }}</span>
          </li>
        </ul>
      </section>

      <!-- 变更 -->
      <section v-else-if="tab === 'changes'" class="space-y-4">
        <div v-if="!files.length" class="text-sm text-[var(--color-text-faint)]">无变更</div>
        <div v-for="f in files" :key="f.new_path ?? f.old_path ?? ''" class="border border-[var(--color-border)] rounded-lg overflow-hidden">
          <div class="px-3 py-1.5 bg-[var(--color-surface-soft)] text-xs font-mono flex items-center justify-between text-[var(--color-text)]">
            <span>{{ f.new_path ?? f.old_path }}</span>
            <span class="text-[var(--color-text-faint)]">{{ f.status }}</span>
          </div>
          <div v-if="f.is_binary" class="px-3 py-4 text-xs text-[var(--color-text-faint)]">二进制文件已变更</div>
          <div v-else-if="f.truncated" class="px-3 py-4 text-xs text-[var(--color-text-faint)]">diff 过大已截断</div>
          <DiffView
            v-else
            :data="toDiffData(f)"
            :diff-view-mode="DiffModeEnum.Unified"
            :diff-view-highlight="true"
          />
          <!-- 行内评论展示 + resolve -->
          <ul v-if="inlineByFile[f.new_path ?? f.old_path ?? '']?.length" class="px-3 py-2 space-y-1 border-t border-[var(--color-border)]">
            <li
              v-for="c in inlineByFile[f.new_path ?? f.old_path ?? '']"
              :key="c.id"
              class="text-xs rounded px-2 py-1 border-l-2 bg-[var(--color-surface-soft)] flex items-start gap-2"
              :class="c.resolved ? 'border-emerald-500 opacity-60' : 'border-amber-500'"
            >
              <span class="flex-1 min-w-0">
                <span class="text-[var(--color-text-faint)]">L{{ c.line_number }} {{ c.author_user?.display_name ?? ('用户#' + c.author_id) }}：</span>
                <span :class="c.resolved ? 'line-through' : ''">{{ c.body }}</span>
                <span v-if="c.resolved" class="ml-1 text-emerald-600">✓已解决</span>
              </span>
              <button
                v-if="canWrite"
                type="button"
                class="shrink-0 text-[var(--color-primary)] hover:underline"
                @click="toggleResolved(c)"
              >
                {{ c.resolved ? '重开' : '标记已解决' }}
              </button>
            </li>
          </ul>
          <!-- 行内评论新增（canWrite，按文件+行号） -->
          <div v-if="canWrite && !f.is_binary && !f.truncated" class="px-3 py-2 border-t border-[var(--color-border)] flex items-end gap-2">
            <div class="w-20">
              <label class="block text-[10px] text-[var(--color-text-faint)] mb-0.5">行号</label>
              <UiInput v-model="draftFor(f.new_path ?? f.old_path ?? '').line" type="number" placeholder="L#" />
            </div>
            <div class="flex-1">
              <UiInput v-model="draftFor(f.new_path ?? f.old_path ?? '').body" placeholder="对该行加评论…" />
            </div>
            <UiButton variant="secondary" size="sm" :disabled="submitting" @click="submitInlineComment(f.new_path ?? f.old_path ?? '')">
              添加
            </UiButton>
          </div>
        </div>
      </section>

      <!-- 评审区 -->
      <section v-else class="space-y-3 max-w-md">
        <div v-if="!canWrite" class="text-sm text-[var(--color-text-faint)]">你在本项目无写权限，无法审批</div>
        <template v-else>
          <div class="flex gap-3 text-sm text-[var(--color-text)]">
            <label class="flex items-center gap-1">
              <input type="radio" name="pr-review-state" value="approved" v-model="reviewState" /> 批准
            </label>
            <label class="flex items-center gap-1">
              <input type="radio" name="pr-review-state" value="changes_requested" v-model="reviewState" /> 请求修改
            </label>
            <label class="flex items-center gap-1">
              <input type="radio" name="pr-review-state" value="commented" v-model="reviewState" /> 仅评论
            </label>
          </div>
          <UiTextarea v-model="reviewBody" placeholder="审批意见（可选）" :rows="3" />
          <UiButton variant="primary" :disabled="submitting" @click="submitReview">提交审批</UiButton>
        </template>
      </section>

      <!-- 编辑 PR 对话框 -->
      <UiDialog :open="editOpen" title="编辑 PR" @update:open="editOpen = $event">
        <div class="space-y-3">
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">标题</label>
            <UiInput v-model="editForm.title" placeholder="PR 标题" />
          </div>
          <div>
            <label class="block text-xs text-[var(--color-text-faint)] mb-1">描述</label>
            <UiTextarea v-model="editForm.description" placeholder="PR 描述（可选）" :rows="4" />
          </div>
        </div>
        <template #footer>
          <UiButton variant="ghost" @click="editOpen = false">取消</UiButton>
          <UiButton variant="primary" :disabled="submitting" @click="onSaveEdit">保存</UiButton>
        </template>
      </UiDialog>
    </template>
    <div v-else class="text-sm text-[var(--color-text-faint)] py-8 text-center">加载中…</div>
  </div>
</template>
