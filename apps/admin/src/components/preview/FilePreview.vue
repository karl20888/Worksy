<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  onBeforeUnmount,
  ref,
  shallowRef,
  watch,
  type Component,
} from 'vue'
import { Download, Loader2 } from 'lucide-vue-next'
import { UiButton } from '@/ui'
import client from '@/api/client'
import RichViewer from '@/components/rich/RichViewer.vue'

/**
 * 文件内联预览核心：按 mime / 扩展名分流渲染。
 * 图片 / PDF / 视频 / 音频 / 文本 用浏览器原生；docx / xlsx / pptx 用懒加载的 @vue-office；
 * markdown 复用 RichViewer；其余回退「下载查看」。
 * 同时被 PreviewDialog（弹窗）与 ProjectDocs（中栏内联）复用。
 */
const props = withDefaults(
  defineProps<{
    attachmentId: number | null
    filename: string
    mime: string
    /** 提供则在「不支持」分支显示一个 href 下载按钮（鉴权下载请改用 @download） */
    downloadUrl?: string
    /** 弹窗未打开时设 false 可延迟加载，默认 true */
    active?: boolean
  }>(),
  { active: true },
)

const emit = defineEmits<{ (e: 'download'): void }>()

// 懒加载 @vue-office 三件套（重型库，切独立 chunk，不拖累文档视图首屏）
const VueOfficeDocx = defineAsyncComponent(
  () => import('@vue-office/docx').then((m) => m.default as unknown as Component),
)
const VueOfficeExcel = defineAsyncComponent(
  () => import('@vue-office/excel').then((m) => m.default as unknown as Component),
)
const VueOfficePptx = defineAsyncComponent(
  () => import('@vue-office/pptx').then((m) => m.default as unknown as Component),
)

type PreviewKind =
  | 'image'
  | 'pdf'
  | 'video'
  | 'audio'
  | 'text'
  | 'docx'
  | 'xlsx'
  | 'pptx'
  | 'markdown'
  | 'unsupported'

function extOf(name: string): string {
  const i = name.lastIndexOf('.')
  return i >= 0 ? name.slice(i + 1).toLowerCase() : ''
}

// mime 可能是泛型 octet-stream（后端兜底失效时），故同时看扩展名，双保险
const kind = computed<PreviewKind>(() => {
  const m = (props.mime || '').toLowerCase().split(';')[0].trim()
  const ext = extOf(props.filename || '')
  if (
    ext === 'docx' ||
    m === 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'
  )
    return 'docx'
  if (
    ext === 'xlsx' ||
    m === 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
  )
    return 'xlsx'
  if (
    ext === 'pptx' ||
    m === 'application/vnd.openxmlformats-officedocument.presentationml.presentation'
  )
    return 'pptx'
  if (ext === 'md' || ext === 'markdown' || m === 'text/markdown') return 'markdown'
  if (m.startsWith('image/') || ['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp', 'ico'].includes(ext))
    return 'image'
  if (m === 'application/pdf' || ext === 'pdf') return 'pdf'
  if (m.startsWith('video/') || ['mp4', 'webm', 'ogv', 'mov'].includes(ext)) return 'video'
  if (m.startsWith('audio/') || ['mp3', 'wav', 'oga', 'm4a'].includes(ext)) return 'audio'
  if (
    m.startsWith('text/') ||
    m === 'application/json' ||
    m === 'application/x-yaml' ||
    m === 'application/xml' ||
    ['txt', 'log', 'csv', 'json', 'xml', 'yaml', 'yml'].includes(ext)
  )
    return 'text'
  return 'unsupported'
})

const blobUrl = ref<string | null>(null) // image / pdf / video / audio
const officeData = shallowRef<ArrayBuffer | null>(null) // docx / xlsx / pptx
const textBody = ref<string>('') // text / markdown
const loading = ref(false)
const errorMessage = ref<string | null>(null)

let requestSeq = 0

function revokeIfAny() {
  if (blobUrl.value) {
    URL.revokeObjectURL(blobUrl.value)
    blobUrl.value = null
  }
}

function reset() {
  revokeIfAny()
  officeData.value = null
  textBody.value = ''
  errorMessage.value = null
}

async function loadPreview() {
  reset()
  if (props.attachmentId == null || props.active === false) return
  const k = kind.value
  if (k === 'unsupported') return

  const myId = ++requestSeq
  loading.value = true
  try {
    if (k === 'text' || k === 'markdown') {
      const resp = await client.get(`/uploads/preview/${props.attachmentId}`, {
        responseType: 'text',
      })
      if (myId !== requestSeq) return
      textBody.value = typeof resp.data === 'string' ? resp.data : String(resp.data)
    } else if (k === 'docx' || k === 'xlsx' || k === 'pptx') {
      const resp = await client.get(`/uploads/preview/${props.attachmentId}`, {
        responseType: 'arraybuffer',
      })
      if (myId !== requestSeq) return
      officeData.value = resp.data as ArrayBuffer
    } else {
      const resp = await client.get(`/uploads/preview/${props.attachmentId}`, {
        responseType: 'blob',
      })
      if (myId !== requestSeq) return
      blobUrl.value = URL.createObjectURL(resp.data)
    }
  } catch (err: unknown) {
    if (myId !== requestSeq) return
    const status =
      typeof err === 'object' && err !== null && 'response' in err
        ? (err as { response?: { status?: number } }).response?.status
        : undefined
    errorMessage.value =
      status === 404
        ? '附件不存在或已删除'
        : status === 403
          ? '没有预览此附件的权限'
          : '预览加载失败,请下载查看'
  } finally {
    if (myId === requestSeq) loading.value = false
  }
}

function onOfficeError() {
  errorMessage.value = '该文件无法在线渲染,请下载用本地软件打开'
}

watch(
  () => [props.attachmentId, props.mime, props.active] as const,
  () => {
    void loadPreview()
  },
  { immediate: true },
)

onBeforeUnmount(() => revokeIfAny())
</script>

<template>
  <div class="flex w-full flex-col items-center justify-center">
    <div v-if="loading" class="flex items-center gap-2 py-10 text-[var(--color-text-muted)]">
      <Loader2 class="animate-spin" :size="20" />
      <span>加载中…</span>
    </div>

    <div v-else-if="errorMessage" class="py-10 text-sm text-[var(--color-danger)]">
      {{ errorMessage }}
    </div>

    <template v-else-if="kind === 'image' && blobUrl">
      <img :src="blobUrl" :alt="filename" class="max-h-[70vh] max-w-full object-contain" />
    </template>

    <template v-else-if="kind === 'pdf' && blobUrl">
      <embed :src="blobUrl" type="application/pdf" class="h-[72vh] w-full" />
    </template>

    <template v-else-if="kind === 'video' && blobUrl">
      <video :src="blobUrl" controls class="max-h-[70vh] max-w-full" />
    </template>

    <template v-else-if="kind === 'audio' && blobUrl">
      <audio :src="blobUrl" controls class="w-full" />
    </template>

    <template v-else-if="kind === 'docx' && officeData">
      <div class="vue-office-wrap w-full overflow-auto">
        <VueOfficeDocx :src="officeData" @error="onOfficeError" />
      </div>
    </template>

    <template v-else-if="kind === 'xlsx' && officeData">
      <div class="vue-office-wrap h-[72vh] w-full overflow-hidden">
        <VueOfficeExcel :src="officeData" class="h-full w-full" @error="onOfficeError" />
      </div>
    </template>

    <template v-else-if="kind === 'pptx' && officeData">
      <div class="vue-office-wrap w-full overflow-auto">
        <VueOfficePptx :src="officeData" @error="onOfficeError" />
      </div>
    </template>

    <template v-else-if="kind === 'markdown'">
      <div class="w-full text-left">
        <RichViewer :model-value="textBody" />
      </div>
    </template>

    <template v-else-if="kind === 'text'">
      <pre
        class="w-full whitespace-pre-wrap rounded-md bg-[var(--color-surface-soft)] p-4 text-left font-mono text-xs leading-relaxed text-[var(--color-text)]"
        >{{ textBody }}</pre
      >
    </template>

    <template v-else>
      <div class="space-y-3 py-10 text-center text-[var(--color-text-muted)]">
        <p class="text-sm">格式暂不支持在线预览,请下载查看</p>
        <UiButton v-if="downloadUrl" as="a" :href="downloadUrl" download>
          <Download :size="14" /> 下载
        </UiButton>
        <UiButton v-else variant="secondary" @click="emit('download')">
          <Download :size="14" /> 下载
        </UiButton>
      </div>
    </template>
  </div>
</template>

<style scoped>
/* @vue-office 在浅/深色主题下都给个白底，避免文档内容与暗背景撞色看不清 */
.vue-office-wrap {
  background: #fff;
  border-radius: 6px;
}
</style>
