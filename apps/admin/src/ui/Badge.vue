<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

type Variant = 'default' | 'primary' | 'success' | 'warning' | 'danger' | 'outline' | 'ghost'
type Size = 'sm' | 'md'

const props = withDefaults(
  defineProps<{
    variant?: Variant
    size?: Size
    /** 直接传一个颜色，覆盖 variant，用于动态着色 */
    color?: string
  }>(),
  { variant: 'default', size: 'sm' },
)

const styles = computed(() => {
  if (props.color) {
    return {
      background: props.color + '22',
      color: props.color,
      borderColor: props.color + '40',
    }
  }
  return {}
})

const classes = computed(() =>
  cn(
    'inline-flex items-center gap-1 rounded-full border whitespace-nowrap font-semibold',
    {
      sm: 'h-5 px-2 text-[11px] leading-none',
      md: 'h-6 px-2.5 text-xs',
    }[props.size],
    !props.color &&
      {
        default:
          'bg-[var(--color-surface-soft)] text-[var(--color-text-soft)] border-[var(--color-border)]',
        primary:
          'bg-[var(--color-primary-soft)] text-[var(--color-primary)] border-transparent',
        success:
          'bg-[var(--color-success-soft)] text-[var(--color-success)] border-transparent',
        warning:
          'bg-[var(--color-warning-soft)] text-[var(--color-warning)] border-transparent',
        danger:
          'bg-[var(--color-danger-soft)] text-[var(--color-danger)] border-transparent',
        outline:
          'bg-transparent text-[var(--color-text-soft)] border-[var(--color-border)]',
        ghost:
          'bg-[var(--color-surface-soft)] text-[var(--color-text-muted)] border-transparent',
      }[props.variant],
  ),
)
</script>

<template>
  <span :class="classes" :style="styles">
    <slot />
  </span>
</template>
