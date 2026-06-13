<script setup lang="ts">
import { ref, watch, computed } from 'vue'
import { ArrowLeft, FileWarning } from 'lucide-vue-next'
import { DiffView, DiffModeEnum } from '@git-diff-view/vue'
import '@git-diff-view/vue/styles/diff-view.css'
import { UiButton } from '@/ui'
import { getCommit, type CommitDetail, type FileDiff } from '@/api/repos'

const props = defineProps<{ repoId: number; sha: string }>()
defineEmits<{ back: [] }>()

const detail = ref<CommitDetail | null>(null)
const loading = ref(false)

async function load() {
  loading.value = true
  try {
    detail.value = await getCommit(props.repoId, props.sha)
  } finally {
    loading.value = false
  }
}
watch(() => [props.repoId, props.sha], load, { immediate: true })

/** 把后端结构化 hunks 拼成 unified diff hunk 文本（@git-diff-view/vue 的 data.hunks 入参为 string[]）。 */
function toUnifiedHunks(f: FileDiff): string[] {
  return f.hunks.map((h) => {
    let block = `${h.header}\n`
    for (const l of h.lines) {
      block += `${l.origin}${l.content}\n`
    }
    return block
  })
}

/** 每个文本文件构造一个 @git-diff-view/vue 的 data 对象。 */
const diffFiles = computed(() => {
  if (!detail.value) return []
  return detail.value.files
    .filter((f) => !f.is_binary && !f.truncated && f.hunks.length > 0)
    .map((f) => {
      const oldFileName = f.old_path ?? ''
      const newFileName = f.new_path ?? ''
      const diffData = {
        oldFile: { fileName: oldFileName, content: '' },
        newFile: { fileName: newFileName, content: '' },
        hunks: toUnifiedHunks(f),
      }
      return { file: f, diffData }
    })
})

const specialFiles = computed(() =>
  (detail.value?.files ?? []).filter((f) => f.is_binary || f.truncated),
)
</script>
<template>
  <div class="space-y-4">
    <UiButton variant="secondary" size="sm" @click="$emit('back')">
      <ArrowLeft :size="14" /> 返回提交列表
    </UiButton>

    <div v-if="loading" class="p-8 text-center text-[var(--color-text-faint)]">加载中…</div>
    <template v-else-if="detail">
      <div class="border border-[var(--color-border)] rounded-lg p-4 bg-[var(--color-surface)]">
        <div class="text-sm font-semibold text-[var(--color-text)] whitespace-pre-wrap">{{ detail.message }}</div>
        <div class="text-xs text-[var(--color-text-faint)] mt-2">
          <span class="font-mono">{{ detail.short_sha }}</span>
          · {{ detail.author_user?.display_name ?? detail.author_name }} &lt;{{ detail.author_email }}&gt;
          · {{ new Date(detail.committed_at).toLocaleString('zh-CN') }}
        </div>
        <div class="text-xs text-[var(--color-text-muted)] mt-2">
          {{ detail.stats.files_changed }} 个文件变更
          <span class="text-[var(--color-success,#16a34a)]">+{{ detail.stats.insertions }}</span>
          <span class="text-[var(--color-danger)]">-{{ detail.stats.deletions }}</span>
        </div>
      </div>

      <div v-for="(d, i) in diffFiles" :key="i" class="border border-[var(--color-border)] rounded-lg overflow-hidden">
        <div class="px-3 py-2 text-xs font-mono bg-[var(--color-surface-soft)] border-b border-[var(--color-border)]">
          {{ d.file.new_path ?? d.file.old_path }} <span class="text-[var(--color-text-faint)]">({{ d.file.status }})</span>
        </div>
        <DiffView
          :data="d.diffData"
          :diff-view-mode="DiffModeEnum.Unified"
          :diff-view-highlight="true"
        />
      </div>

      <div
        v-for="(f, i) in specialFiles"
        :key="`s${i}`"
        class="border border-[var(--color-border)] rounded-lg p-4 text-sm text-[var(--color-text-faint)]"
      >
        <FileWarning :size="14" class="inline-block mr-1" />
        {{ f.new_path ?? f.old_path }}：{{ f.is_binary ? '二进制文件已变更' : '差异过大，已截断' }}
      </div>
    </template>
  </div>
</template>
