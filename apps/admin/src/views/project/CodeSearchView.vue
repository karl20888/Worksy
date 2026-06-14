<script setup lang="ts">
// 单仓代码搜索（git grep）：搜索词 + ref，结果按文件分组、命中行带行号高亮。
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Search as SearchIcon } from 'lucide-vue-next'
import { UiButton, UiInput, UiSelect, toast, type SelectOption } from '@/ui'
import { errMsg } from '@/api/client'
import {
  getRepo, listBranches, listTags, codeSearch,
  type RepoListItem, type CodeGrepResult,
} from '@/api/repos'
import RepoTabs from './RepoTabs.vue'

const route = useRoute()
const projectId = computed(() => Number(route.params.id))
const repoId = computed(() => Number(route.params.repoId))

const repo = ref<RepoListItem | null>(null)
const refOptions = ref<SelectOption[]>([])
const q = ref('')
const searchRef = ref('')
const result = ref<CodeGrepResult | null>(null)
const loading = ref(false)
const searched = ref(false)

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
  // 优先用 URL 带来的 ref（从仓库页「搜索代码」跳来），否则默认分支
  const fromQuery = typeof route.query.ref === 'string' ? route.query.ref : ''
  searchRef.value = fromQuery || b.default_branch
}
onMounted(init)

async function runSearch() {
  const query = q.value.trim()
  if (!query) {
    toast.warning('请输入搜索词')
    return
  }
  loading.value = true
  try {
    result.value = await codeSearch(repoId.value, query, searchRef.value || undefined)
    searched.value = true
  } catch (e) {
    toast.error(errMsg(e, '搜索失败'))
  } finally {
    loading.value = false
  }
}

// 把命中行按搜索词大小写不敏感切片，便于模板高亮
function segments(text: string): { t: string; hit: boolean }[] {
  const needle = result.value?.query ?? ''
  if (!needle) return [{ t: text, hit: false }]
  const out: { t: string; hit: boolean }[] = []
  const lower = text.toLowerCase()
  const n = needle.toLowerCase()
  let i = 0
  while (i < text.length) {
    const idx = lower.indexOf(n, i)
    if (idx === -1) {
      out.push({ t: text.slice(i), hit: false })
      break
    }
    if (idx > i) out.push({ t: text.slice(i, idx), hit: false })
    out.push({ t: text.slice(idx, idx + n.length), hit: true })
    i = idx + n.length
  }
  return out
}
</script>

<template>
  <div class="space-y-4">
    <RepoTabs
      :project-id="projectId"
      :repo-id="repoId"
      :repo-name="repo?.name"
      :repo-slug="repo?.slug"
      active="search"
    />

    <form class="flex items-center gap-2 flex-wrap" @submit.prevent="runSearch">
      <UiInput
        v-model="q"
        placeholder="搜索代码内容（固定字符串，忽略大小写）"
        class="flex-1 min-w-[220px]"
      />
      <UiSelect
        v-model="searchRef"
        :options="refOptions"
        class="min-w-[160px]"
      />
      <UiButton type="submit" variant="primary" size="sm" :loading="loading">
        <SearchIcon :size="14" /> 搜索
      </UiButton>
    </form>

    <div v-if="result" class="text-xs text-[var(--color-text-faint)]">
      在 <span class="font-mono text-[var(--color-text-muted)]">{{ result.ref }}</span> 命中
      {{ result.total_lines }} 行
      <span v-if="result.truncated">（已达上限，结果已截断）</span>
    </div>

    <div
      v-if="searched && result && result.files.length === 0"
      class="text-sm text-[var(--color-text-faint)] py-12 text-center"
    >
      没有匹配的代码。换个关键词或 ref 试试～
    </div>

    <div
      v-for="f in result?.files ?? []"
      :key="f.path"
      class="border border-[var(--color-border)] rounded-lg overflow-hidden"
    >
      <div class="px-3 py-1.5 bg-[var(--color-surface-soft)] text-xs font-mono text-[var(--color-text)] flex items-center justify-between">
        <span class="truncate">{{ f.path }}</span>
        <span class="text-[var(--color-text-faint)] shrink-0 ml-2">{{ f.lines.length }} 处</span>
      </div>
      <div class="divide-y divide-[var(--color-border)]">
        <div
          v-for="ln in f.lines"
          :key="ln.line_no"
          class="flex items-start gap-3 px-3 py-1 font-mono text-xs hover:bg-[var(--color-surface-soft)]"
        >
          <span class="text-[var(--color-text-faint)] select-none w-12 text-right shrink-0">{{ ln.line_no }}</span>
          <code class="whitespace-pre-wrap break-all text-[var(--color-text)]"><template
            v-for="(s, i) in segments(ln.text)"
            :key="i"
          ><mark
            v-if="s.hit"
            class="bg-[var(--color-warning-soft,#fef3c7)] text-[var(--color-text)] rounded px-0.5"
          >{{ s.t }}</mark><template v-else>{{ s.t }}</template></template></code>
        </div>
      </div>
    </div>
  </div>
</template>
