<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { ChevronRight, ChevronDown } from 'lucide-vue-next'
import type { TestCase } from '@/api/testCases'
import type { WorkItem } from '@/api/workItems'
import { REVIEW_STATUS_META } from '@/api/workItems'

const props = defineProps<{
  story: WorkItem
  cases: TestCase[]
  collapsed: boolean
}>()
const emit = defineEmits<{
  (e: 'toggle', storyId: number): void
}>()

const router = useRouter()

function toggle() {
  emit('toggle', props.story.id)
}

function goToStory() {
  router.push({ name: 'work-item-page', params: { id: props.story.id } })
}

function goToCase(tcId: number) {
  router.push({
    name: 'project-test-case-detail',
    params: { id: String(props.story.project_id), tcId: String(tcId) },
  })
}

const reviewSummary = computed(() => {
  const stats = { pending: 0, approved: 0, none: 0 }
  for (const tc of props.cases) {
    if (tc.review_status === 'pending') stats.pending++
    else if (tc.review_status === 'approved') stats.approved++
    else stats.none++
  }
  return stats
})
</script>

<template>
  <div class="border-b border-[var(--color-border)]">
    <!-- Story 节点 -->
    <div
      class="flex items-center gap-2 px-3 py-2 hover:bg-[var(--color-surface-hover)] cursor-pointer select-none"
      @click="toggle"
    >
      <component :is="collapsed ? ChevronRight : ChevronDown" :size="14" class="shrink-0 text-[var(--color-text-muted)]" />

      <span
        class="font-mono text-xs px-2 py-0.5 rounded bg-[var(--color-primary-soft)] text-[var(--color-primary)] hover:underline"
        @click.stop="goToStory"
      >
        {{ story.key }}
      </span>

      <span class="font-medium text-sm flex-1 truncate">{{ story.title }}</span>

      <span class="text-xs text-[var(--color-text-muted)]">
        {{ cases.length }} 用例
      </span>

      <span
        v-if="reviewSummary.pending > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-amber-200 text-amber-800"
      >🟡 {{ reviewSummary.pending }}</span>
      <span
        v-if="reviewSummary.approved > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-emerald-200 text-emerald-800"
      >🟢 {{ reviewSummary.approved }}</span>
      <span
        v-if="reviewSummary.none > 0"
        class="text-xs px-1.5 py-0.5 rounded bg-zinc-200 text-zinc-700"
      >⚪ {{ reviewSummary.none }}</span>
    </div>

    <!-- 用例子节点 -->
    <div v-if="!collapsed && cases.length > 0" class="pl-9 pr-3 pb-2">
      <div
        v-for="tc in cases"
        :key="tc.id"
        class="flex items-center gap-2 py-1.5 hover:bg-[var(--color-surface-hover)] rounded px-2 cursor-pointer"
        @click="goToCase(tc.id)"
      >
        <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ tc.key }}</span>
        <span class="text-sm flex-1 truncate">{{ tc.title }}</span>
        <span class="text-xs text-[var(--color-text-muted)]">{{ tc.priority }}</span>
        <span v-if="tc.module" class="text-xs px-1.5 py-0.5 rounded bg-zinc-100 text-zinc-600">{{ tc.module }}</span>
        <span v-if="tc.review_status" class="text-xs px-2 py-0.5 rounded"
          :class="REVIEW_STATUS_META[tc.review_status].color">
          {{ REVIEW_STATUS_META[tc.review_status].label }}
        </span>
        <span v-else class="text-xs text-[var(--color-text-faint)]">未提交</span>
      </div>
    </div>

    <div v-else-if="!collapsed && cases.length === 0" class="pl-9 pr-3 pb-2 text-xs text-[var(--color-text-faint)] py-1.5">
      （无用例）
    </div>
  </div>
</template>
