<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { toast } from '@/ui'
import { Loader2 } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import { useAuthStore } from '@/stores/auth'
import { ROLE_LABELS } from '@/api/members'
import { UiBadge } from '@/ui'

const route = useRoute()
const router = useRouter()
const store = useProjectStore()
const auth = useAuthStore()

const projectId = computed(() => Number(route.params.id))

watch(
  projectId,
  async (id) => {
    if (!Number.isFinite(id)) return
    await store.enter(id)
  },
  { immediate: true },
)

const TAB_ALIAS: Record<string, string> = {
  'project-test-case-detail': 'project-test-cases',
  'project-drawing-detail': 'project-drawings',
  'project-design-detail': 'project-designs',
  'project-repo-detail': 'project-code',
}

const activeTab = computed(() => {
  const name = (route.name as string) ?? 'project-overview'
  return TAB_ALIAS[name] ?? name
})

// --- Tab 拖拽排序 ---

const DEFAULT_TAB_ORDER = [
  'project-overview',
  'project-board',
  'project-list',
  'project-test-cases',
  'project-gantt',
  'project-docs',
  'project-drawings',
  'project-designs',
  'project-code',
  'project-members',
  'project-activity',
]

const TAB_MAP: Record<string, { value: string; label: string }> = {
  'project-overview':  { value: 'project-overview',  label: '概览' },
  'project-board':     { value: 'project-board',     label: '看板' },
  'project-list':      { value: 'project-list',      label: '列表' },
  'project-test-cases':{ value: 'project-test-cases',label: '测试用例' },
  'project-gantt':     { value: 'project-gantt',     label: '甘特' },
  'project-docs':      { value: 'project-docs',      label: '文档' },
  'project-drawings':  { value: 'project-drawings',  label: '画板' },
  'project-designs':   { value: 'project-designs',   label: '设计' },
  'project-code':      { value: 'project-code',      label: '代码' },
  'project-members':   { value: 'project-members',   label: '成员' },
  'project-activity':  { value: 'project-activity',  label: '动态' },
}

const TAB_ITEMS = computed(() => {
  const prefs = auth.user?.preferences?.project_tab_order as string[] | undefined
  const order = (prefs && prefs.length > 0) ? prefs : DEFAULT_TAB_ORDER

  const items = order
    .map(key => TAB_MAP[key])
    .filter(Boolean)

  // 追加"设置"（如果 canManage），始终在末尾
  if (store.canManage) {
    items.push({ value: 'project-settings', label: '设置' })
  }

  return items
})

// 拖拽状态
const dragIndex = ref<number | null>(null)
const dragOverIndex = ref<number | null>(null)

function onDragStart(e: DragEvent, index: number) {
  dragIndex.value = index
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = 'move'
  }
}

function onDragOver(_e: DragEvent, index: number) {
  dragOverIndex.value = index
}

function onDragLeave(_e: DragEvent, _index: number) {
  dragOverIndex.value = null
}

function onDragEnd() {
  dragIndex.value = null
  dragOverIndex.value = null
}

async function onDrop(_e: DragEvent, targetIndex: number) {
  if (dragIndex.value === null || dragIndex.value === targetIndex) {
    dragIndex.value = null
    dragOverIndex.value = null
    return
  }

  const currentOrder = TAB_ITEMS.value.map(t => t.value)
  const moved = currentOrder.splice(dragIndex.value, 1)[0]
  currentOrder.splice(targetIndex, 0, moved)

  // 去掉"设置"再存（它不在用户排序范围内）
  const newOrder = currentOrder.filter(k => k !== 'project-settings')

  try {
    await auth.updatePreference('project_tab_order', newOrder)
  } finally {
    dragIndex.value = null
    dragOverIndex.value = null
  }
}

// --- 键盘快捷键 ---

const TAB_BINDINGS: Record<string, { name: string; label: string }> = {
  o: { name: 'project-overview',     label: '概览' },
  b: { name: 'project-board',        label: '看板' },
  l: { name: 'project-list',         label: '列表' },
  t: { name: 'project-test-cases',   label: '测试用例' },
  g: { name: 'project-gantt',        label: '甘特' },
  d: { name: 'project-docs',         label: '文档' },
  m: { name: 'project-members',      label: '成员' },
  a: { name: 'project-activity',     label: '动态' },
  s: { name: 'project-settings',     label: '设置' },
}

let gModeUntil = 0
function isFormElement(el: EventTarget | null): boolean {
  const tag = (el as HTMLElement | null)?.tagName?.toLowerCase()
  return tag === 'input' || tag === 'textarea' || tag === 'select'
}

function onTabKey(e: KeyboardEvent) {
  if (isFormElement(e.target)) return
  if (e.metaKey || e.ctrlKey || e.altKey) return

  const now = Date.now()
  if (e.key === 'g' && now > gModeUntil) {
    gModeUntil = now + 1500
    return
  }
  if (now <= gModeUntil) {
    const binding = TAB_BINDINGS[e.key.toLowerCase()]
    if (binding && route.name !== binding.name) {
      e.preventDefault()
      router.push({ name: binding.name, params: { id: projectId.value } })
      toast.info(`→ ${binding.label}`, 800)
    }
    gModeUntil = 0
  }
}

onMounted(() => document.addEventListener('keydown', onTabKey))
onBeforeUnmount(() => {
  document.removeEventListener('keydown', onTabKey)
  store.leave()
})
</script>

<template>
  <div class="flex flex-col gap-3 h-full min-h-0">
    <div
      v-if="store.loading && !store.current"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)] py-6"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载项目中…
    </div>

    <template v-if="store.current">
      <!-- 项目头部 -->
      <div class="flex justify-between items-center px-4 py-3 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)]">
        <div class="flex items-center gap-3">
          <span class="font-bold text-sm px-2.5 py-1 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)]">
            {{ store.current.key }}
          </span>
          <div>
            <div class="text-lg font-semibold text-[var(--color-text)]">{{ store.current.name }}</div>
            <div class="text-[13px] text-[var(--color-text-muted)]">
              {{ store.current.description || '（暂无描述）' }}
            </div>
          </div>
        </div>
        <div class="flex gap-1.5">
          <UiBadge v-if="store.current.my_role">
            我的角色：{{ ROLE_LABELS[store.current.my_role] }}
          </UiBadge>
          <UiBadge v-if="store.current.status === 'archived'" variant="warning">已归档</UiBadge>
        </div>
      </div>

      <!-- 可拖拽排序的 Tab 栏（替代 UiTabs，因为 reka-ui 的 Tabs 不支持拖拽） -->
      <div class="border-b border-[var(--color-border)]">
        <div class="flex gap-1 -mb-px">
          <button
            v-for="(tab, index) in TAB_ITEMS"
            :key="tab.value"
            type="button"
            :class="[
              'relative px-4 py-2 text-sm font-medium cursor-pointer outline-none transition-colors select-none',
              'text-[var(--color-text-muted)] hover:text-[var(--color-text)]',
              activeTab === tab.value && '!text-[var(--color-primary)]',
              'focus-visible:bg-[var(--color-surface-soft)] focus-visible:rounded-t-md',
              tab.value !== 'project-settings' && 'cursor-grab',
              dragIndex === index && 'opacity-50',
              dragOverIndex === index && dragIndex !== index && 'rounded-l-md shadow-[inset_2px_0_0_0_var(--color-primary)]',
            ]"
            :draggable="tab.value !== 'project-settings'"
            @dragstart="onDragStart($event, index)"
            @dragover.prevent="onDragOver($event, index)"
            @dragleave="onDragLeave($event, index)"
            @dragend="onDragEnd"
            @drop="onDrop($event, index)"
            @click="router.push({ name: tab.value, params: { id: projectId } })"
          >
            {{ tab.label }}
            <span
              class="absolute left-2 right-2 -bottom-px h-0.5 rounded-t transition-colors pointer-events-none"
              :class="activeTab === tab.value ? 'bg-[var(--color-primary)]' : 'bg-transparent'"
            />
          </button>
        </div>
      </div>

      <!-- 内容区：填满剩余高度并自身滚动，使项目头+tabs 固定、详情页(设计/画板)可用 h-full 精确占满视口 -->
      <div class="flex-1 min-h-0 overflow-y-auto">
        <router-view />
      </div>
    </template>
  </div>
</template>
