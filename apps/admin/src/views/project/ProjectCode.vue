<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { RefreshCw, GitBranch, Loader2, FolderGit2 } from 'lucide-vue-next'
import { UiButton } from '@/ui'
import { listRepos, type RepoListItem } from '@/api/repos'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const list = ref<RepoListItem[]>([])
const loading = ref(false)

async function refresh() {
  loading.value = true
  try {
    list.value = await listRepos(projectId.value)
  } finally {
    loading.value = false
  }
}
onMounted(refresh)

function openRepo(r: RepoListItem) {
  router.push({ name: 'project-repo-detail', params: { id: projectId.value, repoId: r.id } })
}
</script>

<template>
  <div class="p-6 space-y-4">
    <div class="flex items-center gap-2">
      <h2 class="text-lg font-semibold text-[var(--color-text)]">代码仓库</h2>
      <div class="flex-1" />
      <UiButton variant="secondary" size="sm" :loading="loading" @click="refresh">
        <RefreshCw :size="14" /> 刷新
      </UiButton>
    </div>

    <div v-if="loading && list.length === 0" class="p-12 text-center text-[var(--color-text-faint)]">
      <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
    </div>
    <div
      v-else-if="list.length === 0"
      class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg bg-[var(--color-surface-soft)]"
    >
      暂无仓库。用 git 客户端对 Worksy clone/push 后会出现在这里。
    </div>
    <div v-else class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-4">
      <div
        v-for="r in list"
        :key="r.id"
        class="group bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)] p-4 cursor-pointer transition-all duration-200 hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-lg)]"
        @click="openRepo(r)"
      >
        <div class="flex items-center gap-2">
          <FolderGit2 :size="18" class="text-[var(--color-primary)]" />
          <span class="font-semibold text-[var(--color-text)] truncate">{{ r.name }}</span>
        </div>
        <div class="font-mono text-xs text-[var(--color-text-muted)] mt-1">{{ r.slug }}</div>
        <div v-if="r.description" class="text-sm text-[var(--color-text-muted)] mt-2 line-clamp-2">
          {{ r.description }}
        </div>
        <div class="flex items-center gap-1 text-xs text-[var(--color-text-faint)] mt-3">
          <GitBranch :size="12" /> {{ r.default_branch }}
        </div>
      </div>
    </div>
  </div>
</template>
