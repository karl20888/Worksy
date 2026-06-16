<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import {
  WORKSY_LINK_RE,
  parseWorksyHref,
  resolveRefs,
  type ResolvedRef,
} from '@/api/references'
import { renderCommentHtml } from '@/api/comments'
import ReferenceChip from '@/components/rich/ReferenceChip.vue'

const props = defineProps<{ content: string }>()

interface Seg {
  t: 'text' | 'ref'
  v?: string // text
  // ref
  type?: string
  id?: number
  label?: string
  refStr?: string
  path?: string
}

const segments = computed<Seg[]>(() => parse(props.content))

const resolved = ref<Record<string, ResolvedRef>>({})

watch(
  segments,
  async (segs) => {
    // 仅 4 类实体走 resolve（repo_file 直接用 token 自身渲染）
    const keys = segs
      .filter((s) => s.t === 'ref' && s.type !== 'repo_file')
      .map((s) => `${s.type}:${s.id}`)
    if (keys.length === 0) {
      resolved.value = {}
      return
    }
    resolved.value = await resolveRefs(keys)
  },
  { immediate: true },
)

function parse(text: string): Seg[] {
  const out: Seg[] = []
  let last = 0
  WORKSY_LINK_RE.lastIndex = 0
  for (const m of text.matchAll(WORKSY_LINK_RE)) {
    const idx = m.index ?? 0
    if (idx > last) out.push({ t: 'text', v: text.slice(last, idx) })
    const tok = parseWorksyHref(m[2])
    if (tok) {
      out.push({
        t: 'ref',
        type: tok.type,
        id: tok.id,
        label: m[1],
        refStr: tok.ref,
        path: tok.path,
      })
    } else {
      // 解析失败：当普通文本保留
      out.push({ t: 'text', v: m[0] })
    }
    last = idx + m[0].length
  }
  if (last < text.length) out.push({ t: 'text', v: text.slice(last) })
  return out
}

function resolvedOf(s: Seg): ResolvedRef | undefined {
  return resolved.value[`${s.type}:${s.id}`]
}
</script>

<template>
  <span class="comment-body text-sm leading-relaxed text-[var(--color-text)] whitespace-pre-wrap break-words">
    <template v-for="(s, i) in segments" :key="i">
      <ReferenceChip
        v-if="s.t === 'ref'"
        :type="s.type!"
        :id="s.id!"
        :label="resolvedOf(s)?.label ?? s.label ?? ''"
        :item-type="null"
        :exists="s.type === 'repo_file' ? true : (resolvedOf(s)?.exists ?? true)"
        :url-hint="resolvedOf(s)?.url_hint ?? null"
        :ref-str="s.refStr"
        :path="s.path"
      />
      <!-- 文本段：@username 高亮（已转义，token 已被摘走） -->
      <!-- eslint-disable-next-line vue/no-v-html -->
      <span v-else v-html="renderCommentHtml(s.v ?? '')" />
    </template>
  </span>
</template>

<style scoped>
.comment-body :deep(.mention) {
  background: var(--color-primary-soft);
  color: var(--color-primary);
  padding: 1px 6px;
  border-radius: 4px;
  font-weight: 600;
}
</style>
