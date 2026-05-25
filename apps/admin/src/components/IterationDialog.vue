<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { toast, confirmDialog } from '@/ui'
import { Loader2, Maximize2, Minimize2, Plus, X } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import {
  closeIteration as apiCloseIteration,
  createIteration,
  deleteIteration,
  getIteration,
  startIteration,
  updateIteration,
  type Iteration,
  type IterationStatus,
} from '@/api/iterations'
import {
  listWorkItems,
  PRIORITY_META,
  STATUS_META as WI_STATUS_META,
  TYPE_META,
  type WorkItem,
} from '@/api/workItems'
import { UiButton, UiDrawer, UiInput, UiSelect, UiTextarea, type SelectOption } from '@/ui'

const props = defineProps<{
  modelValue: boolean
  editingId?: number | null
}>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
  (e: 'saved', it: Iteration): void
  /** 点击迭代内某需求 → 父组件用 WorkItemDialog 打开它 */
  (e: 'navigate', storyId: number): void
  /** 点击"新建需求" → 父组件用 WorkItemDialog 切到 type=story, iteration_id=N 模式 */
  (e: 'createChild', iterationId: number): void
}>()

const store = useProjectStore()
const loading = ref(false)
const submitting = ref(false)
const childrenLoading = ref(false)
const isEdit = computed(() => props.editingId != null)
const isFullscreen = ref(false)
const drawerSize = computed(() => (isFullscreen.value ? '100%' : 760))

const form = reactive({
  name: '',
  goal: '',
  start_date: '',
  end_date: '',
  status: 'planned' as IterationStatus,
})

const errors = reactive({ name: '', start_date: '', end_date: '' })
const currentIter = ref<Iteration | null>(null)

const childStories = ref<WorkItem[]>([])
const childItemsByStory = ref<Record<number, WorkItem[]>>({})
const childViewMode = ref<'card' | 'list'>('card')

const drawerTitle = computed(() => (isEdit.value ? '编辑迭代' : '新建迭代'))

const ITER_STATUS_META: Record<IterationStatus, { label: string; color: string }> = {
  planned: { label: '规划中', color: '#6366f1' },
  active: { label: '进行中', color: '#10b981' },
  closed: { label: '已完结', color: '#94a3b8' },
}

const STATUS_OPTIONS: SelectOption[] = [
  { value: 'planned', label: '规划中' },
  { value: 'active', label: '进行中' },
  { value: 'closed', label: '已完结' },
]

function todayISO(offsetDays = 0): string {
  const d = new Date()
  d.setDate(d.getDate() + offsetDays)
  return d.toISOString().slice(0, 10)
}

function reset() {
  form.name = ''
  form.goal = ''
  form.start_date = todayISO(0)
  form.end_date = todayISO(13)
  form.status = 'planned'
  errors.name = ''
  errors.start_date = ''
  errors.end_date = ''
  currentIter.value = null
  childStories.value = []
  childItemsByStory.value = {}
}

async function loadEdit(id: number) {
  loading.value = true
  childStories.value = []
  childItemsByStory.value = {}
  try {
    const it = await getIteration(id)
    currentIter.value = it
    form.name = it.name
    form.goal = it.goal ?? ''
    form.start_date = it.start_date
    form.end_date = it.end_date
    form.status = it.status
  } finally {
    loading.value = false
  }
  if (currentIter.value && store.current) {
    await loadChildren(currentIter.value.id, store.current.id)
  }
}

async function loadChildren(iterId: number, projectId: number) {
  childrenLoading.value = true
  try {
    const all = await listWorkItems(projectId, {})
    const stories = all.filter((w) => w.type === 'story' && w.iteration_id === iterId)
    stories.sort((a, b) => a.id - b.id)
    childStories.value = stories
    const m: Record<number, WorkItem[]> = {}
    for (const s of stories) m[s.id] = all.filter((w) => w.parent_id === s.id)
    childItemsByStory.value = m
  } finally {
    childrenLoading.value = false
  }
}

watch(
  [() => props.modelValue, () => props.editingId],
  ([open, id], [oldOpen, oldId]) => {
    if (!open) return
    if (id != null) {
      if (id !== oldId || !oldOpen) loadEdit(id)
    } else if (!oldOpen) {
      reset()
    }
  },
)

function validate() {
  errors.name = ''
  errors.start_date = ''
  errors.end_date = ''
  let ok = true
  if (!form.name.trim()) {
    errors.name = '请输入迭代名称'
    ok = false
  }
  if (!form.start_date) {
    errors.start_date = '请选择开始日期'
    ok = false
  }
  if (!form.end_date) {
    errors.end_date = '请选择结束日期'
    ok = false
  }
  if (form.start_date && form.end_date && form.start_date > form.end_date) {
    errors.end_date = '结束日期不能早于开始日期'
    ok = false
  }
  return ok
}

async function onSubmit() {
  if (!validate() || !store.current) return
  submitting.value = true
  try {
    let saved: Iteration
    if (isEdit.value) {
      saved = await updateIteration(props.editingId!, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
        status: form.status,
      })
      toast.success('已保存')
    } else {
      saved = await createIteration(store.current.id, {
        name: form.name,
        goal: form.goal || undefined,
        start_date: form.start_date,
        end_date: form.end_date,
      })
      toast.success(`迭代「${saved.name}」已创建`)
    }
    await store.reloadIterations()
    emit('saved', saved)
    emit('update:modelValue', false)
  } finally {
    submitting.value = false
  }
}

async function onStart() {
  if (!currentIter.value) return
  const ok = await confirmDialog({
    message: `开始迭代「${currentIter.value.name}」？承诺点数会被锁定，用于 Velocity 趋势。`,
    type: 'info',
  })
  if (!ok) return
  await startIteration(currentIter.value.id)
  toast.success('迭代已开始 🚀')
  await store.reloadIterations()
  await loadEdit(currentIter.value.id)
}

async function onClose() {
  if (!currentIter.value) return
  const unfinished = currentIter.value.stats.total_count - currentIter.value.stats.done_count
  const ok = await confirmDialog({
    message:
      unfinished > 0
        ? `关闭迭代「${currentIter.value.name}」？仍有 ${unfinished} 项未完成。`
        : `关闭迭代「${currentIter.value.name}」？所有工作项已完成 🎉`,
    type: unfinished > 0 ? 'warning' : 'info',
  })
  if (!ok) return
  await apiCloseIteration(currentIter.value.id)
  toast.success('迭代已关闭 🏁')
  await store.reloadIterations()
  await loadEdit(currentIter.value.id)
}

async function onDelete() {
  if (!currentIter.value) return
  const ok = await confirmDialog({
    message: `确认删除迭代「${currentIter.value.name}」？里面的需求会脱离归属（不会被一起删）。`,
    type: 'danger',
  })
  if (!ok) return
  await deleteIteration(currentIter.value.id)
  toast.success('已删除')
  await store.reloadIterations()
  emit('update:modelValue', false)
}

function navigateToStory(id: number) {
  emit('navigate', id)
}
function createChildStory() {
  if (currentIter.value) emit('createChild', currentIter.value.id)
}

function statsOf(storyId: number) {
  const kids = childItemsByStory.value[storyId] ?? []
  const tasks = kids.filter((k) => k.type === 'task').length
  const bugs = kids.filter((k) => k.type === 'bug').length
  const done = kids.filter((k) => k.status === 'done').length
  const total = kids.length
  return { tasks, bugs, done, total, percent: total ? Math.round((done / total) * 100) : 0 }
}

function toggleFullscreen() {
  isFullscreen.value = !isFullscreen.value
}
function closeDrawer() {
  emit('update:modelValue', false)
}

const openProxy = computed({
  get: () => props.modelValue,
  set: (v: boolean) => emit('update:modelValue', v),
})
</script>

<template>
  <UiDrawer v-model:open="openProxy" :size="drawerSize" :title="drawerTitle">
    <!-- header -->
    <div
      class="sticky top-0 z-[5] flex flex-col gap-2.5 px-5 py-3.5 bg-[var(--color-surface)] border-b border-[var(--color-border)]"
    >
      <div class="flex items-center justify-between gap-3">
        <div class="flex items-center gap-2.5 min-w-0">
          <span
            v-if="isEdit && currentIter"
            class="inline-block font-mono text-[13px] font-bold bg-[var(--color-primary)] text-white px-2.5 py-[3px] rounded-md tracking-wider"
          >
            #{{ currentIter.id }}
          </span>
          <span class="text-[13px] text-[var(--color-text-muted)] font-medium">
            {{ drawerTitle }}
          </span>
        </div>
        <div class="flex items-center gap-0.5">
          <button
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]"
            :class="isFullscreen && '!bg-[var(--color-primary-soft)] !text-[var(--color-primary)]'"
            :title="isFullscreen ? '退出全屏' : '全屏展开'"
            @click="toggleFullscreen"
          >
            <component :is="isFullscreen ? Minimize2 : Maximize2" :size="14" />
          </button>
          <button
            type="button"
            class="w-8 h-8 inline-flex items-center justify-center rounded-md transition-colors cursor-pointer text-[var(--color-text-muted)] hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
            title="关闭"
            @click="closeDrawer"
          >
            <X :size="14" />
          </button>
        </div>
      </div>

      <h2 v-if="isEdit && form.name" class="m-0 text-xl font-bold text-[var(--color-text)] leading-snug">
        {{ form.name }}
      </h2>

      <div v-if="isEdit" class="flex items-center gap-1.5 flex-wrap">
        <span
          class="inline-flex items-center gap-1 text-xs font-semibold px-2.5 py-[3px] rounded-full"
          :style="{
            background: ITER_STATUS_META[form.status].color + '22',
            color: ITER_STATUS_META[form.status].color,
          }"
        >{{ ITER_STATUS_META[form.status].label }}</span>
        <span class="text-[11px] text-[var(--color-text-faint)]">
          {{ form.start_date }} ~ {{ form.end_date }}
        </span>
      </div>
    </div>

    <!-- body -->
    <div class="flex-1 overflow-y-auto px-5 py-4">
      <div v-if="loading" class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] mb-3">
        <Loader2 :size="14" class="animate-spin" />加载中…
      </div>

      <div :class="isFullscreen ? 'mx-auto max-w-[880px] w-full' : ''">
        <form class="flex flex-col gap-4" @submit.prevent="onSubmit">
          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              名称 <span class="text-[var(--color-danger)]">*</span>
            </label>
            <UiInput
              v-model="form.name"
              placeholder="Sprint 1 / Q1-第一轮 / 移动端 1.0 体验…"
              :error="!!errors.name"
            />
            <p v-if="errors.name" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.name }}</p>
          </div>

          <div>
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
              目标 / 描述（可选）
            </label>
            <UiTextarea v-model="form.goal" :rows="3" maxlength="500" placeholder="本迭代要交付什么？" />
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
                开始日期 <span class="text-[var(--color-danger)]">*</span>
              </label>
              <UiInput v-model="form.start_date" type="date" :error="!!errors.start_date" />
              <p v-if="errors.start_date" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.start_date }}</p>
            </div>
            <div>
              <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">
                结束日期 <span class="text-[var(--color-danger)]">*</span>
              </label>
              <UiInput v-model="form.end_date" type="date" :error="!!errors.end_date" />
              <p v-if="errors.end_date" class="text-xs text-[var(--color-danger)] mt-1">{{ errors.end_date }}</p>
            </div>
          </div>

          <div v-if="isEdit">
            <label class="block text-xs font-semibold text-[var(--color-text-soft)] mb-1.5">状态</label>
            <UiSelect v-model="form.status" :options="STATUS_OPTIONS" />
          </div>

          <!-- 编辑模式额外操作：开始 / 关闭 / 删除 -->
          <div v-if="isEdit && currentIter && store.canManage" class="flex items-center gap-2 flex-wrap pt-1">
            <UiButton
              v-if="currentIter.status === 'planned'"
              variant="primary"
              @click.prevent="onStart"
            >🚀 开始迭代</UiButton>
            <UiButton
              v-if="currentIter.status === 'active'"
              variant="primary"
              @click.prevent="onClose"
            >🏁 关闭迭代</UiButton>
            <UiButton variant="secondary" @click.prevent="onDelete">删除迭代</UiButton>
          </div>

          <!-- 内部需求 -->
          <template v-if="isEdit">
            <div class="flex items-center gap-3 mt-2">
              <div class="h-px flex-1 bg-[var(--color-border)]" />
              <span class="text-xs font-semibold text-[var(--color-text-muted)]">
                内部需求
                <span class="ml-1 text-[var(--color-text-faint)] font-normal">({{ childStories.length }})</span>
              </span>
              <div class="h-px flex-1 bg-[var(--color-border)]" />
            </div>

            <div class="flex items-center justify-between gap-2">
              <p class="text-xs text-[var(--color-text-faint)] m-0">点击需求穿透查看任务与 Bug</p>
              <div class="flex items-center gap-2">
                <button
                  type="button"
                  class="inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-xs font-semibold
                         bg-[var(--color-primary)] text-white hover:opacity-90 cursor-pointer"
                  @click="createChildStory"
                >
                  <Plus :size="12" />
                  新建需求
                </button>
                <div class="inline-flex rounded-md border border-[var(--color-border)] overflow-hidden text-xs">
                  <button
                    type="button"
                    class="px-2.5 py-1 cursor-pointer transition-colors"
                    :class="
                      childViewMode === 'card'
                        ? 'bg-[var(--color-primary)] text-white'
                        : 'bg-[var(--color-surface)] text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)]'
                    "
                    @click="childViewMode = 'card'"
                  >卡片</button>
                  <button
                    type="button"
                    class="px-2.5 py-1 cursor-pointer transition-colors border-l border-[var(--color-border)]"
                    :class="
                      childViewMode === 'list'
                        ? 'bg-[var(--color-primary)] text-white'
                        : 'bg-[var(--color-surface)] text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)]'
                    "
                    @click="childViewMode = 'list'"
                  >列表</button>
                </div>
              </div>
            </div>

            <div
              v-if="childrenLoading"
              class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
            >
              <Loader2 :size="12" class="animate-spin" />加载子需求…
            </div>

            <div
              v-else-if="childStories.length === 0"
              class="flex items-center justify-center gap-2 px-3 py-6 rounded-lg border border-dashed border-[var(--color-border)] bg-[var(--color-surface-soft)] text-sm text-[var(--color-text-faint)]"
            >
              该迭代下还没有需求
            </div>

            <div
              v-else-if="childViewMode === 'card'"
              class="grid grid-cols-2 gap-3"
            >
              <div
                v-for="s in childStories"
                :key="s.id"
                class="group flex flex-col gap-2 p-3.5 rounded-xl border border-[var(--color-border)] bg-[var(--color-surface)] cursor-pointer transition-all hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-sm)]"
                @click="navigateToStory(s.id)"
              >
                <div class="flex items-center gap-1.5">
                  <span class="font-mono text-[11px] text-[var(--color-text-soft)]">{{ s.key }}</span>
                  <span
                    class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
                    :style="{
                      background: WI_STATUS_META[s.status].color + '22',
                      color: WI_STATUS_META[s.status].color,
                    }"
                  >{{ WI_STATUS_META[s.status].label }}</span>
                  <span
                    class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
                    :style="{ background: PRIORITY_META[s.priority].color }"
                  >{{ PRIORITY_META[s.priority].label }}</span>
                </div>
                <div class="text-sm font-semibold text-[var(--color-text)] line-clamp-2" :title="s.title">{{ s.title }}</div>
                <div class="flex flex-col gap-1">
                  <div class="flex items-center justify-between text-[11px] text-[var(--color-text-muted)]">
                    <span>{{ statsOf(s.id).done }} / {{ statsOf(s.id).total }} 子项完成</span>
                    <span class="font-bold">{{ statsOf(s.id).percent }}%</span>
                  </div>
                  <div class="h-1.5 rounded-full bg-[var(--color-border)] overflow-hidden">
                    <div
                      class="h-full bg-[var(--color-primary)] rounded-full transition-all"
                      :style="{ width: statsOf(s.id).percent + '%' }"
                    />
                  </div>
                </div>
                <div class="flex items-center gap-3 text-[11px] text-[var(--color-text-muted)]">
                  <span class="inline-flex items-center gap-1">
                    <span class="w-1.5 h-1.5 rounded-full" :style="{ background: TYPE_META.task.color }" />
                    {{ statsOf(s.id).tasks }} 任务
                  </span>
                  <span class="inline-flex items-center gap-1">
                    <span class="w-1.5 h-1.5 rounded-full" :style="{ background: TYPE_META.bug.color }" />
                    {{ statsOf(s.id).bugs }} Bug
                  </span>
                </div>
              </div>
            </div>

            <div v-else class="rounded-lg border border-[var(--color-border)] overflow-hidden">
              <table class="w-full text-sm border-collapse">
                <thead class="bg-[var(--color-surface-soft)]">
                  <tr class="text-left text-[11px] font-semibold text-[var(--color-text-muted)]">
                    <th class="px-3 py-2 w-[80px]">编号</th>
                    <th class="px-3 py-2">标题</th>
                    <th class="px-3 py-2 w-[70px]">状态</th>
                    <th class="px-3 py-2 w-[60px]">P</th>
                    <th class="px-3 py-2 w-[60px]">任务</th>
                    <th class="px-3 py-2 w-[60px]">Bug</th>
                    <th class="px-3 py-2 w-[110px]">进度</th>
                  </tr>
                </thead>
                <tbody>
                  <tr
                    v-for="s in childStories"
                    :key="s.id"
                    class="border-t border-[var(--color-border)] cursor-pointer hover:bg-[var(--color-surface-soft)]"
                    @click="navigateToStory(s.id)"
                  >
                    <td class="px-3 py-2 font-mono text-[11px] text-[var(--color-text-soft)]">{{ s.key }}</td>
                    <td class="px-3 py-2 truncate max-w-0 text-[var(--color-text)]" :title="s.title">{{ s.title }}</td>
                    <td class="px-3 py-2">
                      <span
                        class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-semibold"
                        :style="{ background: WI_STATUS_META[s.status].color + '22', color: WI_STATUS_META[s.status].color }"
                      >{{ WI_STATUS_META[s.status].label }}</span>
                    </td>
                    <td class="px-3 py-2">
                      <span
                        class="inline-flex items-center px-1.5 py-0.5 rounded text-[10px] font-bold text-white"
                        :style="{ background: PRIORITY_META[s.priority].color }"
                      >{{ PRIORITY_META[s.priority].label }}</span>
                    </td>
                    <td class="px-3 py-2 text-[var(--color-text-muted)]">{{ statsOf(s.id).tasks }}</td>
                    <td class="px-3 py-2 text-[var(--color-text-muted)]">{{ statsOf(s.id).bugs }}</td>
                    <td class="px-3 py-2">
                      <div class="flex items-center gap-1.5">
                        <div class="h-1.5 flex-1 rounded-full bg-[var(--color-border)] overflow-hidden">
                          <div class="h-full bg-[var(--color-primary)]" :style="{ width: statsOf(s.id).percent + '%' }" />
                        </div>
                        <span class="text-[10px] text-[var(--color-text-muted)] w-[28px] text-right">{{ statsOf(s.id).percent }}%</span>
                      </div>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
          </template>
        </form>
      </div>
    </div>

    <!-- footer -->
    <div
      class="flex justify-end items-center gap-2 px-5 py-3 border-t border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="secondary" @click="closeDrawer">取消</UiButton>
      <UiButton variant="primary" :loading="submitting" @click="onSubmit">
        {{ isEdit ? '保存' : '创建' }}
      </UiButton>
    </div>
  </UiDrawer>
</template>
