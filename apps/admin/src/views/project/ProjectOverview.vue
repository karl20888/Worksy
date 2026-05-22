<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { Loader2 } from 'lucide-vue-next'
import { useProjectStore } from '@/stores/project'
import { listWorkItems, STATUS_META, TYPE_META, type WorkItem } from '@/api/workItems'
import { UiAvatar, UiBadge } from '@/ui'

const store = useProjectStore()
const items = ref<WorkItem[]>([])
const loading = ref(false)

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

const byStatus = computed(() => {
  const acc: Record<string, number> = { backlog: 0, doing: 0, reviewing: 0, done: 0 }
  for (const i of items.value) acc[i.status]++
  return acc
})

const byType = computed(() => {
  const acc: Record<string, number> = { requirement: 0, task: 0, bug: 0 }
  for (const i of items.value) acc[i.type]++
  return acc
})

const total = computed(() => items.value.length)
const doneRate = computed(() => (total.value ? Math.round((byStatus.value.done / total.value) * 100) : 0))
</script>

<template>
  <div class="flex flex-col gap-4">
    <div
      v-if="loading"
      class="inline-flex items-center gap-1.5 text-sm text-[var(--color-text-muted)]"
    >
      <Loader2 :size="14" class="animate-spin" />
      加载中…
    </div>

    <!-- 第一行：整体进度 + 状态分布 -->
    <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-4">
        <div class="font-bold mb-3 text-[var(--color-text)]">整体进度</div>
        <div class="flex items-baseline gap-2 mb-2.5">
          <div class="text-[30px] font-bold text-[var(--color-primary)] leading-none">{{ doneRate }}%</div>
          <div class="text-sm text-[var(--color-text-muted)]">已完成（{{ byStatus.done }} / {{ total }}）</div>
        </div>
        <div class="h-3.5 rounded-full overflow-hidden bg-[var(--color-surface-soft)] border border-[var(--color-border)]">
          <div
            class="h-full bg-[var(--color-primary)] rounded-full transition-[width] duration-500 ease-out"
            :style="{ width: doneRate + '%' }"
          />
        </div>
      </div>

      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-4">
        <div class="font-bold mb-3 text-[var(--color-text)]">状态分布</div>
        <div class="flex gap-4">
          <div v-for="(meta, key) in STATUS_META" :key="key" class="flex flex-col items-center gap-1.5 flex-1">
            <UiBadge :color="meta.color">{{ meta.label }}</UiBadge>
            <div class="text-[22px] font-bold text-[var(--color-text)]">{{ byStatus[key] }}</div>
          </div>
        </div>
      </div>
    </div>

    <!-- 第二行：类型 + 成员 -->
    <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-4">
        <div class="font-bold mb-3 text-[var(--color-text)]">工作项类型</div>
        <div class="flex gap-4">
          <div v-for="(meta, key) in TYPE_META" :key="key" class="flex flex-col items-center gap-1.5 flex-1">
            <UiBadge :color="meta.color">{{ meta.label }}</UiBadge>
            <div class="text-[22px] font-bold text-[var(--color-text)]">{{ byType[key] }}</div>
          </div>
        </div>
      </div>

      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-4">
        <div class="font-bold mb-3 text-[var(--color-text)]">团队成员</div>
        <div class="flex flex-wrap gap-3">
          <div v-for="m in store.members" :key="m.user_id" class="flex items-center gap-2">
            <UiAvatar :name="m.display_name" :size="32" />
            <div>
              <div class="font-medium text-sm text-[var(--color-text)]">{{ m.display_name }}</div>
              <div class="text-xs text-[var(--color-text-muted)]">{{ m.role }}</div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
