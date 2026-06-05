<script setup lang="ts">
import { GitBranch } from 'lucide-vue-next'
import { UiSelect, type SelectOption } from '@/ui'
import type { BranchItem } from '@/api/repos'

const props = defineProps<{ modelValue: string; branches: BranchItem[] }>()
const emit = defineEmits<{ 'update:modelValue': [string] }>()

function options(): SelectOption[] {
  return props.branches.map((b) => ({ label: b.name, value: b.name }))
}
</script>
<template>
  <div class="inline-flex items-center gap-2">
    <GitBranch :size="14" class="text-[var(--color-text-muted)]" />
    <UiSelect
      :model-value="modelValue"
      :options="options()"
      class="min-w-[160px]"
      @update:model-value="(v) => emit('update:modelValue', String(v))"
    />
  </div>
</template>
