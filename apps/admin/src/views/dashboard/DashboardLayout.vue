<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'

const route = useRoute()
const router = useRouter()

const activeTab = computed(() => (route.name as string) ?? 'dashboard-overview')

function onTabChange(name: string) {
  router.push({ name })
}
</script>

<template>
  <div class="dashboard-layout">
    <div class="head">
      <h2>老板驾驶舱</h2>
      <div class="text-muted">把进度看在眼里，把风险攥在手里</div>
    </div>
    <el-tabs :model-value="activeTab" class="tabs" @tab-change="(n: string | number) => onTabChange(String(n))">
      <el-tab-pane label="概览" name="dashboard-overview" />
      <el-tab-pane label="甘特图" name="dashboard-gantt" />
      <el-tab-pane label="燃尽与趋势" name="dashboard-burndown" />
    </el-tabs>
    <div class="content">
      <router-view />
    </div>
  </div>
</template>

<style scoped>
.dashboard-layout {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.head h2 {
  margin: 0;
}
.tabs {
  margin: -8px 0 0;
}
.content {
  min-height: 360px;
}
</style>
