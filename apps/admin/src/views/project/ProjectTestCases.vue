<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { Plus, RefreshCw, Search } from 'lucide-vue-next'
import { UiButton, UiSelect, type SelectOption } from '@/ui'
import { TestCaseDialog } from '@/components/test'
import TestCaseTreeNode from '@/components/test/TestCaseTreeNode.vue'
import {
  listTestCases,
  type Priority,
  type TestCase,
  type TestCaseStatus,
} from '@/api/testCases'
import { listWorkItems, type WorkItem } from '@/api/workItems'

const route = useRoute()
const projectId = computed(() => Number(route.params.id))

const list = ref<TestCase[]>([])
const stories = ref<WorkItem[]>([])
const loading = ref(false)

const filter = reactive({
  q: '',
  status: '' as TestCaseStatus | '',
  priority: '' as Priority | '',
  module: '',
  review: '' as 'pending' | 'approved' | 'none' | '',
})

const showDialog = ref(false)
const editingId = ref<number | null>(null)

const PRIORITY_OPTIONS: SelectOption[] = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高' },
  { value: 'p2', label: 'P2 中' },
  { value: 'p3', label: 'P3 低' },
]
const REVIEW_OPTIONS: SelectOption[] = [
  { value: 'pending', label: '待审' },
  { value: 'approved', label: '已审' },
  { value: 'none', label: '未提交' },
]

// 折叠态：localStorage 持久化
const COLLAPSE_KEY = 'worksy_tc_tree_collapsed'
const collapsed = ref<Set<number>>(new Set())

function loadCollapsed() {
  try {
    const raw = localStorage.getItem(COLLAPSE_KEY)
    if (raw) collapsed.value = new Set(JSON.parse(raw) as number[])
  } catch { /* ignore */ }
}
function saveCollapsed() {
  localStorage.setItem(COLLAPSE_KEY, JSON.stringify(Array.from(collapsed.value)))
}
function onToggle(storyId: number) {
  if (collapsed.value.has(storyId)) collapsed.value.delete(storyId)
  else collapsed.value.add(storyId)
  saveCollapsed()
}

async function refresh() {
  if (!Number.isFinite(projectId.value) || projectId.value <= 0) return
  loading.value = true
  try {
    const [tcs, wis] = await Promise.all([
      listTestCases(projectId.value, {}),
      listWorkItems(projectId.value, { type: 'story' }),
    ])
    list.value = tcs
    stories.value = wis
  } finally {
    loading.value = false
  }
}

onMounted(() => {
  loadCollapsed()
  refresh()
})
watch(() => projectId.value, refresh)

const filtered = computed(() => list.value.filter((tc) => {
  if (filter.q.trim() && !tc.title.includes(filter.q.trim()) && !tc.key.includes(filter.q.trim())) return false
  if (filter.status && tc.status !== filter.status) return false
  if (filter.priority && tc.priority !== filter.priority) return false
  if (filter.module.trim() && tc.module !== filter.module.trim()) return false
  if (filter.review === 'pending' && tc.review_status !== 'pending') return false
  if (filter.review === 'approved' && tc.review_status !== 'approved') return false
  if (filter.review === 'none' && tc.review_status !== null) return false
  return true
}))

const storyGroups = computed(() => {
  return stories.value.map((story) => ({
    story,
    cases: filtered.value
      .filter((tc) => tc.story_id === story.id)
      .sort((a, b) => a.key.localeCompare(b.key)),
  }))
})

function onSaved() {
  showDialog.value = false
  editingId.value = null
  refresh()
}

function onNew() {
  editingId.value = null
  showDialog.value = true
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- 筛选 + 工具栏 -->
    <div class="flex flex-wrap gap-2 items-center px-3 py-2 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)]">
      <div class="relative">
        <Search :size="14" class="absolute left-2 top-1/2 -translate-y-1/2 text-[var(--color-text-muted)]" />
        <input
          v-model="filter.q"
          placeholder="搜 key/title"
          class="pl-7 pr-2 py-1 text-sm rounded border border-[var(--color-border)] bg-transparent w-44"
        />
      </div>
      <UiSelect
        v-model="filter.priority"
        :options="PRIORITY_OPTIONS"
        placeholder="优先级"
        class="w-28"
      />
      <UiSelect
        v-model="filter.review"
        :options="REVIEW_OPTIONS"
        placeholder="评审"
        class="w-28"
      />
      <input
        v-model="filter.module"
        placeholder="module"
        class="px-2 py-1 text-sm rounded border border-[var(--color-border)] bg-transparent w-32"
      />
      <div class="flex-1"></div>
      <UiButton size="sm" variant="ghost" @click="refresh">
        <RefreshCw :size="14" />
      </UiButton>
      <UiButton size="sm" variant="primary" @click="onNew">
        <Plus :size="14" /> 新建用例
      </UiButton>
    </div>

    <!-- Story 树 -->
    <div class="rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)] overflow-hidden">
      <div v-if="loading && list.length === 0" class="text-center py-6 text-sm text-[var(--color-text-muted)]">
        加载中…
      </div>
      <div v-else-if="storyGroups.length === 0" class="text-center py-6 text-sm text-[var(--color-text-muted)]">
        没有 Story（先去工作项里创建 Story）
      </div>
      <TestCaseTreeNode
        v-for="group in storyGroups"
        :key="group.story.id"
        :story="group.story"
        :cases="group.cases"
        :collapsed="collapsed.has(group.story.id)"
        @toggle="onToggle"
      />
    </div>

    <TestCaseDialog
      v-model="showDialog"
      :project-id="projectId"
      :editing-id="editingId"
      @saved="onSaved"
    />
  </div>
</template>
