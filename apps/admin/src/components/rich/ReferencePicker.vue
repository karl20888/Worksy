<script setup lang="ts">
import { UiAvatar } from '@/ui'
import type { MentionItem } from '@/api/references'
import type { MentionGroup } from '@/composables/useMentionSuggest'
import { itemUid } from '@/composables/useMentionSuggest'
import { chipVisual } from './refVisual'

defineProps<{
  groups: MentionGroup[]
  activeUid: string
  loading: boolean
}>()
const emit = defineEmits<{
  (e: 'pick', item: MentionItem): void
  (e: 'hover', item: MentionItem): void
}>()
</script>

<template>
  <div
    class="worksy-ref-picker min-w-[260px] max-w-[380px] max-h-[320px] overflow-y-auto p-1
           bg-[var(--color-surface)] border border-[var(--color-border)] rounded-md shadow-[var(--shadow)]"
  >
    <div
      v-if="groups.length === 0"
      class="px-3 py-2 text-xs text-[var(--color-text-faint)]"
    >
      {{ loading ? '搜索中…' : '没有匹配项' }}
    </div>

    <div v-for="g in groups" :key="g.key">
      <div class="px-2 pt-1.5 pb-1 text-[11px] font-medium text-[var(--color-text-faint)] select-none">
        {{ g.title }}
      </div>
      <button
        v-for="i in g.items"
        :key="itemUid(i)"
        type="button"
        class="flex items-center gap-2 w-full text-left px-2 py-1.5 rounded text-[13px] cursor-pointer transition-colors"
        :class="itemUid(i) === activeUid ? 'bg-[var(--color-primary-soft)]' : 'hover:bg-[var(--color-surface-soft)]'"
        @mousedown.prevent="emit('pick', i)"
        @mouseenter="emit('hover', i)"
      >
        <UiAvatar v-if="i.kind === 'user'" :name="i.label" :src="i.avatar_url" :size="22" />
        <component
          v-else
          :is="chipVisual(i.type, i.item_type).icon"
          :size="15"
          class="shrink-0"
          :style="{ color: chipVisual(i.type, i.item_type).color }"
        />
        <span class="font-medium text-[var(--color-text)] truncate shrink-0 max-w-[180px]">{{ i.label }}</span>
        <span v-if="i.sublabel" class="text-[11px] text-[var(--color-text-faint)] truncate">{{ i.sublabel }}</span>
      </button>
    </div>
  </div>
</template>
