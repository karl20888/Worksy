<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter, onBeforeRouteLeave } from 'vue-router'
import { ArrowLeft, Check, Loader2, Save } from 'lucide-vue-next'
import { toast, confirmDialog, UiButton } from '@/ui'
import { getDesign, getDesignAiConfig, updateDesign, uploadThumbnail, type DesignDetail } from '@/api/designs'
import { clearDesignAiSeed, OP_AI_PREFIX } from '@/api/designAiSeed'
import { useAuthStore } from '@/stores/auth'
import ReferenceBacklinks from '@/components/ReferenceBacklinks.vue'
import { refToPath } from '@/api/references'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()

const dsnId = computed(() => Number(route.params.dsnId))
const design = ref<DesignDetail | null>(null)
const loading = ref(true)
const aiReady = ref(false)
// 保存状态由 iframe 内 worksy-bridge 经 postMessage(op-status) 同步而来
const saveStatus = ref<'idle' | 'saved' | 'saving' | 'dirty'>('idle')

// OpenPencil 设计子应用：base=/openpencil/ 的独立 SPA（dev 由 vite proxy 转发到 backend 18090）。
// 通过 query 透传文档 id + 鉴权 token，编辑器自行拉取/保存内容。
const iframeUrl = computed(
  () => `/openpencil/?id=${dsnId.value}&token=${auth.token ?? ''}&project=${route.params.id}`,
)
const iframeRef = ref<HTMLIFrameElement | null>(null)

async function loadAll() {
  loading.value = true
  try {
    design.value = await getDesign(dsnId.value)
  } finally {
    loading.value = false
  }
}

async function seedDesignAi() {
  // 与 axios client 同源取 token（localStorage.worksy_token）：design-config 既然能成功，
  // 这个 token 必然有效；用它注入可保证与 API 调用一致，不受 Pinia store 水合时机影响。
  const token = localStorage.getItem('worksy_token')
  try {
    const cfg = await getDesignAiConfig()
    // protocol 白名单：仅 openai/anthropic（对应 compatible provider）；model 必须非空——
    // OpenPencil 的 isConfigured 不校验 model，缺了会"假就绪"，进对话首条消息才暴雷。
    const known = cfg.protocol === 'openai' || cfg.protocol === 'anthropic'
    if (cfg.configured && cfg.model && known && token) {
      const provider = cfg.protocol === 'anthropic' ? 'anthropic-compatible' : 'openai-compatible'
      // 确实要重注才先清（含 provider 切换会留下的孤儿 ai-key），保证只有一个 ai-key 持有 token。
      clearDesignAiSeed()
      // OpenPencil 与 admin 同源 → 共享 localStorage；编辑器启动即读到（vueuse useLocalStorage）。
      localStorage.setItem(`${OP_AI_PREFIX}ai-provider`, provider)
      localStorage.setItem(`${OP_AI_PREFIX}ai-base-url`, window.location.origin + cfg.base_path)
      localStorage.setItem(`${OP_AI_PREFIX}ai-key:${provider}`, token)
      localStorage.setItem(`${OP_AI_PREFIX}ai-custom-model`, cfg.model)
      localStorage.setItem(`${OP_AI_PREFIX}ai-api-type`, 'completions')
    } else {
      // 明确未配置 / 无 token：清掉残留，让 OpenPencil 一致显示"统一托管"提示（避免假就绪）。
      clearDesignAiSeed()
    }
  } catch {
    // 取配置失败（网络/5xx）：保留现状不动 localStorage，避免把一个可用配置误清成未配置。
  } finally {
    aiReady.value = true
  }
}

onMounted(loadAll)
onMounted(seedDesignAi)
// 切换设计只重拉元数据，不重注 AI 配置：同一用户在不同设计间配置不变（provider/base-url/key=本人 JWT/model）。
// 注：若未来引入 token 轮换，需在此一并重注，避免沿用挂载时的旧 token。
watch(dsnId, loadAll)

const OP_SOURCE = 'worksy-openpencil'

function postToIframe(message: Record<string, unknown>) {
  // 结构化克隆无法序列化 Vue 响应式 Proxy（如 content_json）→ JSON 往返转纯对象再发，
  // 否则 postMessage 抛 DataCloneError、op-load 发不出去 → 编辑器空白 + 保存状态卡死。
  iframeRef.value?.contentWindow?.postMessage(
    JSON.parse(JSON.stringify({ source: OP_SOURCE, ...message })),
    window.location.origin,
  )
}

function base64PngToBlob(b64: string): Blob {
  const bin = atob(b64)
  const bytes = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i)
  return new Blob([bytes], { type: 'image/png' })
}

const saveLabel = computed(
  () => ({ idle: '', saved: '已保存', saving: '保存中…', dirty: '保存' })[saveStatus.value],
)
// 点击页头「保存」按钮：请求 iframe 内编辑器执行手动保存
function requestSave() {
  postToIframe({ type: 'op-save-request' })
}

// 持久化桥：与 iframe 内 OpenPencil 的 worksy-bridge 配对。
async function onMessage(ev: MessageEvent) {
  if (ev.origin !== window.location.origin) return
  const msg = ev.data
  if (!msg || typeof msg !== 'object' || msg.source !== OP_SOURCE) return
  switch (msg.type) {
    case 'op-ready': {
      // 兜底：op-ready 早于 loadAll 完成时，按需补拉
      if (!design.value) {
        try {
          design.value = await getDesign(dsnId.value)
        } catch {
          /* 加载失败：下发空内容，编辑器留白 */
        }
      }
      postToIframe({ type: 'op-load', content: design.value?.content_json ?? null })
      break
    }
    case 'op-save': {
      try {
        await updateDesign(dsnId.value, { content_json: msg.content })
        if (typeof msg.thumbnail === 'string' && msg.thumbnail) {
          try {
            await uploadThumbnail(dsnId.value, base64PngToBlob(msg.thumbnail))
          } catch {
            /* 缩略图 best-effort */
          }
        }
        postToIframe({ type: 'op-saved', ok: true })
      } catch (e) {
        toast.error('保存失败')
        postToIframe({ type: 'op-saved', ok: false, error: String(e) })
      }
      break
    }
    case 'op-status': {
      if (typeof msg.status === 'string') saveStatus.value = msg.status
      break
    }
    case 'op-navigate': {
      // OpenPencil 聊天「在 Worksy 中打开」→ 新标签页打开被引需求/文档，
      // 绝不在当前页 router 跳转——否则设计 iframe 卸载、未保存的设计丢失。
      const t = msg.target as { type: string; id: number } | undefined
      if (t) {
        const path = refToPath(
          { type: t.type as 'work_item' | 'document', id: t.id },
          Number(route.params.id),
        )
        if (path) window.open(path, '_blank', 'noopener')
      }
      break
    }
    default:
      break
  }
}

// ===== 未保存离开守卫：防误触 Tabs / 返回 / 菜单 / 浏览器后退 / 聊天跳转丢设计 =====
function hasUnsaved() {
  return saveStatus.value === 'dirty' || saveStatus.value === 'saving'
}
function onBeforeUnload(e: BeforeUnloadEvent) {
  if (!hasUnsaved()) return
  requestSave() // best-effort 触发一次保存
  e.preventDefault()
  e.returnValue = '' // 触发浏览器原生「离开此网站？」提示（刷新/关标签/跳外部）
}

onMounted(() => {
  window.addEventListener('message', onMessage)
  window.addEventListener('beforeunload', onBeforeUnload)
})
onUnmounted(() => {
  window.removeEventListener('message', onMessage)
  window.removeEventListener('beforeunload', onBeforeUnload)
})

// 站内导航（Tabs / 返回 / 菜单 / SPA 内浏览器后退，均走 Vue Router）→ 脏时先 flush 保存 + 二次确认
onBeforeRouteLeave(async () => {
  if (!hasUnsaved()) return true
  requestSave() // 触发保存；确认对话框弹出期间 iframe 仍挂载，保存可在后台完成
  return await confirmDialog({
    title: '设计未保存',
    message: '当前设计还有未保存的改动（已尝试保存）。确定要离开吗？',
    type: 'warning',
    confirmText: '离开',
    cancelText: '留下继续',
  })
})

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
  <div v-else-if="design" class="flex flex-col h-full min-h-0">
    <!-- Header -->
    <div
      class="flex items-center gap-3 p-4 border-b border-[var(--color-border)] bg-[var(--color-surface)]"
    >
      <UiButton variant="ghost" @click="router.back()">
        <ArrowLeft :size="14" /> 返回
      </UiButton>
      <span class="font-mono text-sm text-[var(--color-text-muted)]">{{ design.key }}</span>
      <h1
        class="text-lg font-semibold cursor-pointer rounded px-1 hover:text-[var(--color-primary)]"
        role="button"
        tabindex="0"
        title="点击重命名"
        @click="rename"
        @keydown.enter="rename"
        @keydown.space.prevent="rename"
      >
        {{ design.title }}
      </h1>
      <div class="flex-1"></div>
      <!-- 保存按钮：状态由 iframe 内编辑器经 postMessage 同步（已保存/保存中/未保存）-->
      <button
        v-if="saveStatus !== 'idle'"
        class="flex items-center gap-1.5 rounded-md px-3 py-1.5 text-sm transition-opacity hover:opacity-85 disabled:cursor-default disabled:opacity-60"
        :class="
          saveStatus === 'dirty'
            ? 'bg-[var(--color-primary)] text-white'
            : 'border border-[var(--color-border)] text-[var(--color-text-muted)]'
        "
        :disabled="saveStatus === 'saving'"
        @click="requestSave"
      >
        <Loader2 v-if="saveStatus === 'saving'" :size="14" class="animate-spin" />
        <Check v-else-if="saveStatus === 'saved'" :size="14" />
        <Save v-else :size="14" />
        {{ saveLabel }}
      </button>
    </div>

    <ReferenceBacklinks target-type="design" :target-id="dsnId" class="mx-4 mt-2" />

    <!-- Body: OpenPencil 编辑器 iframe 占满（等 localStorage AI 配置写完再挂载） -->
    <div class="flex-1 overflow-hidden">
      <iframe v-if="aiReady" ref="iframeRef" :src="iframeUrl" class="w-full h-full border-0" title="OpenPencil 设计编辑器"></iframe>
      <div v-else class="flex h-full items-center justify-center text-[var(--color-text-muted)]">
        <Loader2 class="inline-block animate-spin mr-2" :size="16" /> 准备设计 AI…
      </div>
    </div>
  </div>
</template>
