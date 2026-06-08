<script setup lang="ts">
import { ref, watch } from 'vue'
import { Download, FileWarning } from 'lucide-vue-next'
import hljs from 'highlight.js/lib/core'
import 'highlight.js/styles/github.css'
import { UiButton } from '@/ui'
import { getBlob, fetchRawBlobObjectUrl, type BlobContent } from '@/api/repos'

const props = defineProps<{ repoId: number; currentRef: string; path: string }>()

const blob = ref<BlobContent | null>(null)
const highlighted = ref<string>('')
const loading = ref(false)

// 扩展名 → highlight.js 语言模块（按需懒加载，未知扩展不高亮）
const LANG_MAP: Record<string, () => Promise<{ default: unknown }>> = {
  rs: () => import('highlight.js/lib/languages/rust'),
  ts: () => import('highlight.js/lib/languages/typescript'),
  js: () => import('highlight.js/lib/languages/javascript'),
  vue: () => import('highlight.js/lib/languages/xml'),
  json: () => import('highlight.js/lib/languages/json'),
  py: () => import('highlight.js/lib/languages/python'),
  go: () => import('highlight.js/lib/languages/go'),
  sql: () => import('highlight.js/lib/languages/sql'),
  md: () => import('highlight.js/lib/languages/markdown'),
  sh: () => import('highlight.js/lib/languages/bash'),
  yml: () => import('highlight.js/lib/languages/yaml'),
  yaml: () => import('highlight.js/lib/languages/yaml'),
  toml: () => import('highlight.js/lib/languages/ini'),
  css: () => import('highlight.js/lib/languages/css'),
  html: () => import('highlight.js/lib/languages/xml'),
}

// 扩展名 → 注册到 hljs 的语言名（多个扩展可映射到同一语言）
function langNameFor(ext: string): string {
  if (ext === 'vue' || ext === 'html') return 'xml'
  if (ext === 'toml') return 'ini'
  if (ext === 'sh') return 'bash'
  if (ext === 'yml') return 'yaml'
  return ext
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

async function load() {
  loading.value = true
  highlighted.value = ''
  try {
    blob.value = await getBlob(props.repoId, { ref: props.currentRef, path: props.path })
    const b = blob.value
    if (b && !b.is_binary && !b.too_large && b.content != null) {
      const ext = props.path.split('.').pop()?.toLowerCase() ?? ''
      const langName = langNameFor(ext)
      const loader = LANG_MAP[ext]
      if (loader && !hljs.getLanguage(langName)) {
        try {
          const mod = await loader()
          hljs.registerLanguage(langName, (mod as { default: never }).default)
        } catch {
          /* 语言包加载失败：纯文本展示 */
        }
      }
      try {
        if (hljs.getLanguage(langName)) {
          highlighted.value = hljs.highlight(b.content, { language: langName }).value
        } else {
          highlighted.value = escapeHtml(b.content)
        }
      } catch {
        highlighted.value = escapeHtml(b.content)
      }
    }
  } finally {
    loading.value = false
  }
}

watch(() => [props.repoId, props.currentRef, props.path], load, { immediate: true })

async function download() {
  const url = await fetchRawBlobObjectUrl(props.repoId, props.currentRef, props.path)
  const a = document.createElement('a')
  a.href = url
  a.download = props.path.split('/').pop() ?? 'file'
  a.click()
  URL.revokeObjectURL(url)
}
</script>
<template>
  <div class="border border-[var(--color-border)] rounded-lg overflow-hidden bg-[var(--color-surface)]">
    <div class="flex items-center justify-between px-3 py-2 border-b border-[var(--color-border)] bg-[var(--color-surface-soft)]">
      <span class="font-mono text-xs text-[var(--color-text-muted)]">{{ path }}</span>
      <UiButton v-if="blob && (blob.is_binary || blob.too_large)" variant="secondary" size="sm" @click="download">
        <Download :size="14" /> 下载
      </UiButton>
    </div>
    <div v-if="loading" class="p-6 text-center text-[var(--color-text-faint)]">加载中…</div>
    <div v-else-if="blob?.is_binary" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />二进制文件，无法预览
    </div>
    <div v-else-if="blob?.too_large" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />
      文件过大（{{ (blob.size / 1024 / 1024).toFixed(1) }} MB），请下载查看
    </div>
    <pre
      v-else
      class="hljs text-xs leading-relaxed overflow-auto p-4 m-0"
    ><code v-html="highlighted || escapeHtml(blob?.content ?? '')"></code></pre>
  </div>
</template>
