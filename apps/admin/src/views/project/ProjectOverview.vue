<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useProjectStore } from '@/stores/project'
import { listWorkItems, STATUS_META, TYPE_META, type WorkItem } from '@/api/workItems'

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
  <div v-loading="loading" class="overview">
    <el-row :gutter="16">
      <el-col :span="12">
        <el-card shadow="never">
          <template #header><b>整体进度</b></template>
          <div class="bigstat">
            <div class="num">{{ doneRate }}%</div>
            <div class="text-muted">已完成（{{ byStatus.done }} / {{ total }}）</div>
          </div>
          <el-progress :percentage="doneRate" :stroke-width="14" />
        </el-card>
      </el-col>
      <el-col :span="12">
        <el-card shadow="never">
          <template #header><b>状态分布</b></template>
          <div class="row">
            <div v-for="(meta, key) in STATUS_META" :key="key" class="cell">
              <el-tag :color="meta.bg" effect="plain" :style="{ color: meta.color, border: 'none' }">
                {{ meta.label }}
              </el-tag>
              <div class="cnt">{{ byStatus[key] }}</div>
            </div>
          </div>
        </el-card>
      </el-col>
    </el-row>
    <el-row :gutter="16" class="row2">
      <el-col :span="12">
        <el-card shadow="never">
          <template #header><b>工作项类型</b></template>
          <div class="row">
            <div v-for="(meta, key) in TYPE_META" :key="key" class="cell">
              <el-tag :style="{ background: meta.color + '22', color: meta.color, border: 'none' }">
                {{ meta.label }}
              </el-tag>
              <div class="cnt">{{ byType[key] }}</div>
            </div>
          </div>
        </el-card>
      </el-col>
      <el-col :span="12">
        <el-card shadow="never">
          <template #header><b>团队成员</b></template>
          <div class="members">
            <div v-for="m in store.members" :key="m.user_id" class="member">
              <el-avatar :size="32">{{ m.display_name.slice(0, 1) }}</el-avatar>
              <div>
                <div class="m-name">{{ m.display_name }}</div>
                <div class="text-muted m-role">{{ m.role }}</div>
              </div>
            </div>
          </div>
        </el-card>
      </el-col>
    </el-row>
  </div>
</template>

<style scoped>
.overview {
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.row2 {
  margin-top: 0;
}
.bigstat {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin-bottom: 10px;
}
.bigstat .num {
  font-size: 30px;
  font-weight: 700;
  color: var(--worksy-primary);
}
.row {
  display: flex;
  gap: 16px;
}
.cell {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  flex: 1;
}
.cnt {
  font-size: 22px;
  font-weight: 700;
}
.members {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
}
.member {
  display: flex;
  align-items: center;
  gap: 8px;
}
.m-name {
  font-weight: 500;
}
.m-role {
  font-size: 12px;
}
</style>
