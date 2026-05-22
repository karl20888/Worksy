<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import {
  actionMeta,
  listAuditLogs,
  type AuditEntry,
} from '@/api/audit'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiButton } from '@/ui'

const props = defineProps<{
  projectId?: number
}>()

const entries = ref<AuditEntry[]>([])
const loading = ref(false)
const loadingMore = ref(false)
const hasMore = ref(true)

const actionFilter = ref<string | null>(null)
const actorFilter = ref<number | null>(null)

const PAGE_SIZE = 30

async function refresh() {
  loading.value = true
  hasMore.value = true
  try {
    entries.value = await listAuditLogs({
      project_id: props.projectId,
      target_type: actionFilter.value
        ? actionFilter.value.split('.')[0]
        : undefined,
      actor_id: actorFilter.value ?? undefined,
      limit: PAGE_SIZE,
    })
    if (entries.value.length < PAGE_SIZE) hasMore.value = false
  } finally {
    loading.value = false
  }
}

async function loadMore() {
  if (loadingMore.value || !hasMore.value || entries.value.length === 0) return
  loadingMore.value = true
  try {
    const oldestId = entries.value[entries.value.length - 1].id
    const more = await listAuditLogs({
      project_id: props.projectId,
      target_type: actionFilter.value
        ? actionFilter.value.split('.')[0]
        : undefined,
      actor_id: actorFilter.value ?? undefined,
      before_id: oldestId,
      limit: PAGE_SIZE,
    })
    entries.value.push(...more)
    if (more.length < PAGE_SIZE) hasMore.value = false
  } finally {
    loadingMore.value = false
  }
}

onMounted(refresh)
watch(() => props.projectId, refresh)
watch(actionFilter, refresh)
watch(actorFilter, refresh)

function dayLabel(iso: string): string {
  const d = new Date(iso)
  const today = new Date()
  today.setHours(0, 0, 0, 0)
  const yesterday = new Date(today.getTime() - 86_400_000)
  const dDay = new Date(d.getFullYear(), d.getMonth(), d.getDate())
  if (dDay.getTime() === today.getTime()) return '今天'
  if (dDay.getTime() === yesterday.getTime()) return '昨天'
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

const grouped = computed(() => {
  const groups = new Map<string, AuditEntry[]>()
  for (const e of entries.value) {
    const key = dayLabel(e.created_at)
    const arr = groups.get(key) ?? []
    arr.push(e)
    groups.set(key, arr)
  }
  return Array.from(groups.entries()).map(([day, items]) => ({ day, items }))
})

function relativeTime(iso: string): string {
  const t = new Date(iso).getTime()
  const diff = Date.now() - t
  if (diff < 60_000) return '刚刚'
  if (diff < 3600_000) return `${Math.floor(diff / 60_000)} 分钟前`
  if (diff < 86_400_000) return `${Math.floor(diff / 3600_000)} 小时前`
  return new Date(iso).toLocaleTimeString().slice(0, 5)
}

const QUICK_FILTERS: { key: string | null; label: string }[] = [
  { key: null, label: '全部' },
  { key: 'work_item.create', label: '工作项' },
  { key: 'work_item.status_change', label: '状态' },
  { key: 'member.add', label: '成员' },
  { key: 'comment.create', label: '评论' },
  { key: 'iteration.create', label: '迭代' },
]
</script>

<template>
  <div class="flex flex-col gap-3.5">
    <div class="flex items-center justify-between gap-3 flex-wrap">
      <div class="flex gap-1.5 flex-wrap">
        <button
          v-for="f in QUICK_FILTERS"
          :key="String(f.key)"
          type="button"
          class="px-3 py-1 rounded-full text-xs border bg-[var(--color-surface)] cursor-pointer transition-colors"
          :class="
            actionFilter === f.key
              ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)] border-[var(--color-primary)] font-semibold'
              : 'text-[var(--color-text-muted)] border-[var(--color-border)] hover:text-[var(--color-primary)] hover:border-[var(--color-primary)]'
          "
          @click="actionFilter = f.key"
        >
          {{ f.label }}
        </button>
      </div>
      <UiButton variant="ghost" size="sm" @click="refresh">
        <RefreshCw :size="13" :class="loading && 'animate-spin'" />
        刷新
      </UiButton>
    </div>

    <EmptyArt
      v-if="!loading && entries.length === 0"
      type="chart"
      title="还没有操作记录"
      hint="项目里发生的关键动作会汇集到这里"
    />

    <div v-else class="flex flex-col gap-[18px]">
      <div v-for="g in grouped" :key="g.day" class="flex flex-col gap-1.5">
        <div class="sticky top-0 z-[5] flex items-center gap-2 py-1.5 bg-[var(--color-bg)]">
          <span class="font-bold text-[13px] text-[var(--color-text)] px-3 py-[3px] rounded-full bg-[var(--color-surface)] border border-[var(--color-border)]">
            {{ g.day }}
          </span>
          <span class="text-xs text-[var(--color-text-faint)]">{{ g.items.length }} 条</span>
        </div>

        <div class="flex flex-col gap-2 pl-4 ml-4 border-l-2 border-[var(--color-border)]">
          <div
            v-for="e in g.items"
            :key="e.id"
            class="flex gap-3 px-3 py-2.5 rounded-lg bg-[var(--color-surface)] border border-[var(--color-border)] relative transition-all hover:shadow-[var(--shadow)] hover:translate-x-0.5"
          >
            <div
              class="w-9 h-9 rounded-full text-white inline-flex items-center justify-center font-bold text-sm shrink-0 relative"
              :style="{ background: actionMeta(e.action).color }"
            >
              {{ e.actor_name.slice(0, 1) }}
              <span
                class="absolute -bottom-0.5 -right-0.5 w-[18px] h-[18px] inline-flex items-center justify-center rounded-full text-[11px] bg-[var(--color-surface)] border-2 border-[var(--color-bg)]"
              >
                {{ actionMeta(e.action).emoji }}
              </span>
            </div>
            <div class="flex-1 min-w-0">
              <div class="flex items-center gap-2 mb-1 text-[13px]">
                <span class="font-semibold text-[var(--color-text)]">{{ e.actor_name }}</span>
                <span
                  class="text-[11px] px-2 py-px rounded font-semibold"
                  :style="{
                    background: actionMeta(e.action).color + '22',
                    color: actionMeta(e.action).color,
                  }"
                >
                  {{ actionMeta(e.action).label }}
                </span>
                <span class="flex-1" />
                <span class="text-[11px] text-[var(--color-text-faint)]">{{ relativeTime(e.created_at) }}</span>
              </div>
              <div class="text-[13px] leading-snug text-[var(--color-text-soft)]">{{ e.summary }}</div>
            </div>
          </div>
        </div>
      </div>

      <div v-if="hasMore" class="text-center py-4">
        <UiButton variant="secondary" :loading="loadingMore" @click="loadMore">加载更多</UiButton>
      </div>
      <div v-else-if="entries.length > 0" class="text-center text-xs text-[var(--color-text-faint)] py-4">
        — 没有更早的记录了 —
      </div>
    </div>
  </div>
</template>
