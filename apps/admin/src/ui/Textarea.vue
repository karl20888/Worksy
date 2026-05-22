<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    modelValue?: string | null
    placeholder?: string
    rows?: number
    autosize?: boolean
    disabled?: boolean
    error?: boolean
  }>(),
  { rows: 4, autosize: false },
)

const emit = defineEmits<{
  (e: 'update:modelValue', v: string): void
}>()

const classes = computed(() =>
  cn(
    'w-full bg-[var(--color-surface-soft)] text-[var(--color-text)] border rounded-md outline-none transition-all px-3 py-2 text-sm leading-6',
    'placeholder:text-[var(--color-text-faint)]',
    'focus:bg-[var(--color-surface)] focus:border-[var(--color-primary)] focus:ring-2 focus:ring-[var(--color-primary)]/20',
    'disabled:opacity-60 disabled:cursor-not-allowed',
    props.autosize ? 'resize-none' : 'resize-y min-h-[80px]',
    props.error
      ? 'border-[var(--color-danger)]'
      : 'border-[var(--color-border)] hover:border-[var(--color-border-strong)]',
  ),
)

function onInput(e: Event) {
  const el = e.target as HTMLTextAreaElement
  emit('update:modelValue', el.value)
  if (props.autosize) {
    el.style.height = 'auto'
    el.style.height = el.scrollHeight + 'px'
  }
}
</script>

<template>
  <textarea
    :value="modelValue ?? ''"
    :placeholder="placeholder"
    :rows="rows"
    :disabled="disabled"
    :class="classes"
    @input="onInput"
  />
</template>
