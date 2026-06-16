<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { Folder, FileText, ChevronRight, Search } from 'lucide-vue-next'
import { UiAvatar } from '@/ui'
import { getTreeRich, listFiles, type TreeEntryRich } from '@/api/repos'
import { relTime } from '@/utils/relTime'
import BlobViewer from './BlobViewer.vue'

const props = defineProps<{ repoId: number; currentRef: string; initialPath?: string }>()

const path = ref('')
const entries = ref<TreeEntryRich[]>([])
const loading = ref(false)
const selectedFile = ref<string | null>(null)

async function loadTree() {
  loading.value = true
  selectedFile.value = null
  try {
    const resp = await getTreeRich(props.repoId, { ref: props.currentRef, path: path.value })
    entries.value = resp.entries
  } finally {
    loading.value = false
  }
}


// ── 文件名查找（仿 GitHub 按 t）─────────────────────────
const allPaths = ref<string[] | null>(null)
const filesTruncated = ref(false)
const finderQuery = ref('')
async function ensureFiles() {
  if (allPaths.value) return
  try {
    const r = await listFiles(props.repoId, props.currentRef)
    allPaths.value = r.paths
    filesTruncated.value = r.truncated
  } catch {
    allPaths.value = []
  }
}
const finderResults = computed(() => {
  const q = finderQuery.value.trim().toLowerCase()
  if (!q || !allPaths.value) return []
  return allPaths.value.filter((p) => p.toLowerCase().includes(q)).slice(0, 50)
})
function openFound(p: string) {
  selectedFile.value = p
  finderQuery.value = ''
}

watch(() => [props.repoId, props.currentRef], () => {
  path.value = ''
  allPaths.value = null
  finderQuery.value = ''
  // 深链：?path= 直接打开对应文件
  selectedFile.value = props.initialPath || null
  loadTree()
}, { immediate: true })

// 同仓库内 query.path 变化（SPA 内点击代码文件 chip）也跟随打开
watch(() => props.initialPath, (p) => {
  if (p) selectedFile.value = p
})

function open(e: TreeEntryRich) {
  if (e.type === 'dir') {
    path.value = e.path
    loadTree()
  } else {
    selectedFile.value = e.path
  }
}

const crumbs = () => {
  const parts = path.value ? path.value.split('/') : []
  const acc: { label: string; path: string }[] = [{ label: '根', path: '' }]
  let cur = ''
  for (const p of parts) {
    cur = cur ? `${cur}/${p}` : p
    acc.push({ label: p, path: cur })
  }
  return acc
}
function goCrumb(p: string) {
  path.value = p
  loadTree()
}
</script>
<template>
  <div class="space-y-3">
    <!-- 文件名查找 -->
    <div class="relative">
      <div class="flex items-center gap-2 px-3 py-1.5 border border-[var(--color-border)] rounded-lg bg-[var(--color-surface)]">
        <Search :size="14" class="text-[var(--color-text-faint)] shrink-0" />
        <input
          v-model="finderQuery"
          type="text"
          placeholder="按文件名查找…"
          class="flex-1 bg-transparent outline-none text-sm text-[var(--color-text)] placeholder:text-[var(--color-text-faint)]"
          @focus="ensureFiles"
        />
      </div>
      <div
        v-if="finderQuery.trim()"
        class="absolute z-10 left-0 right-0 mt-1 max-h-72 overflow-auto border border-[var(--color-border)] rounded-lg bg-[var(--color-surface)] shadow-[var(--shadow-lg)]"
      >
        <div v-if="finderResults.length === 0" class="px-3 py-2 text-xs text-[var(--color-text-faint)]">无匹配文件</div>
        <button
          v-for="p in finderResults"
          :key="p"
          type="button"
          class="w-full px-3 py-1.5 text-left text-sm font-mono text-[var(--color-text)] hover:bg-[var(--color-surface-soft)] truncate"
          @click="openFound(p)"
        >{{ p }}</button>
        <div v-if="filesTruncated" class="px-3 py-1.5 text-[11px] text-[var(--color-text-faint)] border-t border-[var(--color-border)]">
          仓库文件过多，仅索引前 5000 个
        </div>
      </div>
    </div>

    <div class="flex items-center gap-1 text-sm text-[var(--color-text-muted)] flex-wrap">
      <template v-for="(c, i) in crumbs()" :key="c.path">
        <ChevronRight v-if="i > 0" :size="12" class="opacity-50" />
        <button class="hover:text-[var(--color-primary)] cursor-pointer" @click="goCrumb(c.path)">{{ c.label }}</button>
      </template>
    </div>

    <div v-if="!selectedFile" class="border border-[var(--color-border)] rounded-lg overflow-hidden">
      <div v-if="loading" class="p-6 text-center text-[var(--color-text-faint)]">加载中…</div>
      <div v-else-if="entries.length === 0" class="p-6 text-center text-[var(--color-text-faint)]">空目录</div>
      <button
        v-for="e in entries"
        v-else
        :key="e.path"
        type="button"
        class="w-full flex items-center gap-3 px-3 py-2 text-sm border-b last:border-0 border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] text-left"
        @click="open(e)"
      >
        <Folder v-if="e.type === 'dir'" :size="14" class="text-[var(--color-primary)] shrink-0" />
        <FileText v-else :size="14" class="text-[var(--color-text-muted)] shrink-0" />
        <span class="text-[var(--color-text)] shrink-0 min-w-[8rem] max-w-[16rem] truncate">{{ e.name }}</span>
        <!-- 最后提交摘要（GitHub 风格中间列） -->
        <span class="flex-1 min-w-0 truncate text-xs text-[var(--color-text-faint)]">
          {{ e.last_commit?.summary ?? '' }}
        </span>
        <!-- 作者 + 相对时间 -->
        <span v-if="e.last_commit" class="shrink-0 flex items-center gap-1.5 text-xs text-[var(--color-text-faint)]">
          <UiAvatar
            :name="e.last_commit.author_user?.display_name ?? e.last_commit.author_name"
            :src="e.last_commit.author_user?.avatar_url ?? null"
            :size="16"
          />
          {{ relTime(e.last_commit.committed_at) }}
        </span>
      </button>
    </div>

    <BlobViewer
      v-else
      :repo-id="repoId"
      :current-ref="currentRef"
      :path="selectedFile"
    />
    <button
      v-if="selectedFile"
      type="button"
      class="text-xs text-[var(--color-primary)] cursor-pointer"
      @click="selectedFile = null"
    >
      ← 返回目录
    </button>
  </div>
</template>
