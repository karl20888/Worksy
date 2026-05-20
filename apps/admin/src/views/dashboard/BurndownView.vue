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
import { ElMessage } from 'element-plus'
import {
  fetchBugTrend,
  fetchBurndown,
  type BugTrendResponse,
  type BurndownResponse,
} from '@/api/dashboard'
import { useProjectStore } from '@/stores/project'
import { listProjects, type Project } from '@/api/projects'
import { listIterations, type Iteration } from '@/api/iterations'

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
      tasks.push(fetchBurndown(selectedIterationId.value).then((d) => (burndown.value = d)))
    } else {
      burndown.value = null
    }
    await Promise.all(tasks)
  } catch (e) {
    console.error(e)
    ElMessage.error('加载图表失败')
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

const burndownData = computed(() => {
  if (!burndown.value) return null
  return {
    labels: burndown.value.points.map((p) => p.date),
    datasets: [
      {
        label: '剩余',
        data: burndown.value.points.map((p) => p.remaining),
        borderColor: '#409eff',
        backgroundColor: 'rgba(64,158,255,0.15)',
        fill: true,
        tension: 0.2,
      },
      {
        label: '理想',
        data: burndown.value.points.map((p) => p.ideal),
        borderColor: '#909399',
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
        borderColor: '#f56c6c',
        backgroundColor: 'rgba(245,108,108,0.2)',
        fill: true,
        tension: 0.2,
      },
      {
        label: '解决 Bug',
        data: bugTrend.value.points.map((p) => p.resolved),
        borderColor: '#67c23a',
        backgroundColor: 'rgba(103,194,58,0.2)',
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
</script>

<template>
  <div class="burndown" v-loading="loading">
    <div class="toolbar">
      <el-select v-model="selectedProjectId" placeholder="选择项目" style="width: 220px">
        <el-option
          v-for="p in projects"
          :key="p.id"
          :label="`${p.key} - ${p.name}`"
          :value="p.id"
        />
      </el-select>
      <el-select
        v-model="selectedIterationId"
        placeholder="选择迭代"
        style="width: 220px"
        clearable
      >
        <el-option
          v-for="it in iterations"
          :key="it.id"
          :label="`${it.name} (${it.status})`"
          :value="it.id"
        />
      </el-select>
    </div>

    <el-row :gutter="16">
      <el-col :span="14">
        <el-card shadow="never">
          <template #header>
            <div class="card-title">
              <el-icon><DataLine /></el-icon>
              迭代燃尽
              <span v-if="burndown" class="text-muted">
                ({{ burndown.start_date }} → {{ burndown.end_date }} · 共 {{ burndown.total }} 项)
              </span>
            </div>
          </template>
          <div class="chart-wrap">
            <Line v-if="burndownData" :data="burndownData" :options="chartOptions" />
            <el-empty v-else description="选择一个迭代查看燃尽图" />
          </div>
        </el-card>
      </el-col>
      <el-col :span="10">
        <el-card shadow="never">
          <template #header>
            <div class="card-title">
              <el-icon><WarnTriangleFilled /></el-icon>
              Bug 趋势（最近 30 天）
            </div>
          </template>
          <div class="chart-wrap">
            <Line v-if="bugTrendData" :data="bugTrendData" :options="chartOptions" />
            <el-empty v-else description="无数据" />
          </div>
        </el-card>
      </el-col>
    </el-row>
  </div>
</template>

<style scoped>
.burndown {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.toolbar {
  display: flex;
  gap: 12px;
  align-items: center;
}
.card-title {
  display: flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
}
.chart-wrap {
  height: 340px;
  position: relative;
}
</style>
