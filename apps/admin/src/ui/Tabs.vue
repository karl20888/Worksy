<script setup lang="ts" generic="T extends string | number">
import { TabsRoot, TabsList, TabsTrigger } from 'reka-ui'

defineProps<{
  modelValue: T
  items: Array<{ value: T; label: string }>
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: T): void
}>()

function onChange(v: string | number) {
  emit('update:modelValue', v as T)
}
</script>

<template>
  <TabsRoot
    :model-value="String(modelValue)"
    activation-mode="manual"
    class="border-b border-[var(--color-border)]"
    @update:model-value="(v) => onChange(v as string)"
  >
    <TabsList class="flex gap-1 -mb-px">
      <TabsTrigger
        v-for="item in items"
        :key="String(item.value)"
        :value="String(item.value)"
        class="relative px-4 py-2 text-sm font-medium cursor-pointer outline-none transition-colors
               text-[var(--color-text-muted)] hover:text-[var(--color-text)]
               data-[state=active]:text-[var(--color-primary)]
               focus-visible:bg-[var(--color-surface-soft)] focus-visible:rounded-t-md"
      >
        {{ item.label }}
        <span
          class="absolute left-2 right-2 -bottom-px h-0.5 rounded-t bg-transparent transition-colors"
          :class="String(modelValue) === String(item.value) && '!bg-[var(--color-primary)]'"
        />
      </TabsTrigger>
    </TabsList>
  </TabsRoot>
</template>
