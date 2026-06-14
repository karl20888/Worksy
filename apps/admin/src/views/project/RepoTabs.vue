<script setup lang="ts">
// 仓库外壳：仓库名/slug + 「代码·提交·PR」标签条，供 RepoDetail / PrList / PrDetail 共用，
// 让 PR 页不脱离仓库上下文。右侧 actions 插槽放各页自己的操作按钮。
import { computed } from 'vue'

const props = defineProps<{
  projectId: number
  repoId: number
  repoName?: string
  repoSlug?: string
  active: 'code' | 'commits' | 'pulls' | 'releases' | 'search'
}>()

interface Tab {
  key: 'code' | 'commits' | 'pulls' | 'releases' | 'search'
  label: string
  to: Record<string, unknown>
}
const tabs = computed<Tab[]>(() => [
  {
    key: 'code',
    label: '代码',
    to: { name: 'project-repo-detail', params: { id: props.projectId, repoId: props.repoId } },
  },
  {
    key: 'commits',
    label: '提交',
    to: {
      name: 'project-repo-detail',
      params: { id: props.projectId, repoId: props.repoId },
      query: { tab: 'commits' },
    },
  },
  {
    key: 'pulls',
    label: 'PR',
    to: { name: 'project-repo-pulls', params: { id: props.projectId, repoId: props.repoId } },
  },
  {
    key: 'releases',
    label: '发布',
    to: { name: 'project-repo-releases', params: { id: props.projectId, repoId: props.repoId } },
  },
  {
    key: 'search',
    label: '搜索',
    to: { name: 'project-repo-search', params: { id: props.projectId, repoId: props.repoId } },
  },
])
</script>

<template>
  <div class="space-y-3">
    <div class="flex items-center gap-3 flex-wrap">
      <RouterLink
        v-if="repoName"
        :to="{ name: 'project-repo-detail', params: { id: projectId, repoId } }"
        class="text-lg font-semibold text-[var(--color-text)] hover:text-[var(--color-primary)] transition-colors"
      >
        {{ repoName }}
      </RouterLink>
      <span v-else class="text-lg font-semibold text-[var(--color-text-faint)]">仓库</span>
      <span v-if="repoSlug" class="font-mono text-xs text-[var(--color-text-muted)]">{{ repoSlug }}</span>
      <div class="flex-1" />
      <slot name="actions" />
    </div>

    <div class="flex items-end gap-0 border-b border-[var(--color-border)]">
      <RouterLink
        v-for="t in tabs"
        :key="t.key"
        :to="t.to"
        class="relative px-4 py-2 text-sm font-medium cursor-pointer outline-none transition-colors -mb-px"
        :class="active === t.key
          ? 'text-[var(--color-primary)]'
          : 'text-[var(--color-text-muted)] hover:text-[var(--color-text)]'"
      >
        {{ t.label }}
        <span
          class="absolute left-2 right-2 -bottom-px h-0.5 rounded-t transition-colors"
          :class="active === t.key ? 'bg-[var(--color-primary)]' : 'bg-transparent'"
        />
      </RouterLink>
    </div>
  </div>
</template>
