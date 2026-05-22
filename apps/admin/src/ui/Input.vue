<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    modelValue?: string | number | null
    type?: string
    placeholder?: string
    disabled?: boolean
    size?: 'sm' | 'md' | 'lg'
    error?: boolean
  }>(),
  { type: 'text', size: 'md' },
)

const emit = defineEmits<{
  (e: 'update:modelValue', v: string): void
  (e: 'input', v: string): void
}>()

const classes = computed(() =>
  cn(
    'w-full bg-[var(--color-surface-soft)] text-[var(--color-text)] border rounded-md transition-all outline-none',
    'placeholder:text-[var(--color-text-faint)]',
    'focus:bg-[var(--color-surface)] focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20',
    'disabled:opacity-60 disabled:cursor-not-allowed',
    {
      sm: 'h-8 px-2.5 text-xs',
      md: 'h-9 px-3 text-sm',
      lg: 'h-11 px-4 text-base',
    }[props.size],
    props.error
      ? 'border-[var(--color-danger)]'
      : 'border-[var(--color-border)] hover:border-[var(--color-border-strong)]',
  ),
)

function onInput(e: Event) {
  const v = (e.target as HTMLInputElement).value
  emit('update:modelValue', v)
  emit('input', v)
}
</script>

<template>
  <input
    :type="type"
    :value="modelValue ?? ''"
    :placeholder="placeholder"
    :disabled="disabled"
    :class="classes"
    @input="onInput"
  />
</template>
