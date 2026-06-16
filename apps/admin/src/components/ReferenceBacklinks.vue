<script setup lang="ts">
import { ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { Link2, MessageSquare, FileText, Bookmark } from 'lucide-vue-next'
import { getBacklinks, type Backlink, type RefType } from '@/api/references'

const props = defineProps<{
  targetType: RefType
  targetId: number | null
}>()

const router = useRouter()
const links = ref<Backlink[]>([])
const loading = ref(false)

async function load() {
  if (!props.targetId) {
    links.value = []
    return
  }
  loading.value = true
  try {
    links.value = await getBacklinks(props.targetType, props.targetId)
  } catch {
    links.value = []
  } finally {
    loading.value = false
  }
}

watch(() => [props.targetType, props.targetId], load, { immediate: true })

const SOURCE_ICON: Record<string, typeof Link2> = {
  work_item: Bookmark,
  document: FileText,
  comment: MessageSquare,
}
function iconOf(t: string) {
  return SOURCE_ICON[t] ?? Link2
}
</script>

<template>
  <!-- 空时不渲染，避免占位 -->
  <div
    v-if="links.length > 0"
    class="reference-backlinks rounded-lg border border-[var(--color-border)] bg-[var(--color-surface-soft)] p-2.5"
  >
    <div class="flex items-center gap-1.5 mb-2 text-xs font-semibold text-[var(--color-text-muted)]">
      <Link2 :size="13" class="text-[var(--color-primary)]" />
      被引用
      <span class="px-1.5 py-px rounded-full bg-[var(--color-surface)] text-[var(--color-text-faint)]">
        {{ links.length }}
      </span>
    </div>
    <div class="flex flex-col gap-1">
      <button
        v-for="(l, i) in links"
        :key="i"
        type="button"
        class="flex items-center gap-2 w-full text-left px-2 py-1.5 rounded text-[13px] cursor-pointer
               hover:bg-[var(--color-surface)] transition-colors"
        @click="router.push(l.url_hint)"
      >
        <component :is="iconOf(l.source_type)" :size="14" class="shrink-0 text-[var(--color-text-faint)]" />
        <span class="flex-1 truncate text-[var(--color-text)]">{{ l.label }}</span>
        <span class="shrink-0 text-[11px] text-[var(--color-text-faint)]">
          {{ new Date(l.created_at).toLocaleDateString() }}
        </span>
      </button>
    </div>
  </div>
</template>
