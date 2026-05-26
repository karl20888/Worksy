<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  ArrowLeft,
  Pencil,
  Archive,
  RotateCcw,
  Play,
  Link2,
  Loader2,
} from 'lucide-vue-next'
import { toast, confirmDialog, UiButton } from '@/ui'
import { StepEditor, TestCaseDialog, TestRunDialog } from '@/components/test'
import {
  archiveTestCase,
  getTestCase,
  listTestCaseLinks,
  addTestCaseLink,
  removeTestCaseLink,
  reactivateTestCase,
  TEST_CASE_STATUS_META,
  type LinkedStory,
  type TestCase,
} from '@/api/testCases'
import { listTestCaseRuns, RUN_RESULT_META, type TestRun } from '@/api/testRuns'
import { listWorkItems, bugTransition, type WorkItem } from '@/api/workItems'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))
const tcId = computed(() => Number(route.params.tcId))
const returnBugId = computed(() => {
  const v = route.query.return_bug
  if (typeof v === 'string' && v) return Number(v)
  return null
})

const tc = ref<TestCase | null>(null)
const runs = ref<TestRun[]>([])
const links = ref<LinkedStory[]>([])
const candidateStories = ref<WorkItem[]>([])
const loading = ref(false)
const notFound = ref(false)

const editingDialog = ref(false)
const showRunDialog = ref(false)

async function refresh() {
  if (!Number.isFinite(tcId.value)) {
    notFound.value = true
    return
  }
  loading.value = true
  notFound.value = false
  try {
    const [tcRes, runsRes, linksRes] = await Promise.all([
      getTestCase(tcId.value).catch(() => null),
      listTestCaseRuns(tcId.value).catch(() => [] as TestRun[]),
      listTestCaseLinks(tcId.value).catch(() => [] as LinkedStory[]),
    ])
    if (!tcRes) {
      notFound.value = true
      return
    }
    tc.value = tcRes
    runs.value = runsRes
    links.value = linksRes
  } finally {
    loading.value = false
  }
}

async function loadCandidateStories() {
  if (!Number.isFinite(projectId.value)) return
  try {
    candidateStories.value = await listWorkItems(projectId.value, { type: 'story' })
  } catch (e) {
    console.error('[TestCaseDetail] load stories failed', e)
  }
}

onMounted(async () => {
  await refresh()
  await loadCandidateStories()
})

watch(tcId, async () => {
  await refresh()
})
watch(projectId, async () => {
  await loadCandidateStories()
})

const isActive = computed(() => tc.value?.status === 'active')

async function onArchive() {
  if (!tc.value) return
  const ok = await confirmDialog({
    title: '归档用例',
    message: '归档后不在主列表中显示，可重启',
    type: 'warning',
  })
  if (!ok) return
  await archiveTestCase(tc.value.id)
  toast.success('已归档')
  await refresh()
}

async function onReactivate() {
  if (!tc.value) return
  await reactivateTestCase(tc.value.id)
  toast.success('已重启')
  await refresh()
}

const linkedSet = computed(() => new Set(links.value.map((l) => l.work_item_id)))
const availableStories = computed(() =>
  candidateStories.value.filter((s) => !linkedSet.value.has(s.id)),
)

async function onAddLink(wiId: number) {
  await addTestCaseLink(tcId.value, wiId)
  toast.success('已关联')
  await refresh()
}

async function onRemoveLink(l: LinkedStory) {
  const ok = await confirmDialog({
    title: '解除关联',
    message: `确认解除与 ${l.key} ${l.title} 的关联?`,
    type: 'warning',
  })
  if (!ok) return
  await removeTestCaseLink(tcId.value, l.work_item_id)
  toast.success('已解除')
  await refresh()
}

async function onRunCreated(run: TestRun) {
  // 若是从 Bug 详情跳来验证 Bug，且 run 是 pass 结果，则自动推进 Bug 状态为「已验证」并跳回 Bug 详情
  if (returnBugId.value && run.result === 'pass') {
    try {
      await bugTransition(returnBugId.value, { action: 'verify', test_run_id: run.id })
      toast.success('已验证 Bug')
      router.push({ name: 'work-item-page', params: { id: returnBugId.value } })
      return
    } catch (e) {
      console.error('[TestCaseDetail] bug verify failed', e)
      toast.error('Bug 验证失败')
    }
  }
  await refresh()
}

function formatTime(ts: string) {
  try {
    return new Date(ts).toLocaleString('zh-CN', { hour12: false })
  } catch {
    return ts
  }
}
</script>

<template>
  <div class="min-h-full">
    <!-- Loading -->
    <div
      v-if="loading && !tc"
      class="p-12 flex items-center justify-center gap-2 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="16" class="animate-spin" />
      加载中…
    </div>

    <!-- Not Found -->
    <div
      v-else-if="notFound || !tc"
      class="p-12 flex flex-col items-center justify-center gap-3 text-sm text-[var(--color-text-muted)]"
    >
      <div>用例不存在或已被删除</div>
      <UiButton variant="secondary" size="sm" @click="router.back()">
        <ArrowLeft :size="14" /> 返回
      </UiButton>
    </div>

    <!-- Content -->
    <div v-else class="p-6 mx-auto max-w-5xl space-y-5">
      <!-- return_bug 提示横幅 -->
      <div
        v-if="returnBugId"
        class="bg-amber-100 text-amber-900 border border-amber-300 px-4 py-2 rounded text-sm"
      >
        ⚠ 您正在为 Bug #{{ returnBugId }} 验证，提交一条 pass 测试 run 后将自动推进 Bug 状态为「已验证」
      </div>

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
            {{ tc.key }}
          </span>
          <span
            class="inline-block px-2 py-0.5 rounded text-[11px] font-semibold"
            :class="TEST_CASE_STATUS_META[tc.status].color"
          >
            {{ TEST_CASE_STATUS_META[tc.status].label }}
          </span>
        </div>
        <h1 class="text-xl font-semibold">{{ tc.title }}</h1>

        <!-- 操作工具栏 -->
        <div class="flex gap-2 flex-wrap pt-2">
          <UiButton variant="primary" size="sm" @click="showRunDialog = true">
            <Play :size="14" /> 跑一次
          </UiButton>
          <UiButton v-if="isActive" variant="secondary" size="sm" @click="onArchive">
            <Archive :size="14" /> 归档
          </UiButton>
          <UiButton v-else variant="secondary" size="sm" @click="onReactivate">
            <RotateCcw :size="14" /> 重启
          </UiButton>
          <UiButton variant="ghost" size="sm" @click="editingDialog = true">
            <Pencil :size="14" /> 编辑
          </UiButton>
        </div>
      </div>

      <!-- Section 1: 三段式正文 -->
      <section
        class="bg-[var(--color-surface)] rounded-lg p-6 border border-[var(--color-border)] space-y-4"
      >
        <div>
          <h3 class="text-sm font-medium text-[var(--color-text)] mb-1">前置条件</h3>
          <p v-if="tc.preconditions" class="text-sm whitespace-pre-wrap">
            {{ tc.preconditions }}
          </p>
          <p v-else class="text-sm text-[var(--color-text-faint)] italic">无</p>
        </div>
        <div>
          <h3 class="text-sm font-medium text-[var(--color-text)] mb-1">测试步骤</h3>
          <StepEditor :model-value="tc.steps" readonly />
        </div>
        <div>
          <h3 class="text-sm font-medium text-[var(--color-text)] mb-1">后置条件</h3>
          <p v-if="tc.postconditions" class="text-sm whitespace-pre-wrap">
            {{ tc.postconditions }}
          </p>
          <p v-else class="text-sm text-[var(--color-text-faint)] italic">无</p>
        </div>
      </section>

      <!-- Section 2: 关联 Story -->
      <section
        class="bg-[var(--color-surface)] rounded-lg p-6 border border-[var(--color-border)]"
      >
        <h2 class="font-medium mb-3 flex items-center gap-2">
          <Link2 :size="16" /> 关联 Story ({{ links.length }})
        </h2>
        <div v-if="links.length" class="space-y-2 mb-4">
          <div
            v-for="l in links"
            :key="l.work_item_id"
            class="flex items-center gap-3 p-2 rounded hover:bg-[var(--color-surface-soft)]"
          >
            <span class="font-mono text-xs text-[var(--color-text-muted)] w-20">
              {{ l.key }}
            </span>
            <span class="flex-1">{{ l.title }}</span>
            <UiButton size="sm" variant="ghost" @click="onRemoveLink(l)">解除</UiButton>
          </div>
        </div>
        <div class="border-t border-[var(--color-border)] pt-3">
          <p class="text-xs text-[var(--color-text-muted)] mb-2">可关联的 Story:</p>
          <div class="flex flex-wrap gap-2">
            <button
              v-for="s in availableStories"
              :key="s.id"
              class="px-2 py-1 text-xs border border-[var(--color-border)] rounded hover:bg-[var(--color-surface-soft)]"
              @click="onAddLink(s.id)"
            >
              + {{ s.key }} {{ s.title }}
            </button>
            <span
              v-if="availableStories.length === 0"
              class="text-xs text-[var(--color-text-faint)]"
            >
              暂无可关联的 Story
            </span>
          </div>
        </div>
      </section>

      <!-- Section 3: Run 历史时间线 -->
      <section
        class="bg-[var(--color-surface)] rounded-lg p-6 border border-[var(--color-border)]"
      >
        <h2 class="font-medium mb-3">Run 历史 ({{ runs.length }})</h2>
        <ol v-if="runs.length" class="space-y-3">
          <li
            v-for="r in runs"
            :key="r.id"
            class="flex gap-3 text-sm items-start"
          >
            <span class="px-2 py-0.5 rounded text-xs" :class="RUN_RESULT_META[r.result].color">
              {{ RUN_RESULT_META[r.result].label }}
            </span>
            <span class="text-xs text-[var(--color-text-muted)] w-40 shrink-0">
              {{ formatTime(r.executed_at) }}
            </span>
            <span class="flex-1">
              <template v-if="r.note">{{ r.note }}</template>
              <template v-else>
                <span class="text-[var(--color-text-faint)]">(无备注)</span>
              </template>
              <span v-if="r.bug_id" class="ml-2 text-xs text-[var(--color-primary)]">
                → Bug #{{ r.bug_id }}
              </span>
            </span>
          </li>
        </ol>
        <p v-else class="text-sm text-[var(--color-text-faint)]">暂无执行记录</p>
      </section>

      <TestCaseDialog
        v-model="editingDialog"
        :project-id="projectId"
        :editing-id="tcId"
        @saved="refresh"
      />
      <TestRunDialog v-model="showRunDialog" :test-case-id="tcId" @created="onRunCreated" />
    </div>
  </div>
</template>
