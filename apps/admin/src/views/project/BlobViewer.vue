<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { Download, FileWarning, Code2, Users, History, Link2 } from 'lucide-vue-next'
import hljs from 'highlight.js/lib/core'
import 'highlight.js/styles/github.css'
import { UiButton, UiAvatar, toast } from '@/ui'
import {
  getBlob, getBlame, getFileHistory, fetchRawBlobObjectUrl,
  type BlobContent, type BlameResult, type CommitItem,
} from '@/api/repos'
import { buildRepoFileToken } from '@/api/references'

const props = defineProps<{ repoId: number; currentRef: string; path: string }>()

const blob = ref<BlobContent | null>(null)
const highlighted = ref<string>('')
const loading = ref(false)

// 视图模式：源码 / blame / 历史
const mode = ref<'code' | 'blame' | 'history'>('code')
const blame = ref<BlameResult | null>(null)
const blameLoading = ref(false)
const history = ref<CommitItem[]>([])
const historyLoading = ref(false)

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

/** 可显示的源码（去掉末尾空行，保证与行号列行数一致） */
const codeText = computed(() => (blob.value?.content ?? '').replace(/\n$/, ''))
const lineCount = computed(() =>
  blob.value?.content != null && !blob.value.is_binary && !blob.value.too_large
    ? codeText.value.split('\n').length
    : 0,
)

async function load() {
  loading.value = true
  highlighted.value = ''
  try {
    blob.value = await getBlob(props.repoId, { ref: props.currentRef, path: props.path })
    const b = blob.value
    if (b && !b.is_binary && !b.too_large && b.content != null) {
      const text = codeText.value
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
        highlighted.value = hljs.getLanguage(langName)
          ? hljs.highlight(text, { language: langName }).value
          : escapeHtml(text)
      } catch {
        highlighted.value = escapeHtml(text)
      }
    }
  } finally {
    loading.value = false
  }
}

async function loadBlame() {
  blameLoading.value = true
  try {
    blame.value = await getBlame(props.repoId, { ref: props.currentRef, path: props.path })
  } catch {
    blame.value = null
  } finally {
    blameLoading.value = false
  }
}

async function loadHistory() {
  historyLoading.value = true
  try {
    const r = await getFileHistory(props.repoId, { ref: props.currentRef, path: props.path })
    history.value = r.commits
  } catch {
    history.value = []
  } finally {
    historyLoading.value = false
  }
}

watch(
  () => [props.repoId, props.currentRef, props.path],
  () => {
    blame.value = null
    history.value = []
    mode.value = 'code'
    // 切文件即新上下文：清掉上一文件残留的 #L 选区 hash，避免误高亮/误滚动
    if (location.hash) {
      window.history.replaceState(null, '', location.pathname + location.search)
    }
    load().then(() => requestAnimationFrame(applyHash))
  },
  { immediate: true },
)
watch(mode, (m) => {
  if (m === 'blame' && !blame.value) loadBlame()
  if (m === 'history' && history.value.length === 0) loadHistory()
})

// blame 同提交连续行：仅首行显示 sha/author，其余留空对齐
function blameShowMeta(idx: number): boolean {
  const lines = blame.value?.lines ?? []
  if (idx === 0) return true
  return lines[idx].commit_sha !== lines[idx - 1].commit_sha
}

// ── 行号锚点 / 选区永久链接 ──────────────────────────
const selStart = ref<number | null>(null)
const selEnd = ref<number | null>(null)

function applyHash() {
  const m = /^#L(\d+)(?:-L(\d+))?$/.exec(location.hash)
  if (!m) {
    selStart.value = null
    selEnd.value = null
    return
  }
  selStart.value = Number(m[1])
  selEnd.value = m[2] ? Number(m[2]) : Number(m[1])
  document.getElementById('L' + selStart.value)?.scrollIntoView({ block: 'center' })
}
function selectLine(n: number, range: boolean) {
  if (range && selStart.value != null) {
    selEnd.value = n
  } else {
    selStart.value = n
    selEnd.value = n
  }
  const a = Math.min(selStart.value!, selEnd.value!)
  const b = Math.max(selStart.value!, selEnd.value!)
  location.hash = a === b ? `#L${a}` : `#L${a}-L${b}`
}
function isSelected(n: number): boolean {
  if (selStart.value == null || selEnd.value == null) return false
  return n >= Math.min(selStart.value, selEnd.value) && n <= Math.max(selStart.value, selEnd.value)
}
onMounted(applyHash)

async function download() {
  const url = await fetchRawBlobObjectUrl(props.repoId, props.currentRef, props.path)
  const a = document.createElement('a')
  a.href = url
  a.download = props.path.split('/').pop() ?? 'file'
  a.click()
  URL.revokeObjectURL(url)
}

const renderable = computed(
  () => blob.value && !blob.value.is_binary && !blob.value.too_large,
)

// 复制本文件的引用 token（markdown 形式），粘到评论/描述即渲染成代码文件 chip
async function copyRef() {
  const token = buildRepoFileToken(props.repoId, props.currentRef, props.path)
  const md = `[${props.path}](${token})`
  try {
    await navigator.clipboard.writeText(md)
    toast.success('已复制引用，粘贴到评论/描述即生成代码文件 chip')
  } catch {
    toast.error('复制失败，请手动复制')
  }
}
</script>
<template>
  <div class="border border-[var(--color-border)] rounded-lg overflow-hidden bg-[var(--color-surface)]">
    <div class="flex items-center justify-between px-3 py-2 border-b border-[var(--color-border)] bg-[var(--color-surface-soft)]">
      <span class="font-mono text-xs text-[var(--color-text-muted)] truncate">{{ path }}</span>
      <div class="flex items-center gap-1 shrink-0">
        <UiButton variant="ghost" size="sm" title="复制引用到剪贴板（粘贴到评论/描述生成 chip）" @click="copyRef">
          <Link2 :size="14" /> 引用
        </UiButton>
        <template v-if="renderable">
          <UiButton :variant="mode === 'code' ? 'secondary' : 'ghost'" size="sm" @click="mode = 'code'">
            <Code2 :size="14" /> 源码
          </UiButton>
          <UiButton :variant="mode === 'blame' ? 'secondary' : 'ghost'" size="sm" @click="mode = 'blame'">
            <Users :size="14" /> blame
          </UiButton>
          <UiButton :variant="mode === 'history' ? 'secondary' : 'ghost'" size="sm" @click="mode = 'history'">
            <History :size="14" /> 历史
          </UiButton>
        </template>
        <UiButton v-if="blob && (blob.is_binary || blob.too_large)" variant="secondary" size="sm" @click="download">
          <Download :size="14" /> 下载
        </UiButton>
      </div>
    </div>

    <div v-if="loading" class="p-6 text-center text-[var(--color-text-faint)]">加载中…</div>
    <div v-else-if="blob?.is_binary" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />二进制文件，无法预览
    </div>
    <div v-else-if="blob?.too_large" class="p-8 text-center text-[var(--color-text-faint)]">
      <FileWarning :size="24" class="inline-block mb-2" /><br />
      文件过大（{{ (blob.size / 1024 / 1024).toFixed(1) }} MB），请下载查看
    </div>

    <!-- 源码视图：行号列 + 高亮代码 -->
    <div v-else-if="mode === 'code'" class="flex text-xs leading-[1.5rem] overflow-x-auto font-mono">
      <div class="select-none text-right pr-3 pl-3 py-3 text-[var(--color-text-faint)] border-r border-[var(--color-border)] shrink-0">
        <a
          v-for="n in lineCount"
          :id="'L' + n"
          :key="n"
          :href="'#L' + n"
          class="block hover:text-[var(--color-primary)] scroll-mt-20"
          :class="isSelected(n) ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)] -mr-3 pr-3' : ''"
          @click.prevent="selectLine(n, $event.shiftKey)"
        >{{ n }}</a>
      </div>
      <pre class="hljs flex-1 py-3 px-4 m-0 leading-[1.5rem]"><code v-html="highlighted || escapeHtml(codeText)"></code></pre>
    </div>

    <!-- blame 视图 -->
    <div v-else-if="mode === 'blame'">
      <div v-if="blameLoading" class="p-6 text-center text-[var(--color-text-faint)]">blame 加载中…</div>
      <div v-else-if="blame?.too_large" class="p-8 text-center text-[var(--color-text-faint)]">
        文件过大，无法 blame
      </div>
      <div v-else-if="blame" class="text-xs leading-[1.5rem] overflow-x-auto font-mono">
        <div v-for="(l, i) in blame.lines" :key="l.line_no" class="flex">
          <span
            class="select-none w-24 shrink-0 px-2 truncate border-r border-[var(--color-border)]"
            :class="blameShowMeta(i) ? 'text-[var(--color-text-muted)]' : 'text-transparent'"
            :title="blameShowMeta(i) ? `${l.short_sha} · ${l.author_name} · ${new Date(l.committed_at).toLocaleString('zh-CN')}` : ''"
          >{{ blameShowMeta(i) ? l.short_sha : '' }}</span>
          <span
            class="select-none w-28 shrink-0 px-2 truncate border-r border-[var(--color-border)] text-[var(--color-text-faint)]"
          >{{ blameShowMeta(i) ? l.author_name : '' }}</span>
          <span class="select-none w-10 shrink-0 px-2 text-right text-[var(--color-text-faint)]">{{ l.line_no }}</span>
          <span class="flex-1 px-3 whitespace-pre text-[var(--color-text)]">{{ l.content }}</span>
        </div>
      </div>
    </div>

    <!-- 文件历史视图 -->
    <div v-else>
      <div v-if="historyLoading" class="p-6 text-center text-[var(--color-text-faint)]">历史加载中…</div>
      <div v-else-if="history.length === 0" class="p-6 text-center text-[var(--color-text-faint)]">该文件暂无提交历史</div>
      <ul v-else class="divide-y divide-[var(--color-border)]">
        <li v-for="c in history" :key="c.sha" class="px-4 py-2.5">
          <div class="text-sm text-[var(--color-text)] truncate">{{ c.summary }}</div>
          <div class="text-xs text-[var(--color-text-faint)] mt-0.5 flex items-center gap-1">
            <span class="font-mono">{{ c.short_sha }}</span>
            · <UiAvatar :name="c.author_user?.display_name ?? c.author_name" :src="c.author_user?.avatar_url ?? null" :size="14" class="inline-block align-middle" />
            {{ c.author_user?.display_name ?? c.author_name }}
            · {{ new Date(c.committed_at).toLocaleString('zh-CN') }}
          </div>
        </li>
      </ul>
    </div>
  </div>
</template>
