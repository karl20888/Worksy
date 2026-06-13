<script setup lang="ts">
import { computed } from 'vue'
import { GitBranch } from 'lucide-vue-next'
import { UiSelect, type SelectOption } from '@/ui'
import type { BranchItem, TagItem } from '@/api/repos'

const props = withDefaults(
  defineProps<{ modelValue: string; branches: BranchItem[]; tags?: TagItem[] }>(),
  { tags: () => [] },
)
const emit = defineEmits<{ 'update:modelValue': [string] }>()

// value 带类型前缀消歧（分支与标签可同名，如 v1.0 分支 + v1.0 tag）；emit 时剥前缀回裸名喂后端
const options = computed<SelectOption[]>(() => {
  const b = props.branches.map((x) => ({ label: `分支: ${x.name}`, value: `branch:${x.name}` }))
  const t = (props.tags ?? []).map((x) => ({ label: `标签: ${x.name}`, value: `tag:${x.name}` }))
  return [...b, ...t]
})

// 父层传进来的是裸名（currentRef）：映射回前缀 value 回显，按「分支优先」匹配
const internalValue = computed(() => {
  const name = props.modelValue
  if (props.branches.some((b) => b.name === name)) return `branch:${name}`
  if ((props.tags ?? []).some((t) => t.name === name)) return `tag:${name}`
  return name // 裸 sha 等：原样
})

function onChange(v: unknown) {
  emit('update:modelValue', String(v).replace(/^(branch|tag):/, ''))
}
</script>
<template>
  <div class="inline-flex items-center gap-2">
    <GitBranch :size="14" class="text-[var(--color-text-muted)]" />
    <UiSelect
      :model-value="internalValue"
      :options="options"
      class="min-w-[200px]"
      @update:model-value="onChange"
    />
  </div>
</template>
