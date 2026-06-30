<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import dayjs from 'dayjs'
import { toast } from '@/ui'
import { Loader2 } from 'lucide-vue-next'
import {
  fetchGantt,
  type GanttBar,
  type GanttResponse,
  type GanttScope,
} from '@/api/dashboard'
import { useAuthStore } from '@/stores/auth'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiRadioGroup } from '@/ui'
import WorksyGantt, {
  type WgBar,
  type WgGroup,
} from '@/components/WorksyGantt.vue'

const auth = useAuthStore()
const router = useRouter()

const scope = ref<GanttScope>(auth.isSuperAdmin ? 'org' : 'user')
const timeRange = ref<'30d' | 'all'>('30d')
const loading = ref(false)
const data = ref<GanttResponse | null>(null)

const BAR_PALETTE: Record<string, string> = {
  story: '#4e7e6b',
  task:        '#4a6db5',
  bug:         '#a55a5a',
}
const BAR_PALETTE_DONE = '#9aa1ad'

function inTimeRange(b: GanttBar): boolean {
  if (timeRange.value === 'all') return true
  const today = dayjs().startOf('day')
  const start = today.subtract(15, 'day')
  const end = today.add(15, 'day')
  const bs = dayjs(b.start)
  const be = dayjs(b.end)
  return !be.isBefore(start) && !bs.isAfter(end)
}

function toWgBar(b: GanttBar): WgBar {
  return {
    id: b.id,
    key: b.key,
    title: b.title,
    start: b.start,
    end: b.end,
    type: b.type,
    status: b.status,
    projectId: b.project_id,
  }
}

const groups = computed<WgGroup[]>(() => {
  if (!data.value) return []
  const byAssignee = new Map<string, { bar: WgBar; raw: GanttBar }[]>()
  for (const r of data.value.rows) {
    for (const b of r.bars) {
      if (!inTimeRange(b)) continue
      const arr = byAssignee.get(r.label) ?? []
      arr.push({ bar: toWgBar(b), raw: b })
      byAssignee.set(r.label, arr)
    }
  }
  const sortedKeys = [...byAssignee.keys()].sort((a, b) => a.localeCompare(b, 'zh'))
  return sortedKeys.map((label) => {
    const items = byAssignee.get(label)!
    items.sort((a, b) => a.raw.start.localeCompare(b.raw.start))
    return {
      label,
      items: items.map(({ bar }) => ({
        label: `${bar.key}  ${bar.title}`,
        bar,
      })),
    }
  })
})

const totalCount = computed(() =>
  groups.value.reduce((sum, g) => sum + g.items.length, 0),
)
const assigneeCount = computed(() => groups.value.length)

const timeStart = computed(() => {
  if (timeRange.value !== 'all') {
    return dayjs().subtract(15, 'day').format('YYYY-MM-DD')
  }
  const dates = groups.value.flatMap((g) => g.items.map((i) => i.bar.start))
  if (dates.length === 0) return dayjs().format('YYYY-MM-DD')
  return dates.reduce((a, b) => (a < b ? a : b))
})

const timeEnd = computed(() => {
  if (timeRange.value !== 'all') {
    return dayjs().add(15, 'day').format('YYYY-MM-DD')
  }
  const dates = groups.value.flatMap((g) => g.items.map((i) => i.bar.end))
  if (dates.length === 0) return dayjs().add(30, 'day').format('YYYY-MM-DD')
  return dates.reduce((a, b) => (a > b ? a : b))
})

async function refresh() {
  loading.value = true
  try {
    const params: { scope: GanttScope; id?: number } = { scope: scope.value }
    if (scope.value === 'user') params.id = auth.user?.id
    data.value = await fetchGantt(params)
  } catch (e) {
    console.error(e)
    toast.error('加载甘特数据失败')
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(scope, refresh)

function onBarClick(bar: WgBar) {
  router.push({
    name: 'project-list',
    params: { id: String(bar.projectId) },
    query: { wi: String(bar.id) },
  })
}

const SCOPE_ITEMS = computed(() => [
  { value: 'org' as GanttScope,  label: '全公司', disabled: !auth.isSuperAdmin },
  { value: 'user' as GanttScope, label: '我经办的' },
])

const RANGE_ITEMS = [
  { value: '30d' as const, label: '近 30 天' },
  { value: 'all' as const, label: '全部' },
]
</script>

<template>
  <div class="flex flex-col gap-2.5">
    <div class="flex items-center justify-between gap-4 flex-wrap">
      <div class="flex items-center gap-3">
        <UiRadioGroup v-model="scope" :items="SCOPE_ITEMS" />
        <UiRadioGroup v-model="timeRange" :items="RANGE_ITEMS" />
      </div>
      <div class="flex items-center gap-3.5 text-xs text-[var(--color-text-muted)]">
        <span v-if="loading" class="inline-flex items-center gap-1">
          <Loader2 :size="12" class="animate-spin" />加载中…
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="w-2.5 h-2.5 rounded-sm inline-block" :style="{ background: BAR_PALETTE.story }" />需求
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="w-2.5 h-2.5 rounded-sm inline-block" :style="{ background: BAR_PALETTE.task }" />任务
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="w-2.5 h-2.5 rounded-sm inline-block" :style="{ background: BAR_PALETTE.bug }" />Bug
        </span>
        <span class="inline-flex items-center gap-1.5">
          <span class="w-2.5 h-2.5 rounded-sm inline-block opacity-60" :style="{ background: BAR_PALETTE_DONE }" />已完成
        </span>
      </div>
    </div>

    <div class="text-xs text-[var(--color-text-muted)]">
      共 <b class="text-[var(--color-text-soft)]">{{ totalCount }}</b> 条工作项 · 分布在
      <b class="text-[var(--color-text-soft)]">{{ assigneeCount }}</b> 人 ·
      {{ timeRange === '30d' ? '今日 ±15 天的窗口' : '全部时间范围' }}
    </div>

    <EmptyArt v-if="!loading && totalCount === 0" type="box" title="所选范围里没有可显示的工作项" />
    <WorksyGantt
      v-else
      :groups="groups"
      :time-start="timeStart"
      :time-end="timeEnd"
      @bar-click="onBarClick"
    />
  </div>
</template>
