<script setup lang="ts">
import { useAuthStore } from '@/stores/auth'
import AuditTimeline from '@/components/AuditTimeline.vue'
import EmptyArt from '@/components/EmptyArt.vue'

const auth = useAuthStore()
</script>

<template>
  <div class="flex flex-col gap-1">
    <h3 class="m-0 text-lg font-bold text-[var(--color-text)]">📜 全公司操作日志</h3>
    <p class="m-0 mb-3.5 text-[13px] text-[var(--color-text-muted)]">
      所有项目、所有人的关键写操作都汇集在此（仅系统管理员可见）。
    </p>
    <EmptyArt
      v-if="!auth.isSuperAdmin"
      type="box"
      title="此页面仅系统管理员可访问"
    />
    <AuditTimeline v-else />
  </div>
</template>
