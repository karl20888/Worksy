<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { Line } from 'vue-chartjs'
import {
  CategoryScale,
  Chart as ChartJS,
  Filler,
  Legend,
  LinearScale,
  LineElement,
  PointElement,
  Title,
  Tooltip,
} from 'chart.js'
import { toast } from '@/ui'
import { AlertTriangle, Loader2, TrendingDown } from 'lucide-vue-next'
import {
  fetchBugTrend,
  fetchBurndown,
  type BugTrendResponse,
  type BurndownResponse,
  type BurndownUnit,
} from '@/api/dashboard'
import { useProjectStore } from '@/stores/project'
import { listProjects, type Project } from '@/api/projects'
import { listIterations, type Iteration } from '@/api/iterations'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiSelect, type SelectOption } from '@/ui'

ChartJS.register(
  CategoryScale,
  LinearScale,
  PointElement,
  LineElement,
  Title,
  Tooltip,
  Legend,
  Filler,
)

const store = useProjectStore()
const loading = ref(false)
const projects = ref<Project[]>([])
const iterations = ref<Iteration[]>([])

const selectedProjectId = ref<number | null>(null)
const selectedIterationId = ref<number | null>(null)
const burndownUnit = ref<BurndownUnit>('points')

const burndown = ref<BurndownResponse | null>(null)
const bugTrend = ref<BugTrendResponse | null>(null)

async function loadProjects() {
  projects.value = await listProjects()
  if (store.current) {
    selectedProjectId.value = store.current.id
  } else if (projects.value.length > 0) {
    selectedProjectId.value = projects.value[0].id
  }
}

async function loadIterations(projectId: number) {
  iterations.value = await listIterations(projectId)
  if (iterations.value.length > 0) {
    selectedIterationId.value =
      iterations.value.find((i) => i.status === 'active')?.id ?? iterations.value[0].id
  } else {
    selectedIterationId.value = null
  }
}

async function refresh() {
  if (!selectedProjectId.value) return
  loading.value = true
  try {
    const tasks: Promise<unknown>[] = []
    tasks.push(fetchBugTrend(selectedProjectId.value, 30).then((d) => (bugTrend.value = d)))
    if (selectedIterationId.value) {
      tasks.push(
        fetchBurndown(selectedIterationId.value, burndownUnit.value).then((d) => (burndown.value = d)),
      )
    } else {
      burndown.value = null
    }
    await Promise.all(tasks)
  } catch (e) {
    console.error(e)
    toast.error('加载图表失败')
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await loadProjects()
  if (selectedProjectId.value) await loadIterations(selectedProjectId.value)
  await refresh()
})

watch(selectedProjectId, async (v) => {
  if (v) {
    await loadIterations(v)
    await refresh()
  }
})
watch(selectedIterationId, refresh)
watch(burndownUnit, refresh)

const UNIT_OPTIONS: SelectOption[] = [
  { value: 'points', label: '故事点' },
  { value: 'count', label: '工作项数' },
]
const unitLabel = computed(() => (burndown.value?.unit === 'points' ? '故事点' : '工作项数'))

const burndownData = computed(() => {
  if (!burndown.value) return null
  return {
    labels: burndown.value.points.map((p) => p.date),
    datasets: [
      {
        label: '剩余',
        data: burndown.value.points.map((p) => p.remaining),
        borderColor: '#3b6fe0',
        backgroundColor: 'rgba(59, 111, 224, 0.15)',
        fill: true,
        tension: 0.2,
      },
      {
        label: '理想',
        data: burndown.value.points.map((p) => p.ideal),
        borderColor: '#9ca3af',
        borderDash: [6, 4],
        fill: false,
        tension: 0,
        pointRadius: 0,
      },
    ],
  }
})

const bugTrendData = computed(() => {
  if (!bugTrend.value) return null
  return {
    labels: bugTrend.value.points.map((p) => p.date),
    datasets: [
      {
        label: '新建 Bug',
        data: bugTrend.value.points.map((p) => p.created),
        borderColor: '#d23f3f',
        backgroundColor: 'rgba(210, 63, 63, 0.2)',
        fill: true,
        tension: 0.2,
      },
      {
        label: '解决 Bug',
        data: bugTrend.value.points.map((p) => p.resolved),
        borderColor: '#16a36a',
        backgroundColor: 'rgba(22, 163, 106, 0.2)',
        fill: true,
        tension: 0.2,
      },
    ],
  }
})

const chartOptions = {
  responsive: true,
  maintainAspectRatio: false,
  interaction: { mode: 'index' as const, intersect: false },
  plugins: { legend: { position: 'bottom' as const } },
  scales: {
    y: { beginAtZero: true, ticks: { precision: 0 } },
  },
}

const projectOptions = computed<SelectOption[]>(() =>
  projects.value.map((p) => ({ value: p.id, label: `${p.key} - ${p.name}` })),
)
const iterationOptions = computed<SelectOption[]>(() =>
  iterations.value.map((it) => ({ value: it.id, label: `${it.name} (${it.status})` })),
)
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="flex gap-3 items-center">
      <div class="w-[220px]">
        <UiSelect
          v-model="selectedProjectId"
          :options="projectOptions"
          placeholder="选择项目"
        />
      </div>
      <div class="w-[220px]">
        <UiSelect
          v-model="selectedIterationId"
          :options="iterationOptions"
          placeholder="选择迭代"
          clearable
        />
      </div>
      <div class="w-[150px]">
        <UiSelect v-model="burndownUnit" :options="UNIT_OPTIONS" />
      </div>
      <span
        v-if="loading"
        class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
      >
        <Loader2 :size="12" class="animate-spin" />加载中…
      </span>
    </div>

    <div class="grid grid-cols-12 gap-4">
      <div class="col-span-12 lg:col-span-7 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
        <div class="flex items-center gap-2 px-4 py-3 border-b border-[var(--color-border)] font-semibold text-[var(--color-text)]">
          <TrendingDown :size="16" class="text-[var(--color-primary)]" />
          迭代燃尽
          <span v-if="burndown" class="text-[var(--color-text-muted)] text-xs font-normal">
            ({{ burndown.start_date }} → {{ burndown.end_date }} · 共 {{ burndown.total }} {{ unitLabel === '故事点' ? 'pt' : '项' }})
          </span>
          <span
            v-if="burndown && burndownUnit === 'points' && burndown.unit === 'count'"
            class="ml-1 text-[10px] px-1.5 py-px rounded bg-[var(--color-warning-soft)] text-[var(--color-warning)] font-normal"
            title="本迭代下工作项均无故事点，已自动按工作项数燃尽"
          >
            自动回退按数量
          </span>
        </div>
        <div class="p-4">
          <div class="h-[340px] relative">
            <Line v-if="burndownData" :data="burndownData" :options="chartOptions" />
            <EmptyArt v-else type="box" title="选择一个迭代查看燃尽图" />
          </div>
        </div>
      </div>

      <div class="col-span-12 lg:col-span-5 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
        <div class="flex items-center gap-2 px-4 py-3 border-b border-[var(--color-border)] font-semibold text-[var(--color-text)]">
          <AlertTriangle :size="16" class="text-[var(--color-danger)]" />
          Bug 趋势（最近 30 天）
        </div>
        <div class="p-4">
          <div class="h-[340px] relative">
            <Line v-if="bugTrendData" :data="bugTrendData" :options="chartOptions" />
            <EmptyArt v-else type="box" title="无数据" />
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
