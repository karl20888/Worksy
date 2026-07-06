<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { Plus, Loader2 } from 'lucide-vue-next'
import draggable from 'vuedraggable'
import { useProjectStore } from '@/stores/project'
import {
  listWorkItems,
  updateWorkItem,
  PRIORITY_META,
  STATUS_META,
  STATUS_ORDER,
  TYPE_META,
  type WorkItem,
  type WorkItemStatus,
  type WorkItemType,
} from '@/api/workItems'
import WorkItemDialog from '@/components/WorkItemDialog.vue'
import { confirmDialog, UiButton, UiSelect, type SelectOption } from '@/ui'

const store = useProjectStore()
const loading = ref(false)

const columns = reactive<Record<WorkItemStatus, WorkItem[]>>({
  backlog: [],
  doing: [],
  reviewing: [],
  done: [],
})

const dialogOpen = ref(false)
const dialogColumn = ref<WorkItemStatus>('backlog')
const editingId = ref<number | null>(null)
const parentIdForNew = ref<number | null>(null)
const defaultTypeForNew = ref<WorkItemType | null>(null)

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    const all = await listWorkItems(store.current.id, {
      iteration_id: store.selectedIterationId ?? undefined,
    })
    for (const s of STATUS_ORDER) columns[s] = []
    for (const wi of all) columns[wi.status].push(wi)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.selectedIterationId, refresh)
watch(() => store.current?.id, refresh)

function isFormElement(el: EventTarget | null): boolean {
  const tag = (el as HTMLElement | null)?.tagName?.toLowerCase()
  return tag === 'input' || tag === 'textarea' || tag === 'select'
}
function onBoardKey(e: KeyboardEvent) {
  if (isFormElement(e.target)) return
  if (e.metaKey || e.ctrlKey || e.altKey) return
  if (dialogOpen.value) return
  if (e.key === 'c' || e.key === 'C') {
    e.preventDefault()
    openCreate('backlog')
  }
}
onMounted(() => document.addEventListener('keydown', onBoardKey))
onBeforeUnmount(() => document.removeEventListener('keydown', onBoardKey))

interface DragEvent {
  added?: { element: WorkItem; newIndex: number }
  removed?: { element: WorkItem; oldIndex: number }
  moved?: { element: WorkItem; oldIndex: number; newIndex: number }
}

/** 各列 WIP 限制（来自项目设置；缺失代表不限） */
const wipLimits = computed(() => store.current?.wip_limits ?? {})

/** 各列累计故事点（用于列头显示） */
function columnPoints(status: WorkItemStatus): number {
  return columns[status].reduce((sum, w) => sum + (w.story_point ?? 0), 0)
}

/** 是否超过 WIP 限制（仅 doing/reviewing 检查；backlog/done 不限） */
function columnOverLimit(status: WorkItemStatus): boolean {
  const limit = (wipLimits.value as Record<string, number | undefined>)[status]
  if (limit == null) return false
  return columns[status].length > limit
}

async function onColumnChange(status: WorkItemStatus, evt: DragEvent) {
  if (!evt.added) return
  const item = evt.added.element
  if (item.status === status) return
  // WIP 软提示：进入后是否会超限
  const limit = (wipLimits.value as Record<string, number | undefined>)[status]
  if (limit != null && columns[status].length > limit) {
    const ok = await confirmDialog({
      message: `「${STATUS_META[status].label}」WIP 已限 ${limit}，当前 ${columns[status].length}。是否继续？`,
      type: 'warning',
    })
    if (!ok) {
      await refresh()
      return
    }
  }
  try {
    const updated = await updateWorkItem(item.id, { status })
    const list = columns[status]
    const idx = list.findIndex((x) => x.id === item.id)
    if (idx >= 0) list[idx] = updated
  } catch {
    await refresh()
  }
}

function openCreate(status: WorkItemStatus) {
  dialogColumn.value = status
  editingId.value = null
  parentIdForNew.value = null
  defaultTypeForNew.value = null
  dialogOpen.value = true
}

function openEdit(item: WorkItem) {
  editingId.value = item.id
  parentIdForNew.value = null
  defaultTypeForNew.value = null
  dialogOpen.value = true
}

/** Story 详情内点"任务"/"Bug" → 同一 Drawer 切到新建子项模式 */
function openCreateChild(parentId: number, type?: WorkItemType) {
  editingId.value = null
  parentIdForNew.value = parentId
  defaultTypeForNew.value = type ?? null
  dialogOpen.value = true
}

const iterationOptions = computed<SelectOption[]>(() =>
  store.iterations.map((i) => ({ value: i.id, label: `${i.name} · ${i.start_date}` })),
)

const iterationValue = computed<number | null>({
  get: () => store.selectedIterationId,
  set: (v) => {
    store.selectedIterationId = v == null ? null : Number(v)
  },
})

function assigneeLabel(id: number | null) {
  if (id == null) return '未分配'
  return store.memberOf(id)?.display_name ?? `#${id}`
}
</script>

<template>
  <div class="h-full flex flex-col gap-3">
    <!-- Toolbar -->
    <div class="flex justify-between items-center shrink-0">
      <div class="w-[260px]">
        <UiSelect v-model="iterationValue" :options="iterationOptions" placeholder="未排迭代 / 全部" clearable />
      </div>
      <div class="flex items-center gap-3">
        <span
          v-if="loading"
          class="inline-flex items-center gap-1 text-xs text-[var(--color-text-muted)]"
        >
          <Loader2 :size="12" class="animate-spin" />
          加载中…
        </span>
        <UiButton variant="primary" @click="openCreate('backlog')">
          <Plus :size="14" />
          新建工作项
        </UiButton>
      </div>
    </div>

    <!-- 4 列看板 -->
    <div class="grid grid-cols-4 gap-3.5 flex-1 min-h-0" style="grid-template-rows: 1fr">
      <div
        v-for="status in STATUS_ORDER"
        :key="status"
        class="flex flex-col min-h-0 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface-soft)]"
        :style="{ '--col-accent': STATUS_META[status].color }"
      >
        <div
          class="shrink-0 flex items-center gap-2 px-3.5 py-3 border-b border-[var(--color-border)] font-semibold"
          :class="columnOverLimit(status) && 'bg-[var(--color-danger-soft)]'"
        >
          <span class="w-2.5 h-2.5 rounded-full shrink-0" :style="{ background: STATUS_META[status].color }" />
          <span class="flex-1 text-[var(--color-text)]">{{ STATUS_META[status].label }}</span>
          <span
            class="inline-flex items-center justify-center text-xs px-2 py-px rounded-full border bg-[var(--color-surface)]"
            :class="
              columnOverLimit(status)
                ? 'border-[var(--color-danger)] text-[var(--color-danger)] font-bold'
                : 'border-[var(--color-border)] text-[var(--color-text-muted)]'
            "
            :title="(wipLimits as Record<string, number>)[status] != null ? `WIP 限制 ${(wipLimits as Record<string, number>)[status]}` : '无 WIP 限制'"
          >
            <template v-if="(wipLimits as Record<string, number>)[status] != null">
              {{ columns[status].length }} / {{ (wipLimits as Record<string, number>)[status] }}
            </template>
            <template v-else>
              {{ columns[status].length }}
            </template>
          </span>
          <span
            v-if="columnPoints(status) > 0"
            class="inline-flex items-center text-[10px] px-1.5 py-px rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] font-bold"
            title="本列累计故事点"
          >
            {{ columnPoints(status) }} pt
          </span>
          <button
            type="button"
            class="w-6 h-6 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)]"
            :title="`在${STATUS_META[status].label}新建`"
            @click="openCreate(status)"
          >
            <Plus :size="14" />
          </button>
        </div>

        <draggable
          :list="columns[status]"
          group="workitems"
          item-key="id"
          :animation="180"
          ghost-class="board-ghost"
          class="flex-1 flex flex-col gap-2 p-2.5 overflow-y-auto min-h-0"
          @change="(e: DragEvent) => onColumnChange(status, e)"
        >
          <template #item="{ element }">
            <div
              class="shrink-0 group relative overflow-hidden rounded-[10px] pl-4 pr-3 py-3 border border-[var(--color-border)] bg-[var(--color-surface)] shadow-[var(--shadow-sm)] cursor-pointer transition-all hover:-translate-y-0.5 hover:shadow-[var(--shadow)]"
              :style="{
                '--prio-color': PRIORITY_META[(element as WorkItem).priority].color,
                borderColor: 'var(--color-border)',
              }"
              @mouseenter="(ev: MouseEvent) => ((ev.currentTarget as HTMLElement).style.borderColor = PRIORITY_META[(element as WorkItem).priority].color)"
              @mouseleave="(ev: MouseEvent) => ((ev.currentTarget as HTMLElement).style.borderColor = 'var(--color-border)')"
              @click="openEdit(element)"
            >
              <span
                class="absolute left-0 top-0 bottom-0 w-1"
                :style="{ background: PRIORITY_META[(element as WorkItem).priority].color }"
              />
              <div class="flex items-center gap-2 mb-1.5">
                <span
                  class="px-2 py-0.5 rounded text-[11px] font-semibold tracking-wide"
                  :style="{
                    background: TYPE_META[(element as WorkItem).type].color + '22',
                    color: TYPE_META[(element as WorkItem).type].color,
                  }"
                >
                  {{ TYPE_META[(element as WorkItem).type].label }}
                </span>
                <span class="text-[11px] font-mono text-[var(--color-text-faint)]">{{ (element as WorkItem).key }}</span>
                <span
                  class="ml-auto px-1.5 py-px rounded text-[11px] font-bold"
                  :style="{
                    color: PRIORITY_META[(element as WorkItem).priority].color,
                    background: PRIORITY_META[(element as WorkItem).priority].color + '1f',
                  }"
                >
                  {{ PRIORITY_META[(element as WorkItem).priority].label }}
                </span>
              </div>
              <div class="text-sm font-medium leading-snug mb-2 text-[var(--color-text)]">
                {{ (element as WorkItem).title }}
              </div>
              <div class="flex justify-between items-center text-xs text-[var(--color-text-muted)]">
                <span class="inline-flex items-center gap-1.5">
                  <span class="w-[18px] h-[18px] rounded-full bg-[var(--color-primary)] text-white text-[10px] font-bold inline-flex items-center justify-center">
                    {{ assigneeLabel((element as WorkItem).assignee_id).slice(0, 1) }}
                  </span>
                  {{ assigneeLabel((element as WorkItem).assignee_id) }}
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <span
                    v-if="(element as WorkItem).story_point != null"
                    class="w-5 h-5 inline-flex items-center justify-center rounded-full bg-[var(--color-primary-soft)] text-[var(--color-primary)] text-[11px] font-bold"
                    title="故事点"
                  >
                    {{ (element as WorkItem).story_point }}
                  </span>
                  <span
                    v-if="(element as WorkItem).estimate_hours != null"
                    class="text-[10px] text-[var(--color-text-faint)]"
                    title="预估工时"
                  >
                    ~{{ (element as WorkItem).estimate_hours }}h
                  </span>
                  <span
                    v-if="(element as WorkItem).due_date"
                    class="px-1.5 py-px rounded-full text-[11px] bg-[var(--color-warning-soft)] text-[var(--color-warning)]"
                  >
                    📅 {{ (element as WorkItem).due_date }}
                  </span>
                </span>
              </div>
            </div>
          </template>
          <template #footer>
            <div
              v-if="columns[status].length === 0"
              class="mt-1 text-center text-xs text-[var(--color-text-faint)] py-7 px-3 rounded-lg border-[1.5px] border-dashed border-[var(--color-border)]"
            >
              <div class="text-xl mb-1 opacity-50">⬇</div>
              <div>拖卡片到这里</div>
            </div>
          </template>
        </draggable>
      </div>
    </div>

    <WorkItemDialog
      v-model="dialogOpen"
      :editing-id="editingId"
      :parent-id="parentIdForNew"
      :default-type="defaultTypeForNew ?? undefined"
      :default-status="dialogColumn"
      :default-iteration-id="store.selectedIterationId"
      @saved="refresh"
      @navigate="(id: number) => { editingId = id; parentIdForNew = null; defaultTypeForNew = null }"
      @create-child="(parentId: number, type?: WorkItemType) => openCreateChild(parentId, type)"
    />
  </div>
</template>

<style scoped>
:deep(.board-ghost) {
  opacity: 0.35;
}
</style>
