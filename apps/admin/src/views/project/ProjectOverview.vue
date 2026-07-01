<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Loader2, Plus } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  listWorkItems,
  PRIORITY_META,
  STATUS_META,
  TYPE_META,
  type WorkItem,
  type WorkItemType,
} from '@/api/workItems'
import type { Iteration } from '@/api/iterations'
import WorkItemDialog from '@/components/WorkItemDialog.vue'
import IterationDialog from '@/components/IterationDialog.vue'
import { UiAvatar, UiButton } from '@/ui'

const store = useProjectStore()
const router = useRouter()
const items = ref<WorkItem[]>([])
const loading = ref(false)

const projectId = computed(() => store.current?.id ?? null)

/** 钻到列表 Tab 并预填指定的状态筛选 */
function drillByStatus(status: string) {
  if (projectId.value == null) return
  router.push({ name: 'project-list', params: { id: projectId.value }, query: { status } })
}
/** 钻到列表 Tab 并预填指定的类型筛选 */
function drillByType(type: string) {
  if (projectId.value == null) return
  router.push({ name: 'project-list', params: { id: projectId.value }, query: { type } })
}
/** 跳到成员 Tab */
function gotoMembers() {
  if (projectId.value == null) return
  router.push({ name: 'project-members', params: { id: projectId.value } })
}

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    items.value = await listWorkItems(store.current.id)
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.current?.id, refresh)

async function refreshAll() {
  await Promise.all([refresh(), store.reloadIterations()])
}

// ============== 统计 ==============

const byStatus = computed(() => {
  const acc: Record<string, number> = { backlog: 0, doing: 0, reviewing: 0, done: 0 }
  for (const i of items.value) acc[i.status]++
  return acc
})

const byType = computed(() => {
  const acc: Record<string, number> = { story: 0, task: 0, bug: 0 }
  for (const i of items.value) acc[i.type]++
  return acc
})

const total = computed(() => items.value.length)
const doneRate = computed(() => (total.value ? Math.round((byStatus.value.done / total.value) * 100) : 0))

// ============== 需求视角分组 ==============

const requirementGroups = computed(() => {
  const stories = items.value.filter((it) => it.type === 'story')
  const iterMap = new Map<number, Iteration>(store.iterations.map((it) => [it.id, it]))
  const byIter = new Map<number | null, { iteration: Iteration | null; stories: WorkItem[] }>()
  for (const s of stories) {
    const iterId = s.iteration_id
    const key: number | null = iterId != null && iterMap.has(iterId) ? iterId : null
    const iteration = key != null ? iterMap.get(key) ?? null : null
    if (!byIter.has(key)) byIter.set(key, { iteration, stories: [] })
    byIter.get(key)!.stories.push(s)
  }
  const out = Array.from(byIter.values())
  const statusOrder: Record<string, number> = { active: 0, planned: 1, closed: 2 }
  out.sort((a, b) => {
    if (!a.iteration && !b.iteration) return 0
    if (!a.iteration) return 1
    if (!b.iteration) return -1
    const so = (statusOrder[a.iteration.status] ?? 9) - (statusOrder[b.iteration.status] ?? 9)
    if (so !== 0) return so
    return a.iteration.start_date < b.iteration.start_date ? 1 : -1
  })
  for (const g of out) g.stories.sort((a, b) => a.id - b.id)
  return out
})

function statsOfStory(storyId: number) {
  const kids = items.value.filter((it) => it.parent_id === storyId)
  const tasks = kids.filter((k) => k.type === 'task').length
  const bugs = kids.filter((k) => k.type === 'bug').length
  const done = kids.filter((k) => k.status === 'done').length
  const total = kids.length
  const percent = total === 0 ? 0 : Math.round((done / total) * 100)
  return { tasks, bugs, done, total, percent }
}

// ============== Dialog 串联 ==============

const dialogOpen = ref(false)
const editingId = ref<number | null>(null)
const parentIdForNew = ref<number | null>(null)
const defaultTypeForNew = ref<WorkItemType | null>(null)
const defaultIterationIdForNew = ref<number | null>(null)

const iterationDialogOpen = ref(false)
const editingIterationId = ref<number | null>(null)

function openEditStory(s: WorkItem) {
  editingId.value = s.id
  parentIdForNew.value = null
  defaultTypeForNew.value = null
  defaultIterationIdForNew.value = null
  dialogOpen.value = true
}

function openIterationCreate() {
  editingIterationId.value = null
  iterationDialogOpen.value = true
}
function openIterationEdit(iter: Iteration) {
  editingIterationId.value = iter.id
  iterationDialogOpen.value = true
}
function openStoryUnderIteration(iterId: number) {
  iterationDialogOpen.value = false
  editingId.value = null
  parentIdForNew.value = null
  defaultTypeForNew.value = 'story'
  defaultIterationIdForNew.value = iterId
  dialogOpen.value = true
}
function openWorkItemFromIteration(id: number) {
  iterationDialogOpen.value = false
  editingId.value = id
  parentIdForNew.value = null
  defaultTypeForNew.value = null
  defaultIterationIdForNew.value = null
  dialogOpen.value = true
}

// 深链：?wi=ID 直接打开工作项详情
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

const canManage = computed(() => store.canManage)
</script>

<template>
  <div class="h-full flex flex-col gap-4">
    <!-- ============ 紧凑统计条 ============ -->
    <div class="shrink-0 grid grid-cols-1 lg:grid-cols-[1fr_1.4fr_1.2fr_1.4fr] gap-3">
      <!-- 整体进度 -->
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-3.5 py-2.5">
        <div class="flex items-center justify-between mb-1.5">
          <span class="text-[11px] font-semibold text-[var(--color-text-muted)] uppercase tracking-wide">整体进度</span>
          <span class="text-[18px] font-bold text-[var(--color-primary)] leading-none">{{ doneRate }}%</span>
        </div>
        <div class="h-1.5 rounded-full overflow-hidden bg-[var(--color-surface-soft)] border border-[var(--color-border)]">
          <div
            class="h-full bg-[var(--color-primary)] rounded-full transition-[width] duration-500 ease-out"
            :style="{ width: doneRate + '%' }"
          />
        </div>
        <div class="text-[11px] text-[var(--color-text-faint)] mt-1">
          {{ byStatus.done }} / {{ total }} 已完成
        </div>
      </div>

      <!-- 状态分布（点单项 → 列表按状态筛选） -->
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-3.5 py-2.5">
        <div class="text-[11px] font-semibold text-[var(--color-text-muted)] uppercase tracking-wide mb-1.5">状态分布</div>
        <div class="flex gap-1.5">
          <button
            v-for="(meta, key) in STATUS_META"
            :key="key"
            type="button"
            class="flex items-center gap-1.5 px-1.5 py-0.5 rounded transition-colors cursor-pointer
                   hover:bg-[var(--color-surface-soft)] active:scale-95"
            :title="`钻到列表，按状态 ${meta.label} 筛选`"
            @click="drillByStatus(key)"
          >
            <span class="inline-block w-1.5 h-1.5 rounded-full" :style="{ background: meta.color }" />
            <span class="text-xs text-[var(--color-text-muted)]">{{ meta.label }}</span>
            <span class="text-[15px] font-bold text-[var(--color-text)] leading-none">{{ byStatus[key] }}</span>
          </button>
        </div>
      </div>

      <!-- 工作项类型（点单项 → 列表按类型筛选） -->
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-3.5 py-2.5">
        <div class="text-[11px] font-semibold text-[var(--color-text-muted)] uppercase tracking-wide mb-1.5">工作项类型</div>
        <div class="flex gap-1.5">
          <button
            v-for="(meta, key) in TYPE_META"
            :key="key"
            type="button"
            class="flex items-center gap-1.5 px-1.5 py-0.5 rounded transition-colors cursor-pointer
                   hover:bg-[var(--color-surface-soft)] active:scale-95"
            :title="`钻到列表，按类型 ${meta.label} 筛选`"
            @click="drillByType(key)"
          >
            <span class="inline-block w-1.5 h-1.5 rounded-full" :style="{ background: meta.color }" />
            <span class="text-xs text-[var(--color-text-muted)]">{{ meta.label }}</span>
            <span class="text-[15px] font-bold text-[var(--color-text)] leading-none">{{ byType[key] }}</span>
          </button>
        </div>
      </div>

      <!-- 团队（整张卡可点 → 成员 Tab） -->
      <button
        type="button"
        class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-3.5 py-2.5
               text-left transition-colors cursor-pointer hover:bg-[var(--color-surface-soft)] hover:border-[var(--color-primary)]/40
               active:scale-[0.99]"
        title="跳到成员 Tab"
        @click="gotoMembers"
      >
        <div class="flex items-center justify-between mb-1.5">
          <span class="text-[11px] font-semibold text-[var(--color-text-muted)] uppercase tracking-wide">团队</span>
          <span class="text-[11px] text-[var(--color-text-faint)]">{{ store.members.length }} 人 →</span>
        </div>
        <div class="flex items-center -space-x-1.5">
          <div
            v-for="m in store.members.slice(0, 8)"
            :key="m.user_id"
            class="ring-2 ring-[var(--color-surface)] rounded-full"
            :title="`${m.display_name} · ${m.role}`"
          >
            <UiAvatar :name="m.display_name" :src="m.avatar_url" :size="26" />
          </div>
          <div
            v-if="store.members.length > 8"
            class="ml-1.5 inline-flex items-center justify-center w-[26px] h-[26px] rounded-full bg-[var(--color-surface-soft)] border border-[var(--color-border)] text-[10px] font-semibold text-[var(--color-text-muted)]"
            :title="`还有 ${store.members.length - 8} 位成员`"
          >
            +{{ store.members.length - 8 }}
          </div>
        </div>
      </button>
    </div>

    <!-- ============ 需求视角 ============ -->
    <div class="shrink-0 flex items-center justify-between mt-1">
      <div class="flex items-baseline gap-2">
        <h3 class="m-0 text-base font-bold text-[var(--color-text)]">需求视角</h3>
        <span class="text-xs text-[var(--color-text-faint)]">
          按迭代分组，点击迭代头编辑迭代，点击需求卡看子任务
        </span>
      </div>
      <UiButton v-if="canManage" variant="primary" @click="openIterationCreate">
        <Plus :size="14" />
        新建迭代
      </UiButton>
    </div>

    <div class="flex-1 min-h-0 overflow-y-auto">
      <div
        v-if="loading && items.length === 0"
        class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] py-10 justify-center"
      >
        <Loader2 :size="14" class="animate-spin" />加载中…
      </div>
      <div
        v-else-if="requirementGroups.length === 0"
        class="text-center py-10 text-[var(--color-text-faint)] rounded-lg border border-dashed border-[var(--color-border)]"
      >
        还没有需求，<span v-if="canManage">点右上「新建迭代」开始拆吧</span>
        <span v-else>等团队建好迭代再开始</span>
      </div>

      <div v-else class="flex flex-col gap-5">
      <div
        v-for="g in requirementGroups"
        :key="g.iteration?.id ?? 0"
        class="flex flex-col gap-2.5"
      >
        <div
          class="flex items-center gap-2 pl-1 flex-wrap rounded-md px-1 py-1 -mx-1 transition-colors"
          :class="g.iteration ? 'cursor-pointer hover:bg-[var(--color-surface-soft)]' : ''"
          @click="g.iteration && openIterationEdit(g.iteration)"
        >
          <template v-if="g.iteration">
            <span
              class="inline-block px-1.5 py-0.5 rounded text-[10px] font-semibold"
              :style="{ background: '#8b5cf622', color: '#8b5cf6' }"
            >迭代</span>
            <span class="text-sm font-semibold text-[var(--color-text)]">{{ g.iteration.name }}</span>
            <span
              class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
              :style="{
                background:
                  g.iteration.status === 'active'
                    ? '#10b98122'
                    : g.iteration.status === 'planned'
                    ? '#6366f122'
                    : '#94a3b822',
                color:
                  g.iteration.status === 'active'
                    ? '#10b981'
                    : g.iteration.status === 'planned'
                    ? '#6366f1'
                    : '#94a3b8',
              }"
            >
              {{ g.iteration.status === 'active' ? '进行中' : g.iteration.status === 'planned' ? '计划中' : '已结束' }}
            </span>
            <span class="text-[11px] text-[var(--color-text-faint)]">
              {{ g.iteration.start_date }} ~ {{ g.iteration.end_date }}
            </span>
          </template>
          <span v-else class="text-sm font-semibold text-[var(--color-text-muted)]">
            🪂 游离需求（没挂迭代）
          </span>
          <span class="text-xs text-[var(--color-text-faint)]">· {{ g.stories.length }} 个需求</span>
        </div>
        <div class="grid grid-cols-[repeat(auto-fill,minmax(280px,1fr))] gap-3">
          <div
            v-for="s in g.stories"
            :key="s.id"
            class="group flex flex-col gap-2 p-3.5 rounded-xl border border-[var(--color-border)] bg-[var(--color-surface)] cursor-pointer transition-all hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-sm)]"
            @click="openEditStory(s)"
          >
            <div class="flex items-center gap-1.5 flex-wrap">
              <span class="font-mono text-[11px] text-[var(--color-text-soft)]">{{ s.key }}</span>
              <span
                class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
                :style="{
                  background: STATUS_META[s.status].color + '22',
                  color: STATUS_META[s.status].color,
                }"
              >{{ STATUS_META[s.status].label }}</span>
              <span
                class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
                :style="{ background: PRIORITY_META[s.priority].color }"
              >{{ PRIORITY_META[s.priority].label }}</span>
            </div>
            <div class="text-sm font-semibold text-[var(--color-text)] line-clamp-2" :title="s.title">
              {{ s.title }}
            </div>
            <div class="flex flex-col gap-1">
              <div class="flex items-center justify-between text-[11px] text-[var(--color-text-muted)]">
                <span>{{ statsOfStory(s.id).done }} / {{ statsOfStory(s.id).total }} 子项完成</span>
                <span class="font-bold">{{ statsOfStory(s.id).percent }}%</span>
              </div>
              <div class="h-1.5 rounded-full bg-[var(--color-border)] overflow-hidden">
                <div
                  class="h-full bg-[var(--color-primary)] rounded-full transition-all"
                  :style="{ width: statsOfStory(s.id).percent + '%' }"
                />
              </div>
            </div>
            <div class="flex items-center gap-3 text-[11px] text-[var(--color-text-muted)]">
              <span class="inline-flex items-center gap-1">
                <span class="w-1.5 h-1.5 rounded-full" :style="{ background: TYPE_META.task.color }" />
                {{ statsOfStory(s.id).tasks }} 任务
              </span>
              <span class="inline-flex items-center gap-1">
                <span class="w-1.5 h-1.5 rounded-full" :style="{ background: TYPE_META.bug.color }" />
                {{ statsOfStory(s.id).bugs }} Bug
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
    </div>

    <WorkItemDialog
      v-model="dialogOpen"
      :editing-id="editingId"
      :parent-id="parentIdForNew"
      :default-type="defaultTypeForNew ?? undefined"
      :default-iteration-id="defaultIterationIdForNew ?? undefined"
      @saved="refreshAll"
      @navigate="(id: number) => { editingId = id; parentIdForNew = null; defaultTypeForNew = null; defaultIterationIdForNew = null }"
      @create-child="(parentId: number, type?: WorkItemType) => { editingId = null; parentIdForNew = parentId; defaultTypeForNew = type ?? null; defaultIterationIdForNew = null; dialogOpen = true }"
    />

    <IterationDialog
      v-model="iterationDialogOpen"
      :editing-id="editingIterationId"
      @saved="refreshAll"
      @navigate="openWorkItemFromIteration"
      @create-child="openStoryUnderIteration"
    />
  </div>
</template>
