<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Plus, RefreshCw, Search, Trash2 } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  deleteWorkItem,
  listWorkItems,
  PRIORITY_META,
  STATUS_META,
  STATUS_ORDER,
  TYPE_META,
  type ListWorkItemsQuery,
  type WorkItem,
  type WorkItemStatus,
  type WorkItemType,
} from '@/api/workItems'
import WorkItemDialog from '@/components/WorkItemDialog.vue'
import { UiBadge, UiButton, UiSelect, type SelectOption } from '@/ui'

const store = useProjectStore()
const loading = ref(false)
const items = ref<WorkItem[]>([])

const filter = reactive({
  type: '' as WorkItemType | '',
  status: '' as WorkItemStatus | '',
  iteration_id: null as number | null,
  assignee: '' as '' | 'me' | 'unassigned',
  q: '',
})

const dialogOpen = ref(false)
const editingId = ref<number | null>(null)

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    const query: ListWorkItemsQuery = {}
    if (filter.type) query.type = filter.type
    if (filter.status) query.status = filter.status
    if (filter.iteration_id != null) query.iteration_id = filter.iteration_id
    if (filter.assignee) query.assignee = filter.assignee
    if (filter.q) query.q = filter.q
    items.value = await listWorkItems(store.current.id, query)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.current?.id, refresh)

const route = useRoute()
function openFromQuery(v: unknown) {
  const wiParam = Array.isArray(v) ? v[0] : v
  if (wiParam == null || wiParam === '') return
  const id = Number(wiParam)
  if (Number.isFinite(id) && id > 0) {
    editingId.value = id
    dialogOpen.value = true
  }
}
onMounted(() => openFromQuery(route.query.wi))
watch(() => route.query.wi, openFromQuery)

function openCreate() {
  editingId.value = null
  dialogOpen.value = true
}
function openEdit(it: WorkItem) {
  editingId.value = it.id
  dialogOpen.value = true
}

async function onDelete(it: WorkItem, ev: Event) {
  ev.stopPropagation()
  if (!(await confirmDialog({ message: `确认删除「${it.title}」？`, type: 'danger' }))) return
  await deleteWorkItem(it.id)
  toast.success('已删除')
  await refresh()
}

const assigneeLabel = (id: number | null) => {
  if (id == null) return '未分配'
  return store.memberOf(id)?.display_name ?? `#${id}`
}

const iterationName = (id: number | null) => {
  if (id == null) return '—'
  return store.iterations.find((i) => i.id === id)?.name ?? `#${id}`
}

const TYPE_OPTIONS: SelectOption[] = [
  { value: 'requirement', label: '需求' },
  { value: 'task', label: '任务' },
  { value: 'bug', label: 'Bug' },
]

const STATUS_OPTIONS = computed<SelectOption[]>(() =>
  STATUS_ORDER.map((s) => ({ value: s, label: STATUS_META[s].label })),
)

const ITERATION_OPTIONS = computed<SelectOption[]>(() =>
  store.iterations.map((it) => ({ value: it.id, label: it.name })),
)

const ASSIGNEE_OPTIONS: SelectOption[] = [
  { value: 'me', label: '我经办的' },
  { value: 'unassigned', label: '未分配' },
]

function onSearchInput(e: Event) {
  filter.q = (e.target as HTMLInputElement).value
}
function onSearchEnter() {
  refresh()
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <!-- Toolbar -->
    <div class="flex gap-2 flex-wrap items-center">
      <!-- 自带前缀图标的搜索框 -->
      <div class="relative w-[220px]">
        <Search :size="14" class="absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--color-text-faint)]" />
        <input
          :value="filter.q"
          placeholder="搜索标题或编号"
          class="w-full h-9 pl-8 pr-2.5 text-sm rounded-md bg-[var(--color-surface)] text-[var(--color-text)]
                 border border-[var(--color-border)] outline-none transition-colors
                 placeholder:text-[var(--color-text-faint)]
                 focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20"
          @input="onSearchInput"
          @keydown.enter="onSearchEnter"
          @change="refresh"
        />
      </div>

      <div class="w-[130px]">
        <UiSelect v-model="filter.type" :options="TYPE_OPTIONS" placeholder="全部类型" clearable @update:model-value="refresh" />
      </div>
      <div class="w-[130px]">
        <UiSelect v-model="filter.status" :options="STATUS_OPTIONS" placeholder="全部状态" clearable @update:model-value="refresh" />
      </div>
      <div class="w-[180px]">
        <UiSelect v-model="filter.iteration_id" :options="ITERATION_OPTIONS" placeholder="全部迭代" clearable @update:model-value="refresh" />
      </div>
      <div class="w-[130px]">
        <UiSelect v-model="filter.assignee" :options="ASSIGNEE_OPTIONS" placeholder="全部经办人" clearable @update:model-value="refresh" />
      </div>

      <UiButton variant="secondary" @click="refresh">
        <RefreshCw :size="14" :class="loading && 'animate-spin'" />
        刷新
      </UiButton>

      <div class="flex-1" />
      <UiButton variant="primary" @click="openCreate">
        <Plus :size="14" />
        新建工作项
      </UiButton>
    </div>

    <!-- 表格 -->
    <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
      <table class="w-full text-sm border-collapse">
        <thead class="bg-[var(--color-surface-soft)]">
          <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
            <th class="px-3 py-2.5 w-[100px]">编号</th>
            <th class="px-3 py-2.5 w-[80px]">类型</th>
            <th class="px-3 py-2.5">标题</th>
            <th class="px-3 py-2.5 w-[100px]">状态</th>
            <th class="px-3 py-2.5 w-[90px]">优先级</th>
            <th class="px-3 py-2.5 w-[120px]">经办人</th>
            <th class="px-3 py-2.5 w-[140px]">迭代</th>
            <th class="px-3 py-2.5 w-[120px]">截止</th>
            <th class="px-3 py-2.5 w-[80px] text-right">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="loading && items.length === 0">
            <td colspan="9" class="px-3 py-10 text-center text-[var(--color-text-muted)]">
              <Loader2 :size="14" class="inline animate-spin mr-1" />
              加载中…
            </td>
          </tr>
          <tr v-else-if="items.length === 0">
            <td colspan="9" class="px-3 py-10 text-center text-[var(--color-text-faint)]">
              没有匹配的工作项
            </td>
          </tr>
          <tr
            v-for="row in items"
            :key="row.id"
            class="border-t border-[var(--color-border)] cursor-pointer transition-colors hover:bg-[var(--color-surface-soft)]"
            @click="openEdit(row)"
          >
            <td class="px-3 py-2.5 font-mono text-[12px] text-[var(--color-text-soft)]">{{ row.key }}</td>
            <td class="px-3 py-2.5">
              <UiBadge :color="TYPE_META[row.type].color">{{ TYPE_META[row.type].label }}</UiBadge>
            </td>
            <td class="px-3 py-2.5 truncate max-w-0 text-[var(--color-text)]" :title="row.title">{{ row.title }}</td>
            <td class="px-3 py-2.5">
              <UiBadge :color="STATUS_META[row.status].color">{{ STATUS_META[row.status].label }}</UiBadge>
            </td>
            <td class="px-3 py-2.5">
              <span
                class="inline-flex items-center px-2 py-0.5 rounded text-[11px] font-bold text-white"
                :style="{ background: PRIORITY_META[row.priority].color }"
              >
                {{ PRIORITY_META[row.priority].label }}
              </span>
            </td>
            <td class="px-3 py-2.5 text-[var(--color-text)]">{{ assigneeLabel(row.assignee_id) }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">{{ iterationName(row.iteration_id) }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">{{ row.due_date ?? '—' }}</td>
            <td class="px-3 py-2.5 text-right">
              <button
                v-if="store.canManage"
                type="button"
                class="inline-flex items-center gap-1 text-[var(--color-danger)] hover:underline cursor-pointer"
                @click="onDelete(row, $event)"
              >
                <Trash2 :size="13" />
                删除
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <WorkItemDialog v-model="dialogOpen" :editing-id="editingId" @saved="refresh" />
  </div>
</template>
