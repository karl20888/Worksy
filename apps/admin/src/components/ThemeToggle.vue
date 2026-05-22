<script setup lang="ts">
import { useDark, useToggle } from '@vueuse/core'
import { Moon, Sun } from 'lucide-vue-next'

const isDark = useDark({
  storageKey: 'worksy-theme',
  selector: 'html',
  attribute: 'class',
  valueDark: 'dark',
  valueLight: 'light',
})
const toggle = useToggle(isDark)
</script>

<template>
  <button
    type="button"
    class="w-9 h-9 rounded-full border border-[var(--color-border)] bg-[var(--color-surface)]
           text-[var(--color-text-soft)] cursor-pointer inline-flex items-center justify-center
           transition-all hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)] hover:-rotate-12"
    :title="isDark ? '切换到日间' : '切换到夜间'"
    @click="toggle()"
  >
    <Sun v-if="isDark" :size="16" />
    <Moon v-else :size="16" />
  </button>
</template>
