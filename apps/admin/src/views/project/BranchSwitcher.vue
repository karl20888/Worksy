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

// 分支 + 标签合并为可选 ref（标签加前缀区分）；value 用名字，后端 revparse 认分支/tag/sha
const options = computed<SelectOption[]>(() => {
  const b = props.branches.map((x) => ({ label: `分支: ${x.name}`, value: x.name }))
  const t = (props.tags ?? []).map((x) => ({ label: `标签: ${x.name}`, value: x.name }))
  return [...b, ...t]
})
</script>
<template>
  <div class="inline-flex items-center gap-2">
    <GitBranch :size="14" class="text-[var(--color-text-muted)]" />
    <UiSelect
      :model-value="modelValue"
      :options="options"
      class="min-w-[200px]"
      @update:model-value="(v) => emit('update:modelValue', String(v))"
    />
  </div>
</template>
