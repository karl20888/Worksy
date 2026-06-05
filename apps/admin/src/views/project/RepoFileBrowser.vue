<script setup lang="ts">
import { ref, watch } from 'vue'
import { Folder, FileText, ChevronRight } from 'lucide-vue-next'
import { getTree, type TreeEntry } from '@/api/repos'
import BlobViewer from './BlobViewer.vue'

const props = defineProps<{ repoId: number; currentRef: string }>()

const path = ref('')
const entries = ref<TreeEntry[]>([])
const loading = ref(false)
const selectedFile = ref<string | null>(null)

async function loadTree() {
  loading.value = true
  selectedFile.value = null
  try {
    const resp = await getTree(props.repoId, { ref: props.currentRef, path: path.value })
    entries.value = resp.entries
  } finally {
    loading.value = false
  }
}

watch(() => [props.repoId, props.currentRef], () => { path.value = ''; loadTree() }, { immediate: true })

function open(e: TreeEntry) {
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
        class="w-full flex items-center gap-2 px-3 py-2 text-sm border-b last:border-0 border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] text-left"
        @click="open(e)"
      >
        <Folder v-if="e.type === 'dir'" :size="14" class="text-[var(--color-primary)]" />
        <FileText v-else :size="14" class="text-[var(--color-text-muted)]" />
        <span class="text-[var(--color-text)]">{{ e.name }}</span>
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
