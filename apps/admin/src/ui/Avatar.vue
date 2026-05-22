<script setup lang="ts">
import { computed } from 'vue'
import { cn } from './cn'

const props = withDefaults(
  defineProps<{
    name?: string
    src?: string | null
    size?: number
  }>(),
  { size: 32 },
)

const initial = computed(() => {
  if (!props.name) return '?'
  return props.name.trim().slice(0, 1).toUpperCase()
})

// 按名字 hash 决定背景色
const bg = computed(() => {
  const palette = [
    '#4a6db5', '#4e7e6b', '#9a6b3b', '#7b5b9a',
    '#3f7180', '#a55a5a', '#5d6280',
  ]
  if (!props.name) return palette[0]
  let h = 0
  for (const c of props.name) h = (h * 31 + c.charCodeAt(0)) % 1000003
  return palette[h % palette.length]
})

const style = computed(() => ({
  width: props.size + 'px',
  height: props.size + 'px',
  fontSize: Math.max(10, Math.floor(props.size * 0.42)) + 'px',
  background: props.src ? 'transparent' : bg.value,
}))
</script>

<template>
  <span
    :class="cn('inline-flex items-center justify-center rounded-full text-white font-semibold select-none overflow-hidden shrink-0')"
    :style="style"
  >
    <img v-if="src" :src="src" :alt="name" class="w-full h-full object-cover" />
    <template v-else>{{ initial }}</template>
  </span>
</template>
