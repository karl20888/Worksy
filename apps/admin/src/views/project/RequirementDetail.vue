<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  Archive,
  ArrowLeft,
  CheckCircle2,
  Link2,
  Loader2,
  Pencil,
  RotateCcw,
  Send,
  XCircle,
} from 'lucide-vue-next'
import {
  UiButton,
  confirmDialog,
  promptDialog,
  toast,
} from '@/ui'
import RichViewer from '@/components/rich/RichViewer.vue'
import RequirementDialog from '@/components/RequirementDialog.vue'
import { DrawingLinkPanel } from '@/components/drawing'
import {
  addLink,
  approveRequirement,
  archiveRequirement,
  getRequirement,
  listLinks,
  listReviews,
  rejectRequirement,
  removeLink,
  reopenRequirement,
  REQUIREMENT_PRIORITY_META,
  REQUIREMENT_STATUS_META,
  submitRequirement,
  type LinkedStory,
  type Requirement,
  type RequirementReview,
} from '@/api/requirements'
import { listWorkItems, STATUS_META as WI_STATUS_META, type WorkItem } from '@/api/workItems'

const route = useRoute()
const router = useRouter()

const projectId = computed(() => Number(route.params.id))
const reqId = computed(() => Number(route.params.reqId))

const req = ref<Requirement | null>(null)
const reviews = ref<RequirementReview[]>([])
const links = ref<LinkedStory[]>([])
const candidateStories = ref<WorkItem[]>([])
const loading = ref(true)
const notFound = ref(false)
const editingDialog = ref(false)
const acting = ref(false)

async function refresh() {
  if (!Number.isFinite(reqId.value)) {
    notFound.value = true
    loading.value = false
    return
  }
  loading.value = true
  notFound.value = false
  try {
    const [r, rv, lk] = await Promise.all([
      getRequirement(reqId.value),
      listReviews(reqId.value),
      listLinks(reqId.value),
    ])
    req.value = r
    reviews.value = rv
    links.value = lk
  } catch (e) {
    console.error('[RequirementDetail] load failed', e)
    notFound.value = true
  } finally {
    loading.value = false
  }
}

async function loadCandidateStories() {
  if (!Number.isFinite(projectId.value)) return
  try {
    candidateStories.value = await listWorkItems(projectId.value, { type: 'story' })
  } catch (e) {
    console.error('[RequirementDetail] load stories failed', e)
  }
}

onMounted(async () => {
  await refresh()
  await loadCandidateStories()
})

// 路由参数变化时刷新（例如 detail 之间切换）
watch(reqId, async () => {
  await refresh()
})
watch(projectId, async () => {
  await loadCandidateStories()
})

// ============ 状态机操作 ============

async function withAction(fn: () => Promise<unknown>, successMsg: string) {
  if (acting.value) return
  acting.value = true
  try {
    await fn()
    toast.success(successMsg)
    await refresh()
  } finally {
    acting.value = false
  }
}

async function onSubmit() {
  const ok = await confirmDialog({
    title: '提交评审',
    message: '提交后状态将变为「评审中」，确认?',
    type: 'info',
  })
  if (!ok) return
  await withAction(() => submitRequirement(reqId.value), '已提交评审')
}

async function onApprove() {
  const ok = await confirmDialog({
    title: '批准需求',
    message: '批准后进入「已批准」状态，确认?',
    type: 'info',
  })
  if (!ok) return
  await withAction(() => approveRequirement(reqId.value), '已批准')
}

async function onReject() {
  const reason = await promptDialog({
    title: '驳回需求',
    message: '请填写驳回原因（驳回后将打回作者修改）',
    placeholder: '原因…',
    confirmText: '驳回',
  })
  if (reason === null) return
  const trimmed = reason.trim()
  if (!trimmed) {
    toast.error('驳回原因不能为空')
    return
  }
  await withAction(() => rejectRequirement(reqId.value, trimmed), '已驳回')
}

async function onArchive() {
  const ok = await confirmDialog({
    title: '归档需求',
    message: '归档后将不可再编辑（可重启为草稿），确认?',
    type: 'warning',
  })
  if (!ok) return
  await withAction(() => archiveRequirement(reqId.value), '已归档')
}

async function onReopen() {
  const ok = await confirmDialog({
    title: '重启需求',
    message: '将该需求重置为草稿状态，可继续修改后再次评审。',
    type: 'info',
  })
  if (!ok) return
  await withAction(() => reopenRequirement(reqId.value), '已重启为草稿')
}

// ============ 关联 Story ============

async function onAddLink(wiId: number) {
  if (acting.value) return
  acting.value = true
  try {
    await addLink(reqId.value, wiId)
    toast.success('已关联')
    await refresh()
  } finally {
    acting.value = false
  }
}

async function onRemoveLink(l: LinkedStory) {
  const ok = await confirmDialog({
    title: '解除关联',
    message: `确认解除与 ${l.key} ${l.title} 的关联?`,
    type: 'warning',
  })
  if (!ok) return
  if (acting.value) return
  acting.value = true
  try {
    await removeLink(reqId.value, l.work_item_id)
    toast.success('已解除')
    await refresh()
  } finally {
    acting.value = false
  }
}

// ============ 计算属性 ============

const canSubmit = computed(() => req.value?.status === 'draft')
const canApproveOrReject = computed(() => req.value?.status === 'reviewing')
const canArchive = computed(() => req.value?.status === 'approved')
const canReopen = computed(
  () => req.value?.status === 'rejected' || req.value?.status === 'archived',
)
const canEdit = computed(
  () => req.value?.status === 'draft' || req.value?.status === 'rejected',
)

const linkedSet = computed(() => new Set(links.value.map((l) => l.work_item_id)))
const availableStories = computed(() =>
  candidateStories.value.filter((s) => !linkedSet.value.has(s.id)),
)

const ACTION_LABELS: Record<RequirementReview['action'], string> = {
  submit: '提交评审',
  approve: '批准',
  reject: '驳回',
  archive: '归档',
  reopen: '重启为草稿',
}

const ACTION_COLORS: Record<RequirementReview['action'], string> = {
  submit: 'bg-blue-100 text-blue-700',
  approve: 'bg-emerald-100 text-emerald-700',
  reject: 'bg-rose-100 text-rose-700',
  archive: 'bg-slate-200 text-slate-700',
  reopen: 'bg-amber-100 text-amber-700',
}

function formatTime(ts: string) {
  try {
    return new Date(ts).toLocaleString('zh-CN', { hour12: false })
  } catch {
    return ts
  }
}

function gotoStory(wiId: number) {
  router.push({ name: 'work-item-page', params: { id: wiId } })
}
</script>

<template>
  <div class="min-h-full">
    <!-- Loading -->
    <div
      v-if="loading"
      class="p-12 flex items-center justify-center gap-2 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="16" class="animate-spin" />
      加载中…
    </div>

    <!-- Not Found -->
    <div
      v-else-if="notFound || !req"
      class="p-12 flex flex-col items-center justify-center gap-3 text-sm text-[var(--color-text-muted)]"
    >
      <div>需求不存在或你没有权限查看</div>
      <UiButton variant="secondary" size="sm" @click="router.back()">
        <ArrowLeft :size="14" /> 返回
      </UiButton>
    </div>

    <!-- Content -->
    <div v-else class="p-6 mx-auto max-w-5xl space-y-5">
      <!-- 顶部导航 -->
      <div class="flex items-center gap-2">
        <UiButton variant="ghost" size="sm" @click="router.back()">
          <ArrowLeft :size="14" /> 返回
        </UiButton>
      </div>

      <!-- 标题区 -->
      <div
        class="bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg p-5 space-y-4"
      >
        <div class="flex items-center gap-3 flex-wrap">
          <span
            class="inline-block font-mono text-[13px] font-bold bg-[var(--color-primary)] text-white px-2.5 py-[3px] rounded-md tracking-wider"
          >
            {{ req.key }}
          </span>
          <span
            class="inline-block px-2 py-0.5 rounded text-[11px] font-semibold"
            :class="REQUIREMENT_STATUS_META[req.status].color"
          >
            {{ REQUIREMENT_STATUS_META[req.status].label }}
          </span>
          <span
            class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
            :style="{ background: REQUIREMENT_PRIORITY_META[req.priority].color }"
          >
            {{ REQUIREMENT_PRIORITY_META[req.priority].label }}
          </span>
          <span class="text-xs text-[var(--color-text-muted)] ml-auto">
            更新于 {{ formatTime(req.updated_at) }}
          </span>
        </div>

        <h1 class="text-2xl font-bold text-[var(--color-text)] leading-snug m-0">
          {{ req.title }}
        </h1>

        <!-- 状态机操作 -->
        <div class="flex items-center gap-2 flex-wrap pt-1">
          <UiButton
            v-if="canSubmit"
            variant="primary"
            size="sm"
            :disabled="acting"
            @click="onSubmit"
          >
            <Send :size="14" /> 提交评审
          </UiButton>
          <UiButton
            v-if="canApproveOrReject"
            variant="primary"
            size="sm"
            :disabled="acting"
            @click="onApprove"
          >
            <CheckCircle2 :size="14" /> 批准
          </UiButton>
          <UiButton
            v-if="canApproveOrReject"
            variant="danger"
            size="sm"
            :disabled="acting"
            @click="onReject"
          >
            <XCircle :size="14" /> 驳回
          </UiButton>
          <UiButton
            v-if="canArchive"
            variant="outline"
            size="sm"
            :disabled="acting"
            @click="onArchive"
          >
            <Archive :size="14" /> 归档
          </UiButton>
          <UiButton
            v-if="canReopen"
            variant="outline"
            size="sm"
            :disabled="acting"
            @click="onReopen"
          >
            <RotateCcw :size="14" /> 重启为草稿
          </UiButton>
          <UiButton
            variant="ghost"
            size="sm"
            :disabled="!canEdit"
            :title="canEdit ? '编辑需求' : '当前状态不可编辑（仅草稿/驳回可改）'"
            @click="editingDialog = true"
          >
            <Pencil :size="14" /> 编辑
          </UiButton>
        </div>
      </div>

      <!-- Section 1: 需求正文 -->
      <section
        class="bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg p-5"
      >
        <h2 class="text-sm font-semibold text-[var(--color-text-strong)] mb-3">需求正文</h2>
        <RichViewer v-if="req.content && req.content.trim()" :model-value="req.content" />
        <div v-else class="text-sm text-[var(--color-text-faint)] italic">无正文内容</div>
      </section>

      <!-- Section 2: 关联 Story -->
      <section
        class="bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg p-5"
      >
        <h2
          class="text-sm font-semibold text-[var(--color-text-strong)] mb-3 flex items-center gap-2"
        >
          <Link2 :size="15" />
          关联 Story ({{ links.length }})
        </h2>

        <div v-if="links.length" class="space-y-1.5 mb-4">
          <div
            v-for="l in links"
            :key="l.work_item_id"
            class="flex items-center gap-3 px-2.5 py-2 rounded-md border border-transparent hover:border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] group"
          >
            <button
              class="font-mono text-xs font-semibold text-[var(--color-primary)] hover:underline w-24 text-left"
              @click="gotoStory(l.work_item_id)"
            >
              {{ l.key }}
            </button>
            <button
              class="flex-1 text-sm text-[var(--color-text)] text-left hover:text-[var(--color-primary)] truncate"
              :title="l.title"
              @click="gotoStory(l.work_item_id)"
            >
              {{ l.title }}
            </button>
            <span
              class="inline-block px-1.5 py-0.5 rounded text-[10px] font-semibold"
              :style="{
                color: WI_STATUS_META[l.status as keyof typeof WI_STATUS_META]?.color ?? '#909399',
                background:
                  WI_STATUS_META[l.status as keyof typeof WI_STATUS_META]?.bg ?? '#f4f4f5',
              }"
            >
              {{ WI_STATUS_META[l.status as keyof typeof WI_STATUS_META]?.label ?? l.status }}
            </span>
            <UiButton
              variant="ghost"
              size="sm"
              :disabled="acting"
              class="opacity-0 group-hover:opacity-100 transition-opacity"
              @click="onRemoveLink(l)"
            >
              解除
            </UiButton>
          </div>
        </div>
        <div v-else class="text-xs text-[var(--color-text-faint)] mb-3">暂无关联 Story</div>

        <div class="border-t border-[var(--color-border)] pt-3">
          <p class="text-xs text-[var(--color-text-muted)] mb-2">可关联的 Story（点击添加）:</p>
          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="s in availableStories"
              :key="s.id"
              type="button"
              :disabled="acting"
              class="inline-flex items-center gap-1.5 px-2 py-1 text-xs border border-[var(--color-border)] rounded-md hover:border-[var(--color-primary)] hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)] transition-colors disabled:opacity-50 disabled:cursor-not-allowed max-w-[280px]"
              @click="onAddLink(s.id)"
            >
              <span class="font-mono font-semibold">+ {{ s.key }}</span>
              <span class="truncate">{{ s.title }}</span>
            </button>
            <span
              v-if="availableStories.length === 0"
              class="text-xs text-[var(--color-text-faint)] italic"
            >
              暂无可关联的 Story
            </span>
          </div>
        </div>
      </section>

      <!-- Section 3: 评审时间线 -->
      <section
        class="bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg p-5"
      >
        <h2 class="text-sm font-semibold text-[var(--color-text-strong)] mb-3">评审时间线</h2>
        <ol v-if="reviews.length" class="space-y-3">
          <li
            v-for="rv in reviews"
            :key="rv.id"
            class="flex items-start gap-3 text-sm"
          >
            <span
              class="inline-block px-2 py-0.5 rounded text-[11px] font-semibold whitespace-nowrap"
              :class="ACTION_COLORS[rv.action]"
            >
              {{ ACTION_LABELS[rv.action] ?? rv.action }}
            </span>
            <div class="flex-1 min-w-0">
              <div class="text-xs text-[var(--color-text-muted)]">
                <span class="text-[var(--color-text-soft)]">#{{ rv.actor_id }}</span>
                <span class="mx-1.5">·</span>
                {{ formatTime(rv.created_at) }}
              </div>
              <p
                v-if="rv.reason"
                class="mt-1 text-[var(--color-text)] whitespace-pre-wrap break-words"
              >
                {{ rv.reason }}
              </p>
            </div>
          </li>
        </ol>
        <div v-else class="text-sm text-[var(--color-text-faint)] italic">暂无评审动作</div>
      </section>

      <!-- Section 4: 关联画板 -->
      <section
        class="bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg p-5"
      >
        <DrawingLinkPanel
          :project-id="projectId"
          target-type="requirement"
          :target-id="reqId"
        />
      </section>
    </div>

    <!-- 编辑弹窗 -->
    <RequirementDialog
      v-if="req"
      v-model="editingDialog"
      :project-id="projectId"
      :editing-id="reqId"
      @saved="refresh"
    />
  </div>
</template>
