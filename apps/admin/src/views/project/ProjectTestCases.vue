<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, Plus, RefreshCw, Search } from 'lucide-vue-next'
import { UiButton, UiSelect, type SelectOption } from '@/ui'
import { TestCaseDialog } from '@/components/test'
import {
  listTestCases,
  TEST_CASE_STATUS_META,
  type TestCase,
  type TestCaseStatus,
} from '@/api/testCases'
import type { Priority } from '@/api/requirements'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const list = ref<TestCase[]>([])
const loading = ref(false)

const filter = reactive({
  q: '',
  status: '' as TestCaseStatus | '',
  priority: '' as Priority | '',
  module: '',
})

const showDialog = ref(false)
const editingId = ref<number | null>(null)

const STATUS_OPTIONS: SelectOption[] = (Object.keys(TEST_CASE_STATUS_META) as TestCaseStatus[]).map(
  (s) => ({ value: s, label: TEST_CASE_STATUS_META[s].label }),
)

const PRIORITY_OPTIONS: SelectOption[] = [
  { value: 'p0', label: 'P0 紧急' },
  { value: 'p1', label: 'P1 高' },
  { value: 'p2', label: 'P2 中' },
  { value: 'p3', label: 'P3 低' },
]

async function refresh() {
  if (!Number.isFinite(projectId.value) || projectId.value <= 0) return
  loading.value = true
  try {
    const query: Parameters<typeof listTestCases>[1] = {}
    if (filter.q.trim()) query.q = filter.q.trim()
    if (filter.status) query.status = filter.status as TestCaseStatus
    if (filter.priority) query.priority = filter.priority as Priority
    if (filter.module.trim()) query.module = filter.module.trim()
    list.value = await listTestCases(projectId.value, query)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => projectId.value, refresh)

function openCreate() {
  editingId.value = null
  showDialog.value = true
}

function openDetail(tc: TestCase) {
  router.push({
    name: 'project-test-case-detail',
    params: { id: projectId.value, tcId: tc.id },
  })
}

function onSearchInput(e: Event) {
  filter.q = (e.target as HTMLInputElement).value
}

function onModuleInput(e: Event) {
  filter.module = (e.target as HTMLInputElement).value
}

function formatTime(s: string) {
  const d = new Date(s)
  if (Number.isNaN(d.getTime())) return s
  return d.toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- Toolbar -->
    <div class="flex gap-2 flex-wrap items-center">
      <div class="relative w-[260px]">
        <Search
          :size="14"
          class="absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]"
        />
        <input
          :value="filter.q"
          placeholder="搜索标题或前置/后置"
          class="w-full h-9 pl-8 pr-2.5 text-sm rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                 border border-[var(--color-border)] outline-none transition-colors
                 placeholder:text-[var(--color-text-faint)]
                 focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
          @input="onSearchInput"
          @keydown.enter="refresh"
          @change="refresh"
        />
      </div>

      <div class="w-[140px]">
        <UiSelect
          v-model="filter.status"
          :options="STATUS_OPTIONS"
          placeholder="全部状态"
          clearable
          @update:model-value="refresh"
        />
      </div>
      <div class="w-[140px]">
        <UiSelect
          v-model="filter.priority"
          :options="PRIORITY_OPTIONS"
          placeholder="全部优先级"
          clearable
          @update:model-value="refresh"
        />
      </div>
      <input
        :value="filter.module"
        placeholder="模块"
        class="w-[140px] h-9 px-2.5 text-sm rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
               border border-[var(--color-border)] outline-none transition-colors
               placeholder:text-[var(--color-text-faint)]
               focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
        @input="onModuleInput"
        @keydown.enter="refresh"
        @change="refresh"
      />

      <UiButton variant="secondary" @click="refresh">
        <RefreshCw :size="14" :class="loading && 'animate-spin'" />
        刷新
      </UiButton>

      <div class="flex-1" />
      <UiButton variant="primary" @click="openCreate">
        <Plus :size="14" />
        新建用例
      </UiButton>
    </div>

    <!-- 表格 -->
    <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
      <table class="w-full text-sm border-collapse">
        <thead class="bg-[var(--color-surface-soft)]">
          <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
            <th class="px-3 py-2.5 w-[110px]">编号</th>
            <th class="px-3 py-2.5">标题</th>
            <th class="px-3 py-2.5 w-[80px]">优先级</th>
            <th class="px-3 py-2.5 w-[120px]">模块</th>
            <th class="px-3 py-2.5 w-[90px]">状态</th>
            <th class="px-3 py-2.5 w-[170px]">更新时间</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="loading && list.length === 0">
            <td colspan="6" class="px-3 py-10 text-center text-[var(--color-text-muted)]">
              <Loader2 :size="14" class="inline animate-spin mr-1" />
              加载中…
            </td>
          </tr>
          <tr v-else-if="list.length === 0">
            <td colspan="6" class="px-3 py-12 text-center text-[var(--color-text-faint)]">
              暂无测试用例，点击右上角新建
            </td>
          </tr>
          <tr
            v-for="tc in list"
            :key="tc.id"
            class="border-t border-[var(--color-border)] cursor-pointer transition-colors hover:bg-[var(--color-surface-soft)]"
            @click="openDetail(tc)"
          >
            <td class="px-3 py-2.5 font-mono text-[12px] text-[var(--color-text-soft)]">
              {{ tc.key }}
            </td>
            <td class="px-3 py-2.5 truncate max-w-0 text-[var(--color-text)]" :title="tc.title">
              {{ tc.title }}
            </td>
            <td class="px-3 py-2.5 text-[12px] font-semibold text-[var(--color-text-muted)]">
              {{ tc.priority.toUpperCase() }}
            </td>
            <td class="px-3 py-2.5 text-[12px] text-[var(--color-text-muted)]">
              {{ tc.module ?? '—' }}
            </td>
            <td class="px-3 py-2.5">
              <span
                class="inline-block px-2 py-0.5 rounded text-[11px] font-semibold"
                :class="TEST_CASE_STATUS_META[tc.status].color"
              >
                {{ TEST_CASE_STATUS_META[tc.status].label }}
              </span>
            </td>
            <td class="px-3 py-2.5 text-[12px] text-[var(--color-text-muted)]">
              {{ formatTime(tc.updated_at) }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <TestCaseDialog
      v-model="showDialog"
      :project-id="projectId"
      :editing-id="editingId"
      @saved="refresh"
    />
  </div>
</template>
