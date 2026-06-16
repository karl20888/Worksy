<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import ReferencePicker from '@/components/rich/ReferencePicker.vue'
import { groupMentionItems, itemUid } from '@/composables/useMentionSuggest'
import type { MentionItem } from '@/api/references'

const props = defineProps<{
  items: MentionItem[]
  command: (item: MentionItem) => void
}>()

const cursor = ref(0)
const groups = computed(() => groupMentionItems(props.items))
const flat = computed(() => groups.value.flatMap((g) => g.items))
const activeUid = computed(() => {
  const a = flat.value[cursor.value]
  return a ? itemUid(a) : ''
})

watch(
  () => props.items,
  () => {
    cursor.value = 0
  },
)

function pick(item: MentionItem) {
  props.command(item)
}
function hover(item: MentionItem) {
  const idx = flat.value.findIndex((f) => itemUid(f) === itemUid(item))
  if (idx >= 0) cursor.value = idx
}

/** 供 suggestion onKeyDown 调用，返回 true 表示已处理 */
function onKeyDown(e: KeyboardEvent): boolean {
  const n = flat.value.length
  if (e.key === 'ArrowDown') {
    if (n) cursor.value = (cursor.value + 1) % n
    return true
  }
  if (e.key === 'ArrowUp') {
    if (n) cursor.value = (cursor.value - 1 + n) % n
    return true
  }
  if (e.key === 'Enter' || e.key === 'Tab') {
    const a = flat.value[cursor.value]
    if (a) {
      props.command(a)
      return true
    }
    return false
  }
  return false
}

defineExpose({ onKeyDown })
</script>

<template>
  <ReferencePicker :groups="groups" :active-uid="activeUid" :loading="false" @pick="pick" @hover="hover" />
</template>
