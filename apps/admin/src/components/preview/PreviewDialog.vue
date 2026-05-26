<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { Download, X, Loader2 } from 'lucide-vue-next'
import { UiDialog, UiButton } from '@/ui'
import client from '@/api/client'

const props = defineProps<{
  modelValue: boolean
  attachmentId: number | null
  filename: string
  mime: string
  /** 显式下载链接，通常为 /api/attachments/:id/download */
  downloadUrl?: string
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', v: boolean): void
}>()

const open = computed({
  get: () => props.modelValue,
  set: (v) => emit('update:modelValue', v),
})

type PreviewKind = 'image' | 'pdf' | 'video' | 'audio' | 'text' | 'unsupported'

const kind = computed<PreviewKind>(() => {
  const m = (props.mime || '').toLowerCase().split(';')[0].trim()
  if (m.startsWith('image/')) return 'image'
  if (m === 'application/pdf') return 'pdf'
  if (m.startsWith('video/')) return 'video'
  if (m.startsWith('audio/')) return 'audio'
  if (
    m.startsWith('text/') ||
    m === 'application/json' ||
    m === 'application/x-yaml' ||
    m === 'application/xml'
  )
    return 'text'
  return 'unsupported'
})

const blobUrl = ref<string | null>(null)
const textBody = ref<string>('')
const loading = ref(false)
const errorMessage = ref<string | null>(null)

let requestSeq = 0

function revokeIfAny() {
  if (blobUrl.value) {
    URL.revokeObjectURL(blobUrl.value)
    blobUrl.value = null
  }
}

async function loadPreview() {
  revokeIfAny()
  textBody.value = ''
  errorMessage.value = null

  if (props.attachmentId == null || !props.modelValue) return
  if (kind.value === 'unsupported') return

  const myId = ++requestSeq
  loading.value = true
  try {
    if (kind.value === 'text') {
      const resp = await client.get(`/uploads/preview/${props.attachmentId}`, {
        responseType: 'text',
      })
      if (myId !== requestSeq) return
      textBody.value = typeof resp.data === 'string' ? resp.data : String(resp.data)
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
    if (myId === requestSeq) {
      loading.value = false
    }
  }
}

watch(
  () => [props.modelValue, props.attachmentId] as const,
  () => {
    void loadPreview()
  },
  { immediate: false },
)

onBeforeUnmount(() => revokeIfAny())
</script>

<template>
  <UiDialog
    :open="open"
    :title="filename"
    :width="960"
    @update:open="open = $event"
  >
    <div
      class="flex flex-col items-center justify-center min-h-[400px] max-h-[70vh] overflow-auto"
    >
      <div v-if="loading" class="flex items-center gap-2 text-[var(--color-text-muted)]">
        <Loader2 class="animate-spin" :size="20" />
        <span>加载中…</span>
      </div>

      <div v-else-if="errorMessage" class="text-[var(--color-danger)] text-sm">
        {{ errorMessage }}
      </div>

      <template v-else-if="kind === 'image' && blobUrl">
        <img
          :src="blobUrl"
          :alt="filename"
          class="max-w-full max-h-[70vh] object-contain"
        />
      </template>

      <template v-else-if="kind === 'pdf' && blobUrl">
        <embed :src="blobUrl" type="application/pdf" class="w-full h-[70vh]" />
      </template>

      <template v-else-if="kind === 'video' && blobUrl">
        <video :src="blobUrl" controls class="max-w-full max-h-[70vh]" />
      </template>

      <template v-else-if="kind === 'audio' && blobUrl">
        <audio :src="blobUrl" controls class="w-full" />
      </template>

      <template v-else-if="kind === 'text'">
        <pre
          class="text-xs leading-relaxed font-mono whitespace-pre-wrap p-4 w-full text-left text-[var(--color-text)] bg-[var(--color-surface-soft)] rounded-md"
          >{{ textBody }}</pre
        >
      </template>

      <template v-else>
        <div class="text-center text-[var(--color-text-muted)] space-y-3">
          <p class="text-sm">格式暂不支持预览，请下载查看</p>
          <UiButton v-if="downloadUrl" as="a" :href="downloadUrl" download>
            <Download :size="14" /> 下载
          </UiButton>
        </div>
      </template>
    </div>

    <template #footer>
      <UiButton variant="ghost" @click="open = false">
        <X :size="14" /> 关闭
      </UiButton>
      <UiButton
        v-if="downloadUrl"
        variant="primary"
        as="a"
        :href="downloadUrl"
        download
      >
        <Download :size="14" /> 下载
      </UiButton>
    </template>
  </UiDialog>
</template>
