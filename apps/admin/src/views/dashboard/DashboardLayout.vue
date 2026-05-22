<script setup lang="ts">
import { computed } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { UiTabs } from '@/ui'

const route = useRoute()
const router = useRouter()

const activeTab = computed(() => (route.name as string) ?? 'dashboard-overview')

const TAB_ITEMS = [
  { value: 'dashboard-overview', label: '概览' },
  { value: 'dashboard-gantt',    label: '甘特图' },
  { value: 'dashboard-burndown', label: '燃尽与趋势' },
  { value: 'dashboard-velocity', label: '速度趋势' },
  { value: 'dashboard-audit',    label: '操作日志' },
  { value: 'dashboard-mail',     label: '邮件队列' },
]

function onTabChange(name: string) {
  router.push({ name })
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <div>
      <h2 class="m-0 text-[22px] font-bold text-[var(--color-text)]">老板驾驶舱</h2>
      <div class="text-[13px] text-[var(--color-text-muted)] mt-1">
        把进度看在眼里，把风险攥在手里
      </div>
    </div>
    <UiTabs :model-value="activeTab" :items="TAB_ITEMS" @update:model-value="onTabChange" />
    <div class="min-h-[360px]">
      <router-view />
    </div>
  </div>
</template>
