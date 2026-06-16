<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter, RouterLink } from 'vue-router'
import {
  ArrowLeft,
  Pencil,
  Archive,
  RotateCcw,
  Trash2,
  Loader2,
} from 'lucide-vue-next'
import { toast, confirmDialog, UiButton } from '@/ui'
import { errMsg } from '@/api/client'
import { StepEditor, TestCaseDialog } from '@/components/test'
import WorkItemDialog from '@/components/WorkItemDialog.vue'
import { useProjectStore } from '@/stores/project'
import {
  archiveTestCase,
  approveReview,
  deleteTestCase,
  getTestCase,
  listTestCaseBugs,
  reactivateTestCase,
  submitReview,
  TEST_CASE_STATUS_META,
  type TestCase,
} from '@/api/testCases'
import {
  getWorkItem,
  REVIEW_STATUS_META,
  type WorkItem,
} from '@/api/workItems'

const route = useRoute()
const router = useRouter()
const projectStore = useProjectStore()
const projectId = computed(() => Number(route.params.id))
const tcId = computed(() => Number(route.params.tcId))

const tc = ref<TestCase | null>(null)
const story = ref<WorkItem | null>(null)
const linkedBugs = ref<WorkItem[]>([])
const loading = ref(false)
const notFound = ref(false)

const editingDialog = ref(false)
const showBugDialog = ref(false)

async function loadStory(storyId: number) {
  try {
    story.value = await getWorkItem(storyId)
  } catch {
    story.value = null
  }
}

async function loadLinkedBugs() {
  if (!Number.isFinite(tcId.value)) return
  try {
    linkedBugs.value = await listTestCaseBugs(tcId.value)
  } catch {
    linkedBugs.value = []
  }
}

async function refresh() {
  if (!Number.isFinite(tcId.value)) {
    notFound.value = true
    return
  }
  loading.value = true
  notFound.value = false
  try {
    const tcRes = await getTestCase(tcId.value).catch(() => null)
    if (!tcRes) {
      notFound.value = true
      return
    }
    tc.value = tcRes
    await Promise.all([loadStory(tcRes.story_id), loadLinkedBugs()])
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await refresh()
})

watch(tcId, async () => {
  await refresh()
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

async function onSubmitReview() {
  if (!tc.value) return
  try {
    const r = await submitReview(tc.value.id)
    toast.success('已提交审核')
    tc.value.review_status = r.review_status
  } catch {
    toast.error('提交审核失败')
  }
}

async function onApproveReview() {
  if (!tc.value) return
  try {
    const r = await approveReview(tc.value.id)
    toast.success('已审核通过')
    tc.value.review_status = r.review_status
  } catch {
    toast.error('审核失败（仅 owner/pm/po 可批准）')
  }
}

async function onDelete() {
  if (!tc.value) return
  const ok = await confirmDialog({
    title: '删除用例',
    message: `确定永久删除用例「${tc.value.key} ${tc.value.title}」？此操作不可恢复（如只想暂时隐藏，请用「归档」）。`,
    confirmText: '永久删除',
    type: 'danger',
  })
  if (!ok) return
  try {
    await deleteTestCase(tc.value.id)
    toast.success('用例已删除')
    router.push({ name: 'project-test-cases', params: { id: projectId.value } })
  } catch (e) {
    toast.error(errMsg(e, '删除失败（仅 owner/pm 可删除）'))
  }
}

function onCreateBug() {
  showBugDialog.value = true
}

function onBugSaved() {
  showBugDialog.value = false
  loadLinkedBugs()
}

// router used below; suppress unused warning if any
void router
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

        <!-- 归属 Story -->
        <div class="flex items-center gap-2 text-sm text-[var(--color-text-muted)]">
          归属：
          <RouterLink
            v-if="story"
            :to="{ name: 'work-item-page', params: { id: story.id } }"
            class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
          >
            {{ story.key }}
          </RouterLink>
          <span v-if="story">{{ story.title }}</span>
          <span v-else class="text-[var(--color-text-faint)]">(未找到 Story)</span>
        </div>

        <!-- 操作工具栏 -->
        <div class="flex gap-2 flex-wrap pt-2">
          <UiButton v-if="isActive" variant="secondary" size="sm" @click="onArchive">
            <Archive :size="14" /> 归档
          </UiButton>
          <UiButton v-else variant="secondary" size="sm" @click="onReactivate">
            <RotateCcw :size="14" /> 重启
          </UiButton>
          <UiButton variant="ghost" size="sm" @click="editingDialog = true">
            <Pencil :size="14" /> 编辑
          </UiButton>
          <UiButton
            v-if="projectStore.canManage"
            variant="ghost"
            size="sm"
            class="!text-[var(--color-danger)]"
            @click="onDelete"
          >
            <Trash2 :size="14" /> 删除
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

      <!-- Section 2: 评审 -->
      <section
        class="bg-[var(--color-surface)] rounded-lg p-6 border border-[var(--color-border)] flex items-center gap-2"
      >
        <h4 class="text-sm font-medium m-0">评审</h4>
        <span
          v-if="tc.review_status"
          class="text-xs px-2 py-0.5 rounded"
          :class="REVIEW_STATUS_META[tc.review_status].color"
        >
          {{ REVIEW_STATUS_META[tc.review_status].label }}
        </span>
        <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>

        <div class="flex-1" />

        <UiButton
          v-if="tc.review_status !== 'pending'"
          size="sm"
          variant="primary"
          @click="onSubmitReview"
        >
          {{ tc.review_status === 'approved' ? '重新提交' : '提交审核' }}
        </UiButton>
        <UiButton
          v-if="tc.review_status === 'pending'"
          size="sm"
          variant="primary"
          @click="onApproveReview"
        >
          标为已审
        </UiButton>
      </section>

      <!-- Section 3: 该用例发现的 Bug -->
      <section
        class="bg-[var(--color-surface)] rounded-lg p-6 border border-[var(--color-border)]"
      >
        <div class="flex items-center gap-2 mb-2">
          <h4 class="text-sm font-medium m-0">该用例发现的 Bug ({{ linkedBugs.length }})</h4>
          <div class="flex-1" />
          <UiButton size="sm" variant="primary" @click="onCreateBug">
            + 在此用例上提 Bug
          </UiButton>
        </div>
        <ul v-if="linkedBugs.length > 0" class="list-none p-0 m-0 space-y-1">
          <li
            v-for="b in linkedBugs"
            :key="b.id"
            class="flex items-center gap-2 text-sm"
          >
            <RouterLink
              :to="{ name: 'work-item-page', params: { id: b.id } }"
              class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
            >
              {{ b.key }}
            </RouterLink>
            <span class="flex-1 truncate">{{ b.title }}</span>
            <span class="text-xs text-[var(--color-text-muted)]">{{ b.bug_status || '—' }}</span>
          </li>
        </ul>
        <div v-else class="text-sm text-[var(--color-text-faint)] py-2">尚无 Bug</div>
      </section>

      <TestCaseDialog
        v-model="editingDialog"
        :project-id="projectId"
        :editing-id="tcId"
        @saved="refresh"
      />
      <WorkItemDialog
        v-model="showBugDialog"
        default-type="bug"
        :default-origin-test-case-id="tcId"
        @saved="onBugSaved"
      />
    </div>
  </div>
</template>
