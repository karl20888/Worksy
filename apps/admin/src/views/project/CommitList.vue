<script setup lang="ts">
import { ref, watch } from 'vue'
import { GitCommit, Loader2 } from 'lucide-vue-next'
import { UiButton, UiAvatar } from '@/ui'
import { listCommits, type CommitItem } from '@/api/repos'
import CommitDetail from './CommitDetail.vue'

const props = defineProps<{ repoId: number; currentRef: string }>()

const commits = ref<CommitItem[]>([])
const page = ref(1)
const hasMore = ref(false)
const loading = ref(false)
const selectedSha = ref<string | null>(null)

async function load(reset = false) {
  // ref 未就绪（如从 PR 页跳「提交」时 RepoDetail 还在异步取 default_branch）：跳过空请求，待 ref 到位再触发
  if (!props.currentRef) {
    commits.value = []
    hasMore.value = false
    return
  }
  loading.value = true
  try {
    if (reset) {
      page.value = 1
      commits.value = []
      selectedSha.value = null
    }
    const resp = await listCommits(props.repoId, { ref: props.currentRef, page: page.value })
    commits.value = reset ? resp.commits : [...commits.value, ...resp.commits]
    hasMore.value = resp.has_more
  } finally {
    loading.value = false
  }
}

function loadMore() {
  page.value += 1
  load(false)
}

watch(() => [props.repoId, props.currentRef], () => load(true), { immediate: true })
</script>
<template>
  <div class="space-y-3">
    <CommitDetail
      v-if="selectedSha"
      :repo-id="repoId"
      :sha="selectedSha"
      @back="selectedSha = null"
    />
    <template v-else>
      <div v-if="loading && commits.length === 0" class="p-8 text-center text-[var(--color-text-faint)]">
        <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
      </div>
      <div v-else-if="commits.length === 0" class="p-8 text-center text-[var(--color-text-faint)]">暂无提交</div>
      <div v-else class="border border-[var(--color-border)] rounded-lg overflow-hidden">
        <button
          v-for="c in commits"
          :key="c.sha"
          type="button"
          class="w-full flex items-start gap-3 px-3 py-2.5 border-b last:border-0 border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] text-left"
          @click="selectedSha = c.sha"
        >
          <GitCommit :size="14" class="text-[var(--color-text-muted)] mt-1 shrink-0" />
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <div class="text-sm text-[var(--color-text)] truncate flex-1">{{ c.summary }}</div>
              <span v-if="c.stats" class="shrink-0 text-xs font-mono">
                <span class="text-emerald-600">+{{ c.stats.insertions }}</span>
                <span class="text-rose-600 ml-1">-{{ c.stats.deletions }}</span>
                <span class="text-[var(--color-text-faint)] ml-1">· {{ c.stats.files_changed }} 文件</span>
              </span>
            </div>
            <div class="text-xs text-[var(--color-text-faint)] mt-0.5">
              <span class="font-mono">{{ c.short_sha }}</span>
              · <UiAvatar :name="c.author_user?.display_name ?? c.author_name" :src="c.author_user?.avatar_url ?? null" :size="14" class="inline-block align-middle" />
              {{ c.author_user?.display_name ?? c.author_name }}
              · {{ new Date(c.committed_at).toLocaleString('zh-CN') }}
            </div>
          </div>
        </button>
      </div>
      <div v-if="hasMore" class="text-center">
        <UiButton variant="secondary" size="sm" :loading="loading" @click="loadMore">加载更多</UiButton>
      </div>
    </template>
  </div>
</template>
