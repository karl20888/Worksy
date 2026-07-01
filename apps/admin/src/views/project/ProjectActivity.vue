<script setup lang="ts">
import { useProjectStore } from '@/stores/project'
import AuditTimeline from '@/components/AuditTimeline.vue'

const store = useProjectStore()
</script>

<template>
  <div class="h-full flex flex-col gap-1">
    <div class="shrink-0">
      <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">📜 项目动态</h3>
      <p class="m-0 mb-3.5 text-[13px] text-[var(--color-text-muted)]">
        本项目里发生的关键动作按时间线排列。
      </p>
    </div>
    <div class="flex-1 min-h-0 overflow-auto">
      <AuditTimeline v-if="store.current" :project-id="store.current.id" />
    </div>
  </div>
</template>
