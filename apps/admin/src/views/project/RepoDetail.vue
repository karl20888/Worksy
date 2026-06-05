<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
const route = useRoute()
const repoId = computed(() => Number(route.params.repoId))
</script>
<template>
  <div class="p-6 text-[var(--color-text-muted)]">仓库详情 #{{ repoId }}（建设中）</div>
</template>
