<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Plus, RefreshCw, Image as ImageIcon, Loader2, Clock } from 'lucide-vue-next'
import { toast, confirmDialog, UiButton, UiInput } from '@/ui'
import { DrawingDialog } from '@/components/drawing'
import { deleteDrawing, fetchThumbnailObjectUrl, listDrawings, type DrawingListItem } from '@/api/drawings'

const route = useRoute()
const router = useRouter()
const projectId = computed(() => Number(route.params.id))

const list = ref<DrawingListItem[]>([])
const loading = ref(false)
const keyword = ref('')
const showDialog = ref(false)
const editingId = ref<number | null>(null)
// 缩略图需鉴权，原生 <img src> 丢 token 会 401 裂开；统一用 axios 拉 blob + objectURL（同 PreviewDialog 模式）
const thumbs = ref<Record<number, string>>({})

function revokeThumbs() {
  Object.values(thumbs.value).forEach((u) => URL.revokeObjectURL(u))
  thumbs.value = {}
}

async function refresh() {
  loading.value = true
  try {
    const q = keyword.value.trim() ? { q: keyword.value.trim() } : {}
    list.value = await listDrawings(projectId.value, q)
    revokeThumbs()
    await Promise.all(
      list.value
        .filter((d) => d.thumbnail_url)
        .map(async (d) => {
          try {
            thumbs.value[d.id] = await fetchThumbnailObjectUrl(d.id)
          } catch {
            /* 单张失败不影响整列表 */
          }
        }),
    )
  } finally {
    loading.value = false
  }
}

onMounted(refresh)
onUnmounted(revokeThumbs)

function openCreate() {
  editingId.value = null
  showDialog.value = true
}

function openDetail(d: DrawingListItem) {
  router.push({
    name: 'project-drawing-detail',
    params: { id: projectId.value, drwId: d.id },
  })
}

function openRename(d: DrawingListItem, ev: MouseEvent) {
  ev.stopPropagation()
  editingId.value = d.id
  showDialog.value = true
}

async function onDelete(d: DrawingListItem, ev: MouseEvent) {
  ev.stopPropagation()
  const ok = await confirmDialog({
    title: '删除画板',
    message: `确认删除 ${d.key} ${d.title}?`,
    type: 'warning',
  })
  if (!ok) return
  await deleteDrawing(d.id)
  toast.success('已删除')
  refresh()
}
</script>

<template>
  <div class="h-full flex flex-col gap-4 p-6">
    <div class="shrink-0 flex items-center gap-2">
      <UiInput
        v-model="keyword"
        placeholder="搜索画板标题..."
        class="max-w-[280px]"
        @keydown.enter="refresh"
      />
      <div class="flex-1" />
      <UiButton variant="secondary" size="sm" :loading="loading" @click="refresh">
        <RefreshCw :size="14" /> 刷新
      </UiButton>
      <UiButton variant="primary" size="sm" @click="openCreate">
        <Plus :size="14" /> 新建画板
      </UiButton>
    </div>

    <div class="flex-1 min-h-0 overflow-auto">
      <div
        v-if="loading && list.length === 0"
        class="p-12 text-center text-[var(--color-text-faint)]"
      >
        <Loader2 class="inline-block animate-spin mr-1" :size="16" /> 加载中…
      </div>
      <div
        v-else-if="list.length === 0"
        class="p-12 text-center text-[var(--color-text-faint)] border border-dashed border-[var(--color-border)] rounded-lg bg-[var(--color-surface-soft)]"
      >
        暂无画板,点击右上角新建
      </div>
      <div v-else class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-5">
      <div
        v-for="d in list"
        :key="d.id"
        class="group bg-[var(--color-surface)] rounded-xl border border-[var(--color-border)] overflow-hidden cursor-pointer transition-all duration-200 hover:border-[var(--color-primary)] hover:shadow-[var(--shadow-lg)] hover:-translate-y-1"
        @click="openDetail(d)"
      >
        <!-- 缩略图：浮在浅灰画框里，hover 微放大 -->
        <div class="aspect-[4/3] bg-[var(--color-surface-soft)] overflow-hidden flex items-center justify-center">
          <img
            v-if="thumbs[d.id]"
            :src="thumbs[d.id]"
            class="w-full h-full object-contain p-3 transition-transform duration-300 group-hover:scale-[1.04]"
            :alt="d.title"
          />
          <ImageIcon v-else :size="32" class="text-[var(--color-text-faint)] opacity-40" />
        </div>
        <!-- 信息区 -->
        <div class="p-3.5 border-t border-[var(--color-border)]">
          <div class="flex items-center justify-between gap-2">
            <span
              class="font-mono text-[10px] tracking-wide px-1.5 py-0.5 rounded bg-[var(--color-surface-soft)] text-[var(--color-text-muted)] shrink-0"
            >{{ d.key }}</span>
            <div
              class="flex items-center gap-2.5 opacity-0 group-hover:opacity-100 transition-opacity duration-150"
            >
              <button
                type="button"
                class="text-xs text-[var(--color-text-muted)] hover:text-[var(--color-primary)] cursor-pointer"
                @click="openRename(d, $event)"
              >
                重命名
              </button>
              <button
                type="button"
                class="text-xs text-[var(--color-text-muted)] hover:text-[var(--color-danger)] cursor-pointer"
                @click="onDelete(d, $event)"
              >
                删除
              </button>
            </div>
          </div>
          <div class="text-sm font-semibold text-[var(--color-text)] truncate mt-2" :title="d.title">
            {{ d.title }}
          </div>
          <div class="flex items-center gap-1 text-xs text-[var(--color-text-faint)] mt-1.5">
            <Clock :size="12" />
            {{ new Date(d.updated_at).toLocaleString('zh-CN') }}
          </div>
        </div>
      </div>
    </div>
    </div>

    <DrawingDialog
      v-model="showDialog"
      :project-id="projectId"
      :editing-id="editingId"
      @saved="refresh"
    />
  </div>
</template>
