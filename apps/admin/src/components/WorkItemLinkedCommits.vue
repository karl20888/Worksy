<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { GitCommitHorizontal, Loader2 } from 'lucide-vue-next'
import { listWorkItemCommits, type LinkedCommit } from '@/api/repos'

const props = defineProps<{ workItemId: number }>()

const route = useRoute()
const router = useRouter()
const loading = ref(false)
const commits = ref<LinkedCommit[]>([])

async function load() {
  if (!props.workItemId) return
  loading.value = true
  try {
    commits.value = await listWorkItemCommits(props.workItemId)
  } catch {
    commits.value = []
  } finally {
    loading.value = false
  }
}

function relTime(iso: string | null): string {
  if (!iso) return ''
  const t = new Date(iso).getTime()
  const diff = Date.now() - t
  const min = Math.floor(diff / 60000)
  if (min < 1) return '刚刚'
  if (min < 60) return `${min} 分钟前`
  const h = Math.floor(min / 60)
  if (h < 24) return `${h} 小时前`
  const d = Math.floor(h / 24)
  return `${d} 天前`
}

function openCommit(c: LinkedCommit) {
  const projectId = Number(route.params.id)
  router.push({
    name: 'project-repo-detail',
    params: { id: projectId, repoId: c.repo_id },
    query: { sha: c.commit_sha },
  })
}

watch(() => props.workItemId, load, { immediate: true })
</script>

<template>
  <section>
    <div class="flex items-center gap-3 mt-1">
      <div class="h-px flex-1 bg-[var(--color-border)]" />
      <span class="text-xs font-semibold text-[var(--color-text-muted)]">关联提交</span>
      <div class="h-px flex-1 bg-[var(--color-border)]" />
    </div>

    <div class="flex flex-col gap-2 mt-2">
      <div
        v-if="loading"
        class="flex items-center gap-1.5 text-xs text-[var(--color-text-muted)] px-1 py-2"
      >
        <Loader2 :size="12" class="animate-spin" />加载关联提交…
      </div>
      <div
        v-else-if="commits.length === 0"
        class="text-xs text-[var(--color-text-muted)] px-1 py-2"
      >
        暂无关联提交。在 commit message 写上本工作项 key 并 push，即可自动关联。
      </div>
      <button
        v-for="c in commits"
        :key="c.commit_sha"
        type="button"
        class="flex items-start gap-2 px-3 py-2 rounded-lg bg-[var(--color-surface-soft)] border border-[var(--color-border)] text-left hover:border-[var(--color-primary)] transition"
        @click="openCommit(c)"
      >
        <GitCommitHorizontal :size="16" class="mt-0.5 text-[var(--color-text-muted)] shrink-0" />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <code class="text-xs font-mono text-[var(--color-primary)]">{{ c.short_sha }}</code>
            <span class="text-xs text-[var(--color-text-muted)] truncate">{{ c.repo_slug }}</span>
          </div>
          <div class="text-sm truncate">{{ c.summary || '(无提交说明)' }}</div>
          <div class="text-xs text-[var(--color-text-muted)] mt-0.5">
            {{ c.author_name }} · {{ relTime(c.committed_at) }}
          </div>
        </div>
      </button>
    </div>
  </section>
</template>
