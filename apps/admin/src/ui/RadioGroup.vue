<script setup lang="ts" generic="T extends string | number">
import { cn } from './cn'

defineProps<{
  modelValue: T
  items: Array<{ value: T; label: string; disabled?: boolean }>
  size?: 'sm' | 'md'
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: T): void
}>()
</script>

<template>
  <div
    :class="cn(
      'inline-flex items-stretch rounded-md border border-[var(--color-border)] bg-[var(--color-surface)] p-0.5',
      size === 'sm' && 'text-xs',
    )"
  >
    <button
      v-for="it in items"
      :key="String(it.value)"
      type="button"
      :disabled="it.disabled"
      :class="cn(
        'px-3 py-1 rounded-[5px] text-sm font-medium transition-colors cursor-pointer',
        size === 'sm' && 'px-2 py-0.5 text-xs',
        String(modelValue) === String(it.value)
          ? 'bg-[var(--color-primary)] text-white shadow-sm'
          : 'text-[var(--color-text-muted)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]',
        it.disabled && 'opacity-50 cursor-not-allowed',
      )"
      @click="!it.disabled && emit('update:modelValue', it.value)"
    >
      {{ it.label }}
    </button>
  </div>
</template>
