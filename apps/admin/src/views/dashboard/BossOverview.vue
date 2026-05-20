<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { fetchOverview, type OverviewResponse } from '@/api/dashboard'
import { STATUS_META } from '@/api/workItems'

const router = useRouter()
const data = ref<OverviewResponse | null>(null)
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    data.value = await fetchOverview()
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

function goProject(id: number) {
  router.push({ name: 'project-overview', params: { id: String(id) } })
}
</script>

<template>
  <div class="overview" v-loading="loading">
    <div v-if="data" class="totals">
      <el-card shadow="never" class="total-card">
        <div class="num">{{ data.totals.projects }}</div>
        <div class="text-muted">参与项目</div>
      </el-card>
      <el-card shadow="never" class="total-card">
        <div class="num">{{ data.totals.total_work_items }}</div>
        <div class="text-muted">工作项总数</div>
      </el-card>
      <el-card shadow="never" class="total-card">
        <div class="num primary">{{ data.totals.done }}</div>
        <div class="text-muted">已完成</div>
      </el-card>
      <el-card shadow="never" class="total-card">
        <div class="num danger">{{ data.totals.open_bugs }}</div>
        <div class="text-muted">未关闭 Bug</div>
      </el-card>
      <el-card shadow="never" class="total-card big">
        <div class="num primary">{{ data.totals.progress.toFixed(1) }}%</div>
        <div class="text-muted">整体进度</div>
        <el-progress
          :percentage="Math.round(data.totals.progress)"
          :stroke-width="10"
          style="margin-top: 6px"
        />
      </el-card>
    </div>

    <h3 class="section-title">项目卡片</h3>
    <el-empty v-if="data && data.projects.length === 0" description="还没有参与任何项目" />
    <div v-else class="grid">
      <el-card
        v-for="p in data?.projects ?? []"
        :key="p.id"
        shadow="hover"
        class="proj-card"
        @click="goProject(p.id)"
      >
        <div class="card-head">
          <el-tag class="key-tag">{{ p.key }}</el-tag>
          <span class="name">{{ p.name }}</span>
          <el-tag v-if="p.status === 'archived'" size="small" type="warning">已归档</el-tag>
        </div>
        <div class="iter-line text-muted">
          <template v-if="p.current_iteration">
            当前迭代：{{ p.current_iteration.name }} ({{ p.current_iteration.start_date }} →
            {{ p.current_iteration.end_date }})
          </template>
          <template v-else>暂无迭代</template>
        </div>
        <div class="bars">
          <div v-for="s in ['backlog','doing','reviewing','done'] as const" :key="s" class="bar-cell">
            <span class="bar-label" :style="{ color: STATUS_META[s].color }">
              {{ STATUS_META[s].label }}
            </span>
            <span class="bar-count">{{ p[s] }}</span>
          </div>
        </div>
        <div class="progress-line">
          <el-progress
            :percentage="Math.round(p.progress)"
            :stroke-width="8"
            :show-text="false"
          />
          <span class="pct">{{ p.progress.toFixed(1) }}%</span>
        </div>
        <div class="card-footer text-muted">
          <span>{{ p.member_count }} 人</span>
          <span v-if="p.bug_open > 0" class="bug-warn">
            {{ p.bug_open }} 个 Bug 未关
          </span>
        </div>
      </el-card>
    </div>
  </div>
</template>

<style scoped>
.overview {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.totals {
  display: grid;
  grid-template-columns: repeat(5, 1fr);
  gap: 12px;
}
.total-card .num {
  font-size: 26px;
  font-weight: 700;
  margin-bottom: 4px;
}
.total-card .num.primary {
  color: var(--worksy-primary);
}
.total-card .num.danger {
  color: #f56c6c;
}
.total-card.big {
  grid-column: span 1;
}
.section-title {
  margin: 8px 0 0;
  font-size: 16px;
}
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(320px, 1fr));
  gap: 12px;
}
.proj-card {
  cursor: pointer;
  transition: transform 0.15s;
}
.proj-card:hover {
  transform: translateY(-2px);
}
.card-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
}
.key-tag {
  font-weight: 700;
}
.name {
  font-weight: 600;
  font-size: 15px;
}
.iter-line {
  font-size: 12px;
  margin-bottom: 8px;
}
.bars {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 6px;
  margin-bottom: 8px;
}
.bar-cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  background: #fafbfc;
  border-radius: 4px;
  padding: 6px 0;
}
.bar-label {
  font-size: 11px;
  margin-bottom: 2px;
}
.bar-count {
  font-size: 16px;
  font-weight: 700;
}
.progress-line {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}
.progress-line .el-progress {
  flex: 1;
}
.pct {
  font-size: 12px;
  font-weight: 600;
  color: var(--worksy-primary);
}
.card-footer {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
}
.bug-warn {
  color: #f56c6c;
  font-weight: 600;
}
</style>
