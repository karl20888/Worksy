<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Loader2 } from 'lucide-vue-next'
import { UiTabs } from '@/ui'
import { listBranches, getRepo, type BranchItem, type RepoListItem } from '@/api/repos'
import BranchSwitcher from './BranchSwitcher.vue'
import RepoFileBrowser from './RepoFileBrowser.vue'
import CommitList from './CommitList.vue'

const route = useRoute()
const repoId = computed(() => Number(route.params.repoId))

const repo = ref<RepoListItem | null>(null)
const branches = ref<BranchItem[]>([])
const currentRef = ref('')
const loading = ref(false)
const subTab = ref('files')

const SUB_TABS = [
  { value: 'files', label: '代码' },
  { value: 'commits', label: '提交' },
]

async function init() {
  loading.value = true
  try {
    repo.value = await getRepo(repoId.value)
    const b = await listBranches(repoId.value)
    branches.value = b.branches
    currentRef.value = b.default_branch
  } finally {
    loading.value = false
  }
}
onMounted(init)
</script>
<template>
  <div class="p-6 space-y-4">
    <div v-if="loading && !repo" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <template v-else>
      <div class="flex items-center gap-3 flex-wrap">
        <h2 class="text-lg font-semibold text-[var(--color-text)]">{{ repo?.name }}</h2>
        <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ repo?.slug }}</span>
        <div class="flex-1" />
        <BranchSwitcher
          v-if="branches.length"
          v-model="currentRef"
          :branches="branches"
        />
      </div>

      <div class="flex items-end gap-0 border-b border-[var(--color-border)]">
        <UiTabs v-model="subTab" :items="SUB_TABS" class="border-b-0" />
        <RouterLink
          :to="{ name: 'project-repo-pulls', params: { id: route.params.id, repoId } }"
          class="relative px-4 py-2 text-sm font-medium cursor-pointer outline-none transition-colors -mb-px"
          :class="$route.name?.toString().startsWith('project-repo-pulls') || $route.name === 'project-pr-detail'
            ? 'text-[var(--color-primary)]'
            : 'text-[var(--color-text-muted)] hover:text-[var(--color-text)]'"
        >
          PR
          <span
            class="absolute left-2 right-2 -bottom-px h-0.5 rounded-t transition-colors"
            :class="$route.name?.toString().startsWith('project-repo-pulls') || $route.name === 'project-pr-detail'
              ? 'bg-[var(--color-primary)]'
              : 'bg-transparent'"
          />
        </RouterLink>
      </div>

      <div v-if="!branches.length" class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg">
        空仓库：还没有任何分支。push 第一个提交后再来浏览。
      </div>
      <template v-else>
        <RepoFileBrowser v-if="subTab === 'files'" :repo-id="repoId" :current-ref="currentRef" />
        <CommitList v-else :repo-id="repoId" :current-ref="currentRef" />
      </template>
    </template>
  </div>
</template>
