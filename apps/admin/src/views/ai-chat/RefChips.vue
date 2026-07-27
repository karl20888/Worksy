<script setup lang="ts">
import { X } from 'lucide-vue-next'
import { chipVisual } from '@/components/rich/refVisual'
import type { ChatRefChip } from './refChip'

withDefaults(
  defineProps<{
    chips: ChatRefChip[]
    /** 编辑态（输入框上方）可删；气泡里的历史引用只读 */
    removable?: boolean
  }>(),
  { removable: false },
)

const emit = defineEmits<{ remove: [token: string] }>()
</script>

<template>
  <div class="flex flex-wrap items-center gap-1.5">
    <!-- 底色用不透明的 surface：chip 也要出现在蓝色用户气泡里，半透明色调在那儿会糊成一团 -->
    <span
      v-for="c in chips"
      :key="c.token"
      class="inline-flex items-center gap-1 max-w-[220px] pl-1.5 pr-1 py-0.5 rounded-full text-xs
             bg-[var(--color-surface)] border border-[var(--color-border)]"
      :title="c.label"
    >
      <component
        :is="chipVisual(c.type, c.itemType).icon"
        :size="12"
        class="shrink-0"
        :style="{ color: chipVisual(c.type, c.itemType).color }"
      />
      <span class="truncate text-[var(--color-text)]">{{ c.label }}</span>
      <button
        v-if="removable"
        class="shrink-0 rounded-full p-0.5 cursor-pointer text-[var(--color-text-faint)]
               hover:bg-[var(--color-danger-soft)] hover:text-[var(--color-danger)]"
        title="移除引用"
        @click="emit('remove', c.token)"
      >
        <X class="size-3" />
      </button>
    </span>
  </div>
</template>
