<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

type Variant = 'primary' | 'secondary' | 'ghost' | 'danger' | 'outline'
type Size = 'sm' | 'md' | 'lg' | 'icon'

const props = withDefaults(
  defineProps<{
    variant?: Variant
    size?: Size
    loading?: boolean
    disabled?: boolean
    type?: 'button' | 'submit' | 'reset'
    as?: string
  }>(),
  {
    variant: 'secondary',
    size: 'md',
    loading: false,
    disabled: false,
    type: 'button',
    as: 'button',
  },
)

const classes = computed(() =>
  cn(
    'inline-flex items-center justify-center gap-2 rounded-md font-medium select-none transition-all',
    'focus:outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)] focus-visible:ring-offset-1 focus-visible:ring-offset-[var(--color-bg)]',
    'disabled:opacity-50 disabled:cursor-not-allowed',
    {
      sm: 'h-8 px-3 text-xs',
      md: 'h-9 px-4 text-sm',
      lg: 'h-11 px-5 text-base',
      icon: 'h-9 w-9 p-0',
    }[props.size],
    {
      primary:
        'bg-[var(--color-primary)] text-white hover:bg-[var(--color-primary-strong)] active:scale-[0.98]',
      secondary:
        'bg-[var(--color-surface)] text-[var(--color-text)] border border-[var(--color-border)] hover:bg-[var(--color-surface-soft)] hover:border-[var(--color-border-strong)]',
      outline:
        'bg-transparent text-[var(--color-text-soft)] border border-[var(--color-border)] hover:border-[var(--color-primary)] hover:text-[var(--color-primary)]',
      ghost:
        'bg-transparent text-[var(--color-text-soft)] hover:bg-[var(--color-surface-soft)] hover:text-[var(--color-text)]',
      danger:
        'bg-[var(--color-danger)] text-white hover:opacity-90 active:scale-[0.98]',
    }[props.variant],
  ),
)
</script>

<template>
  <component
    :is="as"
    :type="as === 'button' ? type : undefined"
    :class="classes"
    :disabled="disabled || loading"
  >
    <span v-if="loading" class="inline-block h-3 w-3 rounded-full border-2 border-current border-r-transparent animate-spin" />
    <slot />
  </component>
</template>
