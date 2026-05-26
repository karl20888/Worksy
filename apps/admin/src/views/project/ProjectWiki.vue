<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  Compass,
  Users,
  LayoutGrid,
  Milestone,
  Swords,
  Save,
  Loader2,
} from 'lucide-vue-next'
import { toast, UiButton } from '@/ui'
import {
  listWikiPages,
  updateWikiPage,
  WIKI_PAGES,
  type WikiPage,
  type WikiSlug,
} from '@/api/wiki'

import { DrawingLinkPanel } from '@/components/drawing'

const RichEditor = defineAsyncComponent(() => import('@/components/rich/RichEditor.vue'))

const route = useRoute()
const router = useRouter()

const projectId = computed(() => Number(route.params.id))
const currentSlug = computed<WikiSlug>(() => (route.params.slug as WikiSlug) ?? 'vision')

const ICON_MAP: Record<WikiSlug, typeof Compass> = {
  vision: Compass,
  personas: Users,
  'feature-matrix': LayoutGrid,
  roadmap: Milestone,
  competitive: Swords,
}

const pages = ref<WikiPage[]>([])
const editing = ref<string>('')
const loading = ref(false)
const saving = ref(false)

const current = computed(() => pages.value.find((p) => p.slug === currentSlug.value))

async function refresh() {
  loading.value = true
  try {
    pages.value = await listWikiPages(projectId.value)
    editing.value = current.value?.content ?? ''
  } finally {
    loading.value = false
  }
}

onMounted(refresh)

watch(currentSlug, () => {
  editing.value = current.value?.content ?? ''
})

watch(
  () => projectId.value,
  (v, old) => {
    if (v !== old) refresh()
  },
)

function goSlug(slug: WikiSlug) {
  if (slug === currentSlug.value) return
  router.push({ name: 'project-wiki-page', params: { id: projectId.value, slug } })
}

async function save() {
  if (!current.value) return
  saving.value = true
  try {
    const updated = await updateWikiPage(projectId.value, current.value.slug, {
      content: editing.value,
    })
    pages.value = pages.value.map((p) => (p.slug === updated.slug ? updated : p))
    toast.success('已保存')
  } finally {
    saving.value = false
  }
}

const hasUnsavedChanges = computed(() => {
  if (!current.value) return false
  return (current.value.content ?? '') !== editing.value
})
</script>

<template>
  <div class="flex h-[calc(100vh-200px)] min-h-[480px] gap-3">
    <!-- 左侧 5 页导航 -->
    <aside
      class="w-56 shrink-0 overflow-y-auto rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-2"
    >
      <ul class="space-y-1">
        <li
          v-for="p in WIKI_PAGES"
          :key="p.slug"
          class="flex items-center gap-2 px-3 py-2 rounded-md cursor-pointer text-sm transition-colors"
          :class="
            p.slug === currentSlug
              ? 'bg-[var(--color-primary-soft)] text-[var(--color-primary)] font-medium'
              : 'hover:bg-[var(--color-surface-soft)] text-[var(--color-text-muted)]'
          "
          @click="goSlug(p.slug)"
        >
          <component :is="ICON_MAP[p.slug]" :size="16" class="shrink-0" />
          <span class="truncate">{{ p.title }}</span>
        </li>
      </ul>
    </aside>

    <!-- 右侧编辑区 -->
    <main
      class="flex-1 flex flex-col overflow-hidden rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <div
        class="flex items-center gap-3 px-5 py-3 border-b border-[var(--color-border)] bg-[var(--color-surface)]"
      >
        <h2 class="m-0 text-base font-semibold text-[var(--color-text)]">
          {{ current?.title ?? '加载中…' }}
        </h2>
        <span v-if="current?.updated_at" class="text-xs text-[var(--color-text-faint)]">
          最近更新于 {{ new Date(current.updated_at).toLocaleString('zh-CN') }}
        </span>
        <div class="flex-1" />
        <span v-if="hasUnsavedChanges" class="text-xs text-[var(--color-text-muted)]">
          未保存
        </span>
        <UiButton
          variant="primary"
          size="sm"
          :disabled="!current || saving || !hasUnsavedChanges"
          @click="save"
        >
          <Loader2 v-if="saving" :size="14" class="animate-spin" />
          <Save v-else :size="14" />
          保存
        </UiButton>
      </div>

      <div class="flex-1 overflow-auto p-5">
        <div
          v-if="loading"
          class="flex items-center justify-center gap-1.5 text-sm text-[var(--color-text-muted)] mt-12"
        >
          <Loader2 :size="14" class="animate-spin" />
          加载中…
        </div>
        <RichEditor
          v-else
          v-model="editing"
          :placeholder="`在这里编写「${current?.title ?? ''}」…`"
          min-height="420px"
        />

        <DrawingLinkPanel
          v-if="current"
          :project-id="projectId"
          target-type="wiki_page"
          :target-id="current.id"
        />
      </div>
    </main>
  </div>
</template>
