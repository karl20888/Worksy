<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { GitCompare } from 'lucide-vue-next'
import { DiffView, DiffModeEnum } from '@git-diff-view/vue'
import '@git-diff-view/vue/styles/diff-view.css'
import { UiButton, UiSelect, toast, type SelectOption } from '@/ui'
import { errMsg } from '@/api/client'
import {
  getRepo, listBranches, listTags, compareRefs,
  type RepoListItem, type CompareResult, type FileDiff,
} from '@/api/repos'
import RepoTabs from './RepoTabs.vue'

const route = useRoute()
const projectId = computed(() => Number(route.params.id))
const repoId = computed(() => Number(route.params.repoId))

const repo = ref<RepoListItem | null>(null)
const refOptions = ref<SelectOption[]>([])
const base = ref('')
const head = ref('')
const result = ref<CompareResult | null>(null)
const loading = ref(false)

async function init() {
  repo.value = await getRepo(repoId.value).catch(() => null)
  const [b, t] = await Promise.all([
    listBranches(repoId.value).catch(() => ({ default_branch: 'main', branches: [] })),
    listTags(repoId.value).catch(() => []),
  ])
  refOptions.value = [
    ...b.branches.map((x) => ({ label: `分支: ${x.name}`, value: x.name })),
    ...t.map((x) => ({ label: `标签: ${x.name}`, value: x.name })),
  ]
  base.value = b.default_branch
  head.value = b.branches.find((x) => !x.is_default)?.name ?? b.default_branch
}
onMounted(init)

async function runCompare() {
  if (!base.value || !head.value) return
  loading.value = true
  try {
    result.value = await compareRefs(repoId.value, base.value, head.value)
  } catch (e) {
    toast.error(errMsg(e, '对比失败'))
  } finally {
    loading.value = false
  }
}

function toDiffData(f: FileDiff) {
  const hunkStrs = f.hunks.map((h) => {
    const lines = h.lines.map((l) => `${l.origin}${l.content}`).join('\n')
    return `${h.header}\n${lines}`
  })
  return {
    oldFile: { fileName: f.old_path, content: '' },
    newFile: { fileName: f.new_path, content: '' },
    hunks: hunkStrs,
  }
}
</script>

<template>
  <div class="p-6 space-y-4">
    <RepoTabs
      :project-id="projectId"
      :repo-id="repoId"
      :repo-name="repo?.name"
      :repo-slug="repo?.slug"
      active="code"
    />

    <div class="flex items-center gap-2 flex-wrap">
      <GitCompare :size="16" class="text-[var(--color-text-muted)]" />
      <UiSelect v-model="base" :options="refOptions" class="min-w-[180px]" />
      <span class="text-[var(--color-text-muted)]">…</span>
      <UiSelect v-model="head" :options="refOptions" class="min-w-[180px]" />
      <UiButton variant="primary" size="sm" :loading="loading" @click="runCompare">对比</UiButton>
    </div>

    <div v-if="result">
      <div class="text-xs text-[var(--color-text-faint)] mb-2">
        {{ result.stats.files_changed }} 个文件变更
        <span class="text-[var(--color-success,#16a34a)]">+{{ result.stats.insertions }}</span>
        <span class="text-[var(--color-danger)]">-{{ result.stats.deletions }}</span>
        · 共同基点 <span class="font-mono">{{ result.merge_base_sha.slice(0, 8) }}</span>
      </div>
      <div v-if="!result.files.length" class="text-sm text-[var(--color-text-faint)] py-8 text-center">
        两点之间无差异
      </div>
      <div
        v-for="f in result.files"
        :key="f.new_path ?? f.old_path ?? ''"
        class="border border-[var(--color-border)] rounded-lg overflow-hidden mb-3"
      >
        <div class="px-3 py-1.5 bg-[var(--color-surface-soft)] text-xs font-mono flex items-center justify-between text-[var(--color-text)]">
          <span>{{ f.new_path ?? f.old_path }}</span>
          <span class="text-[var(--color-text-faint)]">{{ f.status }}</span>
        </div>
        <div v-if="f.is_binary" class="px-3 py-4 text-xs text-[var(--color-text-faint)]">二进制文件已变更</div>
        <div v-else-if="f.truncated" class="px-3 py-4 text-xs text-[var(--color-text-faint)]">diff 过大已截断</div>
        <DiffView
          v-else
          :data="toDiffData(f)"
          :diff-view-mode="DiffModeEnum.Unified"
          :diff-view-highlight="true"
        />
      </div>
    </div>
  </div>
</template>
