<script setup lang="ts">
import { computed } from 'vue'
import { NodeViewWrapper, nodeViewProps } from '@tiptap/vue-3'
import ReferenceChip from './ReferenceChip.vue'
import { parseWorksyHref } from '@/api/references'

const props = defineProps(nodeViewProps)

const attrs = computed(() => props.node.attrs as Record<string, unknown>)
const kind = computed(() => attrs.value.kind as string)
const navigable = computed(() => !props.editor.isEditable)

// repo_file 的 ref/path 从 token 解析
const parsed = computed(() => {
  const token = attrs.value.token as string | undefined
  return token ? parseWorksyHref(token) : null
})
</script>

<template>
  <NodeViewWrapper as="span" class="inline-block align-baseline">
    <ReferenceChip
      v-if="kind === 'reference'"
      :type="(attrs.refType as string) ?? ''"
      :id="(attrs.id as string) ?? ''"
      :label="(attrs.label as string) ?? ''"
      :navigable="navigable"
      :ref-str="parsed?.ref"
      :path="parsed?.path"
    />
    <span
      v-else
      class="inline-flex items-center px-1.5 py-px rounded-[5px] text-[0.92em] font-semibold align-baseline"
      style="background: var(--color-primary-soft); color: var(--color-primary)"
    >@{{ (attrs.username as string) ?? (attrs.label as string) }}</span>
  </NodeViewWrapper>
</template>
