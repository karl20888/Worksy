<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { Search } from 'lucide-vue-next'
import { flattenHits, globalSearch, type HitRow, type SearchHits } from '@/api/search'

const props = defineProps<{ modelValue: boolean }>()
const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
}>()

const router = useRouter()
const inputRef = ref<HTMLInputElement | null>(null)
const query = ref('')
const loading = ref(false)
const hits = ref<SearchHits | null>(null)
const cursor = ref(0)
let debounceTimer: ReturnType<typeof setTimeout> | null = null

const rows = computed<HitRow[]>(() => (hits.value ? flattenHits(hits.value) : []))

const grouped = computed(() => {
  const groups: { kind: string; label: string; rows: HitRow[] }[] = [
    { kind: 'project',   label: '项目',   rows: rows.value.filter((r) => r.kind === 'project') },
    { kind: 'work_item', label: '工作项', rows: rows.value.filter((r) => r.kind === 'work_item') },
    { kind: 'document',  label: '文档',   rows: rows.value.filter((r) => r.kind === 'document') },
    { kind: 'repo',      label: '仓库',   rows: rows.value.filter((r) => r.kind === 'repo') },
    { kind: 'user',      label: '成员',   rows: rows.value.filter((r) => r.kind === 'user') },
  ]
  return groups.filter((g) => g.rows.length > 0)
})

function indexOfRow(id: string): number {
  return rows.value.findIndex((r) => r.id === id)
}

async function doSearch(text: string) {
  if (!text.trim()) {
    hits.value = null
    cursor.value = 0
    return
  }
  loading.value = true
  try {
    hits.value = await globalSearch(text.trim(), 8)
    cursor.value = 0
  } catch (e) {
    console.error(e)
  } finally {
    loading.value = false
  }
}

watch(query, (v) => {
  if (debounceTimer) clearTimeout(debounceTimer)
  debounceTimer = setTimeout(() => doSearch(v), 180)
})

function close() {
  emit('update:modelValue', false)
}

function reset() {
  query.value = ''
  hits.value = null
  cursor.value = 0
}

function activateRow(row: HitRow) {
  close()
  router.push(row.to)
}

function onKeyDown(e: KeyboardEvent) {
  if (!props.modelValue) return
  if (e.key === 'Escape') {
    e.preventDefault()
    close()
  } else if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (rows.value.length === 0) return
    cursor.value = (cursor.value + 1) % rows.value.length
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    if (rows.value.length === 0) return
    cursor.value = (cursor.value - 1 + rows.value.length) % rows.value.length
  } else if (e.key === 'Enter') {
    e.preventDefault()
    const row = rows.value[cursor.value]
    if (row) activateRow(row)
  }
}

watch(
  () => props.modelValue,
  (v) => {
    if (v) {
      reset()
      nextTick(() => inputRef.value?.focus())
      document.addEventListener('keydown', onKeyDown)
    } else {
      document.removeEventListener('keydown', onKeyDown)
    }
  },
)
</script>

<template>
  <Teleport to="body">
    <Transition name="fade">
      <div
        v-if="modelValue"
        class="fixed inset-0 z-[3000] flex justify-center pt-[12vh]
               bg-black/45 backdrop-blur-[4px]"
        @click.self="close"
      >
        <Transition name="zoom-fade" appear>
          <div
            v-if="modelValue"
            class="w-[640px] max-w-[calc(100vw-32px)] max-h-[70vh] flex flex-col overflow-hidden
                   rounded-xl bg-[var(--color-surface)] border border-[var(--color-border)] shadow-[var(--shadow-lg)]"
            @click.stop
          >
            <!-- 头部 -->
            <div class="flex items-center gap-2.5 px-4 py-3.5 border-b border-[var(--color-border)]">
              <Search :size="18" class="text-[var(--color-text-muted)]" />
              <input
                ref="inputRef"
                v-model="query"
                placeholder="搜索项目 / 工作项 / 文档 / 成员…"
                class="flex-1 bg-transparent border-0 outline-none text-base text-[var(--color-text)] placeholder:text-[var(--color-text-faint)]"
                spellcheck="false"
              />
              <span class="kbd">ESC</span>
            </div>

            <!-- 内容 -->
            <div class="flex-1 overflow-y-auto p-1.5 min-h-[80px]">
              <div
                v-if="loading"
                class="px-7 py-7 text-center text-sm text-[var(--color-text-faint)]"
              >
                搜索中…
              </div>
              <div
                v-else-if="!query.trim()"
                class="py-[22px] px-6 text-center text-[var(--color-text-faint)]"
              >
                <div class="text-[13px] mb-3.5">
                  <span class="kbd">↑</span><span class="kbd">↓</span> 选择 ·
                  <span class="kbd">↵</span> 打开 ·
                  <span class="kbd">ESC</span> 关闭
                </div>
                <div class="flex justify-center gap-2">
                  <button
                    v-for="ex in [
                      { q: 'Bug',   emoji: '🐛', label: 'Bug' },
                      { q: '登录',  emoji: '📌', label: '登录' },
                      { q: 'FE',    emoji: '📁', label: 'FE' },
                    ]"
                    :key="ex.q"
                    type="button"
                    class="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-xs cursor-pointer transition-colors
                           bg-[var(--color-surface-soft)] border border-[var(--color-border)] text-[var(--color-text-soft)]
                           hover:bg-[var(--color-primary-soft)] hover:text-[var(--color-primary)] hover:border-[var(--color-primary)]"
                    @click="query = ex.q"
                  >
                    {{ ex.emoji }} {{ ex.label }}
                  </button>
                </div>
              </div>
              <div
                v-else-if="rows.length === 0"
                class="py-7 text-center text-[var(--color-text-faint)]"
              >
                <div class="text-sm mb-1.5">😕 没有匹配「{{ query }}」的结果</div>
                <div class="text-xs">试试别的关键词</div>
              </div>

              <div v-else>
                <div v-for="g in grouped" :key="g.kind" class="mb-1">
                  <div class="px-3 pt-2.5 pb-1.5 text-[11px] font-bold tracking-widest uppercase text-[var(--color-text-faint)]">
                    {{ g.label }} <span class="text-[var(--color-text-faint)] opacity-70">{{ g.rows.length }}</span>
                  </div>
                  <button
                    v-for="r in g.rows"
                    :key="r.id"
                    type="button"
                    class="w-full text-left flex items-center gap-2.5 px-3 py-2 rounded-md cursor-pointer transition-colors"
                    :class="indexOfRow(r.id) === cursor && 'bg-[var(--color-primary-soft)]'"
                    @click="activateRow(r)"
                    @mouseenter="cursor = indexOfRow(r.id)"
                  >
                    <span class="w-8 h-8 rounded-lg inline-flex items-center justify-center text-base shrink-0 bg-[var(--color-surface-soft)]">
                      {{ r.iconEmoji }}
                    </span>
                    <div class="flex-1 min-w-0">
                      <div class="text-sm font-medium truncate text-[var(--color-text)]">{{ r.title }}</div>
                      <div class="text-xs mt-px truncate text-[var(--color-text-faint)]">{{ r.subtitle }}</div>
                    </div>
                    <span
                      v-if="r.badge"
                      class="shrink-0 px-2 py-0.5 rounded-full text-[11px] font-bold bg-[var(--color-primary-soft)] text-[var(--color-primary)]"
                    >
                      {{ r.badge }}
                    </span>
                  </button>
                </div>
              </div>
            </div>

            <!-- 底部 -->
            <div class="flex items-center gap-3 px-3.5 py-2.5 border-t border-[var(--color-border)] bg-[var(--color-surface-soft)] text-xs text-[var(--color-text-muted)]">
              <span><span class="kbd">↑↓</span> 切换</span>
              <span><span class="kbd">↵</span> 打开</span>
              <span><span class="kbd">ESC</span> 关闭</span>
              <span class="flex-1" />
              <span class="text-[var(--color-text-faint)]">{{ hits?.total ?? 0 }} 结果</span>
            </div>
          </div>
        </Transition>
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
.fade-enter-active, .fade-leave-active { transition: opacity 0.18s; }
.fade-enter-from, .fade-leave-to { opacity: 0; }
.zoom-fade-enter-active, .zoom-fade-leave-active { transition: all 0.22s ease; }
.zoom-fade-enter-from, .zoom-fade-leave-to { opacity: 0; transform: scale(0.96) translateY(-8px); }
</style>
