<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { GGanttChart, GGanttRow } from '@infectoone/vue-ganttastic'
import { ElMessage } from 'element-plus'
import {
  fetchGantt,
  type GanttBar,
  type GanttResponse,
  type GanttScope,
} from '@/api/dashboard'
import { useAuthStore } from '@/stores/auth'
import { PRIORITY_META, STATUS_META, TYPE_META } from '@/api/workItems'

const auth = useAuthStore()

const scope = ref<GanttScope>('org')
const loading = ref(false)
const data = ref<GanttResponse | null>(null)

// vue-ganttastic 需要 string 时间
const chartStart = computed(() => `${data.value?.min_date ?? '2026-05-01'} 00:00`)
const chartEnd = computed(() => `${data.value?.max_date ?? '2026-06-01'} 23:59`)

interface VgBar {
  beginDate: string
  endDate: string
  ganttBarConfig: {
    id: string
    label: string
    style: Record<string, string>
    immobile: boolean
  }
  __raw: GanttBar
}

interface VgRow {
  label: string
  bars: VgBar[]
}

const rows = computed<VgRow[]>(() => {
  if (!data.value) return []
  return data.value.rows.map((r) => ({
    label: r.label,
    bars: r.bars.map((b) => barToVg(b)),
  }))
})

function barToVg(b: GanttBar): VgBar {
  const typeMeta = TYPE_META[b.type as keyof typeof TYPE_META]
  const statusMeta = STATUS_META[b.status as keyof typeof STATUS_META]
  const color = typeMeta?.color ?? '#409eff'
  const opaque = b.status === 'done' ? 0.5 : 1
  return {
    beginDate: `${b.start} 09:00`,
    endDate: `${b.end} 18:00`,
    ganttBarConfig: {
      id: `wi-${b.id}`,
      label: `${b.key} ${b.title}`,
      style: {
        background: color,
        opacity: String(opaque),
        color: '#fff',
        borderRadius: '6px',
        border: b.status === 'reviewing' ? '2px dashed #fff' : 'none',
      },
      immobile: true,
    },
    __raw: b,
  }
}

async function refresh() {
  loading.value = true
  try {
    const params: { scope: GanttScope; id?: number } = { scope: scope.value }
    if (scope.value === 'user') params.id = auth.user?.id
    data.value = await fetchGantt(params)
  } catch (e) {
    console.error(e)
    ElMessage.error('加载甘特数据失败')
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
watch(scope, refresh)

function onClickBar(bar: VgBar) {
  ElMessage.info(
    `${bar.__raw.key} · ${bar.__raw.title} · ${STATUS_META[bar.__raw.status as keyof typeof STATUS_META]?.label ?? bar.__raw.status} · ${PRIORITY_META[bar.__raw.priority as keyof typeof PRIORITY_META]?.label ?? bar.__raw.priority}`,
  )
}

function onBarClickEvent(payload: unknown) {
  const p = payload as { bar?: VgBar } | undefined
  if (p?.bar) onClickBar(p.bar)
}
</script>

<template>
  <div class="boss-gantt" v-loading="loading">
    <div class="toolbar">
      <el-radio-group v-model="scope" size="default">
        <el-radio-button :value="'org' as GanttScope" :disabled="!auth.isSuperAdmin">
          全公司
        </el-radio-button>
        <el-radio-button :value="'user' as GanttScope">我经办的</el-radio-button>
      </el-radio-group>
      <div class="legend">
        <span class="lg-item"><span class="dot" style="background: #67c23a"></span>需求</span>
        <span class="lg-item"><span class="dot" style="background: #409eff"></span>任务</span>
        <span class="lg-item"><span class="dot" style="background: #f56c6c"></span>Bug</span>
        <span class="text-muted">透明=已完成</span>
      </div>
    </div>

    <el-empty
      v-if="data && data.rows.length === 0"
      description="没有可绘制的甘特数据（仅显示设置了起止日期的工作项）"
    />
    <div v-else class="chart-wrap">
      <GGanttChart
        :chart-start="chartStart"
        :chart-end="chartEnd"
        precision="day"
        bar-start="beginDate"
        bar-end="endDate"
        :row-height="44"
        @click-bar="onBarClickEvent"
      >
        <GGanttRow
          v-for="r in rows"
          :key="r.label"
          :label="r.label"
          :bars="r.bars"
        />
      </GGanttChart>
    </div>
  </div>
</template>

<style scoped>
.boss-gantt {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}
.legend {
  display: flex;
  align-items: center;
  gap: 12px;
  font-size: 13px;
}
.lg-item {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  display: inline-block;
}
.chart-wrap {
  background: var(--worksy-surface);
  border: 1px solid var(--worksy-border);
  border-radius: 8px;
  padding: 12px;
}
</style>
