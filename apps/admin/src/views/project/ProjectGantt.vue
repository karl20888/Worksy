<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import dayjs from 'dayjs'
import { toast } from '@/ui'
import { Loader2 } from 'lucide-vue-next'
import { fetchGantt, type GanttBar, type GanttResponse } from '@/api/dashboard'
import { useProjectStore } from '@/stores/project'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiSelect, type SelectOption } from '@/ui'
import WorksyGantt, {
  type WgBar,
  type WgGroup,
} from '@/components/WorksyGantt.vue'

const store = useProjectStore()
const router = useRouter()
const loading = ref(false)
const data = ref<GanttResponse | null>(null)

const BAR_PALETTE: Record<string, string> = {
  story: '#4e7e6b',
  task:        '#4a6db5',
  bug:         '#a55a5a',
}
const BAR_PALETTE_DONE = '#9aa1ad'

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

const timeStart = computed(() => {
  const dates = groups.value.flatMap((g) => g.items.map((i) => i.bar.start))
  if (dates.length === 0) return dayjs().format('YYYY-MM-DD')
  return dates.reduce((a, b) => (a < b ? a : b))
})

const timeEnd = computed(() => {
  const dates = groups.value.flatMap((g) => g.items.map((i) => i.bar.end))
  if (dates.length === 0) return dayjs().add(30, 'day').format('YYYY-MM-DD')
  return dates.reduce((a, b) => (a > b ? a : b))
})

async function refresh() {
  if (!store.current) return
  loading.value = true
  try {
    data.value = await fetchGantt({
      scope: 'project',
      id: store.current.id,
      iteration_id: store.selectedIterationId ?? undefined,
    })
  } catch (e) {
    console.error(e)
    toast.error('加载甘特数据失败')
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(() => store.current?.id, refresh)
watch(() => store.selectedIterationId, refresh)

function onBarClick(bar: WgBar) {
  router.push({
    name: 'project-list',
    params: { id: String(bar.projectId) },
    query: { wi: String(bar.id) },
  })
}

const iterationOptions = computed<SelectOption[]>(() =>
  store.iterations.map((it) => ({ value: it.id, label: `${it.name} (${it.status})` })),
)
</script>

<template>
  <div class="h-full flex flex-col gap-2.5">
    <div class="shrink-0 flex items-center justify-between">
      <div class="w-[240px]">
        <UiSelect
          :model-value="store.selectedIterationId"
          :options="iterationOptions"
          placeholder="全部迭代"
          clearable
          @update:model-value="(v: number | string | null) => (store.selectedIterationId = v == null || v === '' ? null : Number(v))"
        />
      </div>
      <div class="flex items-center gap-3.5 text-xs text-[var(--color-text-muted)]">
        <span
          v-if="loading"
          class="inline-flex items-center gap-1"
        >
          <Loader2 :size="12" class="animate-spin" />
          加载中…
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

    <div class="flex-1 min-h-0">
      <EmptyArt
        v-if="data && totalCount === 0"
        type="box"
        title="本项目里还没有设置起止日期的工作项"
      />
      <WorksyGantt
        v-else
        :groups="groups"
        :time-start="timeStart"
        :time-end="timeEnd"
        @bar-click="onBarClick"
      />
    </div>
  </div>
</template>
