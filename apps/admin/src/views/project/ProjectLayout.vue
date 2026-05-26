<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { toast } from '@/ui'
import { Loader2 } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import { ROLE_LABELS } from '@/api/members'
import { UiBadge, UiTabs } from '@/ui'

const route = useRoute()
const router = useRouter()
const store = useProjectStore()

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
  'project-requirement-detail': 'project-requirements',
  'project-wiki-page': 'project-wiki',
  'project-test-case-detail': 'project-test-cases',
  'project-drawing-detail': 'project-drawings',
}

const activeTab = computed(() => {
  const name = (route.name as string) ?? 'project-overview'
  return TAB_ALIAS[name] ?? name
})

const TAB_ITEMS = computed(() => {
  const base = [
    { value: 'project-overview',     label: '概览' },
    { value: 'project-board',        label: '看板' },
    { value: 'project-list',         label: '列表' },
    { value: 'project-requirements', label: '产品需求' },
    { value: 'project-test-cases',   label: '测试用例' },
    { value: 'project-test-runs',    label: '测试执行' },
    { value: 'project-gantt',        label: '甘特' },
    { value: 'project-docs',         label: '文档' },
    { value: 'project-wiki',         label: '产品 Wiki' },
    { value: 'project-drawings',     label: '画板' },
    { value: 'project-members',      label: '成员' },
    { value: 'project-activity',     label: '动态' },
  ]
  if (store.canManage) {
    base.push({ value: 'project-settings', label: '设置' })
  }
  return base
})

function onTabChange(name: string) {
  router.push({ name, params: { id: projectId.value } })
}

const TAB_BINDINGS: Record<string, { name: string; label: string }> = {
  o: { name: 'project-overview',     label: '概览' },
  b: { name: 'project-board',        label: '看板' },
  l: { name: 'project-list',         label: '列表' },
  r: { name: 'project-requirements', label: '产品需求' },
  t: { name: 'project-test-cases',   label: '测试用例' },
  e: { name: 'project-test-runs',    label: '测试执行' },
  g: { name: 'project-gantt',        label: '甘特' },
  d: { name: 'project-docs',         label: '文档' },
  w: { name: 'project-wiki',         label: '产品 Wiki' },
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
  <div class="flex flex-col gap-3">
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

      <UiTabs :model-value="activeTab" :items="TAB_ITEMS" @update:model-value="onTabChange" />

      <div class="min-h-[200px]">
        <router-view />
      </div>
    </template>
  </div>
</template>
