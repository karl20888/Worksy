<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { toast, confirmDialog } from '@/ui'
import { ChevronDown, ChevronRight, Loader2, Plus, RefreshCw, Search, Trash2 } from 'lucide-vue-next'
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
/** 折叠状态：true=展开，false=折叠，undefined=默认（按类型决定） */
const expanded = reactive<Record<number, boolean>>({})

/** 当前用户在该项目里的角色，用于"新建"按钮文案/默认类型 */
const myRole = computed(() => store.current?.my_role ?? null)
const newButtonDefaultType = computed<WorkItemType>(() => {
  if (myRole.value === 'qa') return 'bug'
  if (myRole.value === 'dev') return 'task'
  return 'story'
})
const newButtonLabel = computed(() => {
  switch (newButtonDefaultType.value) {
    case 'task':  return '新建任务'
    case 'bug':   return '新建 Bug'
    case 'story':
    default:      return '新建需求'
  }
})

const filter = reactive({
  type: '' as WorkItemType | '',
  status: '' as WorkItemStatus | '',
  iteration_id: null as number | null,
  assignee: '' as '' | 'me' | 'unassigned',
  q: '',
})

const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const parentIdForNew = ref<number | null>(null)
const defaultTypeForNew = ref<WorkItemType | null>(null)
const defaultIterationIdForNew = ref<number | null>(null)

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
    // 首次出现的 story 默认展开（已记忆过的不动）
    for (const it of items.value) {
      if (it.type === 'story' && expanded[it.id] === undefined) {
        expanded[it.id] = true
      }
    }
  } finally {
    loading.value = false
  }
}

const route = useRoute()

/** 把 URL query（来自概览钻入）映射到 filter 上 */
function applyQueryToFilter() {
  const q = route.query
  const t = typeof q.type === 'string' ? q.type : ''
  const s = typeof q.status === 'string' ? q.status : ''
  const iter = typeof q.iteration_id === 'string' ? Number(q.iteration_id) : null
  const as = typeof q.assignee === 'string' ? q.assignee : ''
  const kw = typeof q.q === 'string' ? q.q : ''
  filter.type = (t === 'story' || t === 'task' || t === 'bug' ? t : '') as WorkItemType | ''
  filter.status = (['backlog', 'doing', 'reviewing', 'done'].includes(s) ? s : '') as WorkItemStatus | ''
  filter.iteration_id = iter != null && Number.isFinite(iter) ? iter : null
  filter.assignee = (as === 'me' || as === 'unassigned' ? as : '') as '' | 'me' | 'unassigned'
  filter.q = kw
}

onMounted(async () => {
  applyQueryToFilter()
  await refresh()
})
watch(() => store.current?.id, refresh)
watch(
  () => [route.query.type, route.query.status, route.query.iteration_id, route.query.assignee, route.query.q],
  () => {
    applyQueryToFilter()
    refresh()
  },
)

function openFromQuery(v: unknown) {
  const wiParam = Array.isArray(v) ? v[0] : v
  if (wiParam == null || wiParam === '') return
  const id = Number(wiParam)
  if (Number.isFinite(id) && id > 0) {
    editingId.value = id
    parentIdForNew.value = null
    defaultTypeForNew.value = null
    dialogOpen.value = true
  }
}
onMounted(() => openFromQuery(route.query.wi))
watch(() => route.query.wi, openFromQuery)

function openCreate(parentId: number | null = null, defaultType: WorkItemType | null = null) {
  editingId.value = null
  parentIdForNew.value = parentId
  defaultTypeForNew.value = defaultType
  defaultIterationIdForNew.value = null
  dialogOpen.value = true
}
function openEdit(it: WorkItem) {
  editingId.value = it.id
  parentIdForNew.value = null
  defaultTypeForNew.value = null
  defaultIterationIdForNew.value = null
  dialogOpen.value = true
}

async function onDelete(it: WorkItem, ev: Event) {
  ev.stopPropagation()
  const tip =
    it.type === 'story'
      ? `确认删除「${it.title}」？其子项会变成「游离」，不会被一起删。`
      : `确认删除「${it.title}」？`
  if (!(await confirmDialog({ message: tip, type: 'danger' }))) return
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
  { value: 'story', label: '需求' },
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

const hasFilter = computed(
  () =>
    !!filter.type ||
    !!filter.status ||
    filter.iteration_id != null ||
    !!filter.assignee ||
    !!filter.q,
)

// 类型排序权重：story > task > bug
const TYPE_ORDER: Record<WorkItemType, number> = { story: 0, task: 1, bug: 2 }
const sortItems = (a: WorkItem, b: WorkItem) =>
  TYPE_ORDER[a.type] - TYPE_ORDER[b.type] || a.id - b.id

interface TreeRow {
  item: WorkItem
  depth: number
  hasChildren: boolean
  canHostChild: boolean
}

const tree = computed<TreeRow[]>(() => {
  const byParent = new Map<number | null, WorkItem[]>()
  for (const it of items.value) {
    const k = it.parent_id ?? null
    if (!byParent.has(k)) byParent.set(k, [])
    byParent.get(k)!.push(it)
  }
  for (const list of byParent.values()) list.sort(sortItems)

  const out: TreeRow[] = []
  const visit = (item: WorkItem, depth: number) => {
    const children = byParent.get(item.id) ?? []
    out.push({
      item,
      depth,
      hasChildren: children.length > 0,
      canHostChild: item.type === 'story',
    })
    if (children.length > 0 && expanded[item.id] !== false) {
      for (const c of children) visit(c, depth + 1)
    }
  }
  for (const r of byParent.get(null) ?? []) visit(r, 0)
  return out
})

function toggle(id: number) {
  expanded[id] = expanded[id] === false ? true : false
}
</script>

<template>
  <div class="h-full flex flex-col gap-3">
    <!-- Toolbar（固定在顶部，不随表格滚动） -->
    <div class="flex gap-2 flex-wrap items-center shrink-0">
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
      <UiButton variant="primary" @click="openCreate(null, newButtonDefaultType)">
        <Plus :size="14" />
        {{ newButtonLabel }}
      </UiButton>
    </div>

    <!-- 表格 -->
    <div class="flex-1 min-h-0 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-auto">
      <table class="w-full text-sm border-collapse">
        <thead class="bg-[var(--color-surface-soft)] sticky top-0 z-10">
          <tr class="text-left text-[12px] font-semibold text-[var(--color-text-muted)]">
            <th class="px-3 py-2.5 w-[140px]">编号</th>
            <th class="px-3 py-2.5 w-[70px]">类型</th>
            <th class="px-3 py-2.5">标题</th>
            <th class="px-3 py-2.5 w-[90px]">状态</th>
            <th class="px-3 py-2.5 w-[70px]">优先级</th>
            <th class="px-3 py-2.5 w-[110px]">经办人</th>
            <th class="px-3 py-2.5 w-[140px]">迭代</th>
            <th class="px-3 py-2.5 w-[110px]">截止</th>
            <th class="px-3 py-2.5 w-[150px] text-right">操作</th>
          </tr>
        </thead>

        <!-- 树形：无筛选时 -->
        <tbody v-if="!hasFilter">
          <tr v-if="loading && items.length === 0">
            <td colspan="9" class="px-3 py-10 text-center text-[var(--color-text-muted)]">
              <Loader2 :size="14" class="inline animate-spin mr-1" />
              加载中…
            </td>
          </tr>
          <tr v-else-if="tree.length === 0">
            <td colspan="9" class="px-3 py-10 text-center text-[var(--color-text-faint)]">
              还没有工作项，去概览页建一个迭代开始拆吧
            </td>
          </tr>
          <tr
            v-for="row in tree"
            :key="row.item.id"
            class="border-t border-[var(--color-border)] cursor-pointer transition-colors hover:bg-[var(--color-surface-soft)]"
            :class="row.item.type === 'story' && row.depth === 0 ? 'bg-[var(--color-primary-soft)]/30 font-medium' : ''"
            @click="openEdit(row.item)"
          >
            <td class="px-3 py-2.5 font-mono text-[12px] text-[var(--color-text-soft)]">
              <span class="inline-flex items-center gap-1.5" :style="{ paddingLeft: `${row.depth * 18}px` }">
                <button
                  v-if="row.hasChildren"
                  type="button"
                  class="w-6 h-6 flex items-center justify-center rounded-md text-[var(--color-text-muted)] hover:text-[var(--color-primary)] hover:bg-[var(--color-primary-soft)] active:scale-95 transition-all cursor-pointer"
                  :title="expanded[row.item.id] !== false ? '折叠' : '展开'"
                  @click.stop="toggle(row.item.id)"
                >
                  <ChevronDown v-if="expanded[row.item.id] !== false" :size="16" />
                  <ChevronRight v-else :size="16" />
                </button>
                <span v-else class="w-6 h-6 inline-block" />
                {{ row.item.key }}
              </span>
            </td>
            <td class="px-3 py-2.5">
              <UiBadge :color="TYPE_META[row.item.type].color">{{ TYPE_META[row.item.type].label }}</UiBadge>
            </td>
            <td class="px-3 py-2.5 truncate max-w-0 text-[var(--color-text)]" :title="row.item.title">{{ row.item.title }}</td>
            <td class="px-3 py-2.5">
              <UiBadge :color="STATUS_META[row.item.status].color">{{ STATUS_META[row.item.status].label }}</UiBadge>
            </td>
            <td class="px-3 py-2.5">
              <span
                class="inline-flex items-center px-2 py-0.5 rounded text-[11px] font-bold text-white"
                :style="{ background: PRIORITY_META[row.item.priority].color }"
              >
                {{ PRIORITY_META[row.item.priority].label }}
              </span>
            </td>
            <td class="px-3 py-2.5 text-[var(--color-text)]">{{ assigneeLabel(row.item.assignee_id) }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">{{ iterationName(row.item.iteration_id) }}</td>
            <td class="px-3 py-2.5 text-[var(--color-text-muted)]">{{ row.item.due_date ?? '—' }}</td>
            <td class="px-3 py-2.5 text-right">
              <div class="inline-flex items-center gap-2 justify-end">
                <button
                  v-if="row.canHostChild && store.canManage"
                  type="button"
                  class="inline-flex items-center gap-0.5 text-[var(--color-primary)] hover:underline cursor-pointer"
                  title="在此需求下加任务 / Bug"
                  @click.stop="openCreate(row.item.id)"
                >
                  <Plus :size="12" />
                  子项
                </button>
                <button
                  v-if="store.canManage"
                  type="button"
                  class="inline-flex items-center gap-1 text-[var(--color-danger)] hover:underline cursor-pointer"
                  @click="onDelete(row.item, $event)"
                >
                  <Trash2 :size="13" />
                  删除
                </button>
              </div>
            </td>
          </tr>
        </tbody>

        <!-- 扁平：有筛选时 -->
        <tbody v-else>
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

    <WorkItemDialog
      v-model="dialogOpen"
      :editing-id="editingId"
      :parent-id="parentIdForNew"
      :default-type="defaultTypeForNew ?? undefined"
      :default-iteration-id="defaultIterationIdForNew ?? undefined"
      @saved="refresh"
      @navigate="(id: number) => { editingId = id; parentIdForNew = null; defaultTypeForNew = null; defaultIterationIdForNew = null }"
      @create-child="(parentId: number, type?: WorkItemType) => openCreate(parentId, type ?? null)"
    />
  </div>
</template>
