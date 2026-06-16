<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, History, Loader2 } from 'lucide-vue-next'
import { toast, UiButton } from '@/ui'
import { DrawingSnapshotDialog } from '@/components/drawing'
import {
  getDrawing,
  getRevision,
  listRevisions,
  updateDrawing,
  uploadThumbnail,
  type DrawingDetail,
  type DrawingRevisionListItem,
} from '@/api/drawings'
import { useAuthStore } from '@/stores/auth'
import ReferenceBacklinks from '@/components/ReferenceBacklinks.vue'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const drwId = computed(() => Number(route.params.drwId))

const drawing = ref<DrawingDetail | null>(null)
const revisions = ref<DrawingRevisionListItem[]>([])
const loading = ref(true)
const showSnapshotDialog = ref(false)

const iframeUrl = computed(
  () => `/excalidraw/index.html?id=${drwId.value}&token=${auth.token ?? ''}`,
)
const iframeRef = ref<HTMLIFrameElement | null>(null)

async function loadAll() {
  loading.value = true
  try {
    drawing.value = await getDrawing(drwId.value)
    revisions.value = await listRevisions(drwId.value)
  } finally {
    loading.value = false
  }
}

onMounted(loadAll)
watch(drwId, loadAll)

function postToIframe(msg: Record<string, unknown>) {
  iframeRef.value?.contentWindow?.postMessage(msg, window.location.origin)
}

// 保存版本时自动刷新缩略图：触发 iframe 导出当前画面，onMessage 收到 drawing-thumbnail 后 upload + 刷新
function onSnapped() {
  postToIframe({ type: 'export-thumbnail' })
  loadAll()
}

function onMessage(ev: MessageEvent) {
  if (ev.origin !== window.location.origin) return
  const msg = ev.data
  if (!msg || typeof msg !== 'object') return

  if (msg.type === 'drawing-thumbnail' && typeof msg.pngBase64 === 'string') {
    fetch(`data:image/png;base64,${msg.pngBase64}`)
      .then((r) => r.blob())
      .then(async (blob) => {
        await uploadThumbnail(drwId.value, blob)
        toast.success('缩略图已更新')
        drawing.value = await getDrawing(drwId.value)
      })
      .catch(() => toast.error('缩略图上传失败'))
  } else if (msg.type === 'drawing-saved') {
    if (msg.ok === false) toast.error('自动保存失败')
  }
}

onMounted(() => window.addEventListener('message', onMessage))
onUnmounted(() => window.removeEventListener('message', onMessage))

async function onLoadRevision(rev: DrawingRevisionListItem) {
  const full = await getRevision(rev.id)
  postToIframe({ type: 'load-revision', json: full.content_json_snap })
  postToIframe({ type: 'set-readonly', readonly: true })
  toast.info(`已加载快照 #${rev.id}（只读）`)
}

function onResumeEdit() {
  postToIframe({ type: 'set-readonly', readonly: false })
  loadAll()
  const f = iframeRef.value
  if (f) f.src = iframeUrl.value
}

function rename() {
  const t = window.prompt('新标题', drawing.value?.title ?? '')
  if (!t || !drawing.value) return
  updateDrawing(drawing.value.id, { title: t.trim() }).then((d) => {
    drawing.value = d
    toast.success('已重命名')
  })
}
</script>

<template>
  <div v-if="loading && !drawing" class="p-6 text-[var(--color-text-muted)]">
    <Loader2 class="inline-block animate-spin" :size="16" /> 加载中…
  </div>
  <div v-else-if="drawing" class="flex flex-col h-full min-h-0">
    <!-- Header -->
    <div
      class="flex items-center gap-3 p-4 border-b border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="ghost" @click="router.back()">
        <ArrowLeft :size="14" /> 返回
      </UiButton>
      <span class="font-mono text-sm text-[var(--color-text-muted)]">{{ drawing.key }}</span>
      <h1
        class="text-lg font-semibold flex-1 cursor-pointer hover:text-[var(--color-primary)]"
        title="点击重命名"
        @click="rename"
      >
        {{ drawing.title }}
      </h1>
      <UiButton variant="primary" @click="showSnapshotDialog = true">
        <History :size="14" /> 保存版本
      </UiButton>
    </div>

    <!-- Body: iframe + side panel -->
    <div class="flex-1 flex overflow-hidden">
      <iframe
        ref="iframeRef"
        :src="iframeUrl"
        class="flex-1 border-0"
        title="Excalidraw 编辑器"
      ></iframe>

      <aside
        class="w-64 border-l border-[var(--color-border)] bg-[var(--color-surface)] p-4 overflow-y-auto"
      >
        <h3 class="text-sm font-medium mb-2">版本历史 ({{ revisions.length }})</h3>
        <ol v-if="revisions.length" class="space-y-2">
          <li
            v-for="rev in revisions"
            :key="rev.id"
            class="border border-[var(--color-border)] rounded p-2 text-xs"
          >
            <div class="flex items-center justify-between">
              <span class="font-mono text-[var(--color-text-muted)]">#{{ rev.id }}</span>
              <button
                class="text-[var(--color-primary)] hover:underline"
                @click="onLoadRevision(rev)"
              >
                加载
              </button>
            </div>
            <div class="mt-1 text-[var(--color-text-muted)]">
              {{ new Date(rev.created_at).toLocaleString('zh-CN') }}
            </div>
            <div v-if="rev.note" class="mt-1 text-[var(--color-text)]">
              {{ rev.note }}
            </div>
          </li>
        </ol>
        <p v-else class="text-xs text-[var(--color-text-faint)]">暂无快照</p>
        <UiButton
          v-if="revisions.length > 0"
          variant="secondary"
          class="mt-3 w-full"
          @click="onResumeEdit"
        >
          恢复编辑当前版本
        </UiButton>

        <ReferenceBacklinks target-type="drawing" :target-id="drwId" class="mt-4" />
      </aside>
    </div>

    <DrawingSnapshotDialog
      v-model="showSnapshotDialog"
      :drawing-id="drwId"
      @snapped="onSnapped"
    />
  </div>
</template>
