<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { Bar } from 'vue-chartjs'
import {
  BarElement,
  CategoryScale,
  Chart as ChartJS,
  Legend,
  LinearScale,
  LineElement,
  PointElement,
  Title,
  Tooltip,
} from 'chart.js'
import { toast } from '@/ui'
import { Activity, Loader2 } from 'lucide-vue-next'
import { fetchVelocity, type VelocityResponse } from '@/api/dashboard'
import { listProjects, type Project } from '@/api/projects'
import { useProjectStore } from '@/stores/project'
import EmptyArt from '@/components/EmptyArt.vue'
import { UiSelect, type SelectOption } from '@/ui'

ChartJS.register(
  CategoryScale,
  LinearScale,
  BarElement,
  LineElement,
  PointElement,
  Title,
  Tooltip,
  Legend,
)

const store = useProjectStore()
const loading = ref(false)
const projects = ref<Project[]>([])
const selectedProjectId = ref<number | null>(null)
const velocity = ref<VelocityResponse | null>(null)

async function loadProjects() {
  projects.value = await listProjects()
  if (store.current) {
    selectedProjectId.value = store.current.id
  } else if (projects.value.length > 0) {
    selectedProjectId.value = projects.value[0].id
  }
}

async function refresh() {
  if (!selectedProjectId.value) return
  loading.value = true
  try {
    velocity.value = await fetchVelocity(selectedProjectId.value, 6)
  } catch (e) {
    console.error(e)
    toast.error('加载速度趋势失败')
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await loadProjects()
  await refresh()
})
watch(selectedProjectId, refresh)

const projectOptions = computed<SelectOption[]>(() =>
  projects.value.map((p) => ({ value: p.id, label: `${p.key} - ${p.name}` })),
)

const chartData = computed(() => {
  if (!velocity.value || velocity.value.points.length === 0) return null
  return {
    labels: velocity.value.points.map((p) => p.name),
    datasets: [
      {
        label: '承诺点数',
        data: velocity.value.points.map((p) => p.committed_points),
        backgroundColor: 'rgba(156, 163, 175, 0.55)',
        borderColor: '#9ca3af',
        borderWidth: 1,
      },
      {
        label: '完成点数',
        data: velocity.value.points.map((p) => p.completed_points),
        backgroundColor: 'rgba(34, 197, 94, 0.75)',
        borderColor: '#16a34a',
        borderWidth: 1,
      },
    ],
  }
})

const chartOptions = {
  responsive: true,
  maintainAspectRatio: false,
  plugins: { legend: { position: 'bottom' as const } },
  scales: {
    y: { beginAtZero: true, ticks: { precision: 0 } },
  },
}

const avg = computed(() => Math.round(velocity.value?.average_velocity ?? 0))
const lastCompletion = computed(() => {
  const pts = velocity.value?.points
  if (!pts || pts.length === 0) return null
  const last = pts[pts.length - 1]
  if (last.committed_points === 0) return null
  return Math.round((last.completed_points * 100) / last.committed_points)
})
</script>

<template>
  <div class="flex flex-col gap-3">
    <div class="flex gap-3 items-center">
      <div class="w-[260px]">
        <UiSelect v-model="selectedProjectId" :options="projectOptions" placeholder="选择项目" />
      </div>
      <span
        v-if="loading"
        class="inline-flex items-center gap-1.5 text-xs text-[var(--color-text-muted)]"
      >
        <Loader2 :size="12" class="animate-spin" />加载中…
      </span>
    </div>

    <!-- 概要指标 -->
    <div v-if="velocity && velocity.points.length > 0" class="grid grid-cols-3 gap-3">
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-4 py-3">
        <div class="text-[12px] text-[var(--color-text-muted)]">最近 3 次平均速度</div>
        <div class="text-2xl font-bold text-[var(--color-primary)] mt-1">{{ avg }} <span class="text-xs text-[var(--color-text-muted)] font-normal">pt/Sprint</span></div>
      </div>
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-4 py-3">
        <div class="text-[12px] text-[var(--color-text-muted)]">已统计 Sprint 数</div>
        <div class="text-2xl font-bold text-[var(--color-text)] mt-1">{{ velocity.points.length }}</div>
      </div>
      <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] px-4 py-3">
        <div class="text-[12px] text-[var(--color-text-muted)]">上次承诺完成率</div>
        <div class="text-2xl font-bold text-[var(--color-success)] mt-1">
          <template v-if="lastCompletion != null">{{ lastCompletion }}%</template>
          <template v-else>—</template>
        </div>
      </div>
    </div>

    <!-- 柱状图 -->
    <div class="rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] overflow-hidden">
      <div class="flex items-center gap-2 px-4 py-3 border-b border-[var(--color-border)] font-semibold text-[var(--color-text)]">
        <Activity :size="16" class="text-[var(--color-primary)]" />
        速度（Velocity）趋势
        <span class="text-[var(--color-text-muted)] text-xs font-normal">最近 6 个已关闭迭代</span>
      </div>
      <div class="p-4">
        <div class="h-[360px] relative">
          <Bar v-if="chartData" :data="chartData" :options="chartOptions" />
          <EmptyArt v-else type="box" title="还没有已关闭的迭代，跑一个 Sprint 试试？" />
        </div>
      </div>
    </div>
  </div>
</template>
