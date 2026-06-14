<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeft, Loader2 } from 'lucide-vue-next'
import { toast, UiButton } from '@/ui'
import { getDesign, updateDesign, type DesignDetail } from '@/api/designs'
import { useAuthStore } from '@/stores/auth'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const dsnId = computed(() => Number(route.params.dsnId))
const design = ref<DesignDetail | null>(null)
const loading = ref(true)

// OpenPencil 设计子应用：base=/openpencil/ 的独立 SPA（dev 由 vite proxy 转发到 backend 18090）。
// 通过 query 透传文档 id + 鉴权 token，编辑器自行拉取/保存内容。
const iframeUrl = computed(() => `/openpencil/?id=${dsnId.value}&token=${auth.token ?? ''}`)
const iframeRef = ref<HTMLIFrameElement | null>(null)

async function loadAll() {
  loading.value = true
  try {
    design.value = await getDesign(dsnId.value)
  } finally {
    loading.value = false
  }
}

onMounted(loadAll)
watch(dsnId, loadAll)

// postMessage 双向通信骨架占位：本阶段（打开编辑器跑通）只接消息不落地。
// AI 注入（阶段 3）/ 持久化与缩略图回写（阶段 4）后续补 handler；版本历史亦待后端补 revisions 后再加。
function onMessage(ev: MessageEvent) {
  if (ev.origin !== window.location.origin) return
  const msg = ev.data
  if (!msg || typeof msg !== 'object') return
  switch (msg.type) {
    case 'design-saved':
      if (msg.ok === false) toast.error('自动保存失败')
      break
    default:
      break
  }
}

onMounted(() => window.addEventListener('message', onMessage))
onUnmounted(() => window.removeEventListener('message', onMessage))

function rename() {
  const t = window.prompt('新标题', design.value?.title ?? '')
  if (!t || !design.value) return
  updateDesign(design.value.id, { title: t.trim() }).then((d) => {
    design.value = d
    toast.success('已重命名')
  })
}
</script>

<template>
  <div v-if="loading && !design" class="p-6 text-[var(--color-text-muted)]">
    <Loader2 class="inline-block animate-spin" :size="16" /> 加载中…
  </div>
  <div v-else-if="design" class="flex flex-col h-[calc(100vh-120px)]">
    <!-- Header -->
    <div
      class="flex items-center gap-3 p-4 border-b border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="ghost" @click="router.back()">
        <ArrowLeft :size="14" /> 返回
      </UiButton>
      <span class="font-mono text-sm text-[var(--color-text-muted)]">{{ design.key }}</span>
      <h1
        class="text-lg font-semibold flex-1 cursor-pointer hover:text-[var(--color-primary)]"
        title="点击重命名"
        @click="rename"
      >
        {{ design.title }}
      </h1>
    </div>

    <!-- Body: OpenPencil 编辑器 iframe 占满 -->
    <div class="flex-1 overflow-hidden">
      <iframe
        ref="iframeRef"
        :src="iframeUrl"
        class="w-full h-full border-0"
        title="OpenPencil 设计编辑器"
      ></iframe>
    </div>
  </div>
</template>
