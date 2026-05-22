<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    padding?: 'none' | 'sm' | 'md' | 'lg'
    hoverable?: boolean
  }>(),
  { padding: 'md', hoverable: false },
)

const classes = computed(() =>
  cn(
    'bg-[var(--color-surface)] border border-[var(--color-border)] rounded-lg transition-all',
    {
      none: '',
      sm: 'p-3',
      md: 'p-4',
      lg: 'p-6',
    }[props.padding],
    props.hoverable &&
      'hover:border-[var(--color-primary)]/40 hover:shadow-[var(--shadow)] hover:-translate-y-0.5',
  ),
)
</script>

<template>
  <div :class="classes">
    <slot />
  </div>
</template>
