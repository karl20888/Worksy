<script setup lang="ts">
import { ref, computed, nextTick, watch, onBeforeUnmount } from 'vue'
import { Send, Square, Paperclip, X } from 'lucide-vue-next'
import { UiSelect, toast, type SelectOption } from '@/ui'
import MessageBubble from './MessageBubble.vue'
import {
  streamChat,
  generateImage as apiGenerateImage,
  createVideoTask,
  pollVideoStatus,
  type MessageView,
  type ChatHandlers,
} from '@/api/aiChat'
import client from '@/api/client'

const props = defineProps<{
  conversationId: number
  agentType: string
  aiAvatarUrl: string | null
  messages: MessageView[]
  streaming: boolean
}>()

const emit = defineEmits<{
  'update:messages': [msgs: MessageView[]]
  streaming: [val: boolean]
}>()

// ———————————————————————————
// 模式
// ———————————————————————————
type AgentMode = 'chat' | 'image' | 'video'
const mode = ref<AgentMode>('chat')

// ———————————————————————————
// 消息
// ———————————————————————————
const localMsgs = ref<MessageView[]>([...props.messages])
watch(() => props.conversationId, () => { localMsgs.value = [...props.messages] })
function syncToParent() { emit('update:messages', [...localMsgs.value]) }

// ———————————————————————————
// 输入状态
// ———————————————————————————
const inputText = ref('')
const inputLoading = ref(false)
const abortCtrl = ref<AbortController | null>(null)
const scrollContainer = ref<HTMLElement | null>(null)

// 图片模式参数
const SIZE_PRESETS: SelectOption[] = [
  { label: '1024×768 (横屏)', value: '1024x768' },
  { label: '1024×1024 (方形)', value: '1024x1024' },
  { label: '768×1024 (竖屏)', value: '768x1024' },
  { label: '512×512 (小图)', value: '512x512' },
  { label: '自定义', value: '__custom__' },
]
const imageSize = ref('1024x768')
const customW = ref(512)
const customH = ref(512)
const showCustomSize = computed(() => imageSize.value === '__custom__')
const effectiveSize = computed(() => {
  if (!showCustomSize.value) return imageSize.value
  const w = Math.max(512, Math.min(2048, customW.value || 512))
  const h = Math.max(512, Math.min(2048, customH.value || 512))
  return `${w}x${h}`
})

// 参考图：支持上传或 URL
const refImageUrl = ref('')
const refImageUploading = ref(false)
const refFileInput = ref<HTMLInputElement | null>(null)
const refImageMode = ref<'url' | 'upload'>('url')

// ———————————————————————————
// 视频模式参数
// ———————————————————————————
const VIDEO_SIZE_PRESETS: SelectOption[] = [
  { label: '1152×768 (16:9 横屏)', value: '1152x768' },
  { label: '768×768 (1:1 方形)', value: '768x768' },
  { label: '768×1344 (9:16 竖屏)', value: '768x1344' },
  { label: '1024×768 (4:3)', value: '1024x768' },
  { label: '768×1024 (3:4)', value: '768x1024' },
  { label: '自定义', value: '__custom__' },
]
const videoSize = ref('1152x768')
const videoCustomW = ref(1152)
const videoCustomH = ref(768)
const showVideoCustomSize = computed(() => videoSize.value === '__custom__')
const effectiveVideoSize = computed(() => {
  if (!showVideoCustomSize.value) return videoSize.value
  const w = Math.max(256, Math.min(2048, videoCustomW.value || 1152))
  const h = Math.max(256, Math.min(2048, videoCustomH.value || 768))
  return `${w}x${h}`
})

const VIDEO_MODE_OPTIONS = [
  { key: 't2v', label: '文生视频', desc: '纯文本生成' },
  { key: 'i2v', label: '图生视频', desc: '单张图片动起来' },
  { key: 'multi', label: '多图视频', desc: '多张图平滑过渡' },
  { key: 'keyframes', label: '关键帧动画', desc: '关键帧间运镜' },
]
const videoMode = ref('t2v')

const DURATION_PRESETS: SelectOption[] = [
  { label: '~3 秒 (81帧)', value: '81' },
  { label: '~5 秒 (121帧)', value: '121' },
  { label: '~10 秒 (241帧)', value: '241' },
  { label: '~18 秒 (441帧)', value: '441' },
  { label: '自定义帧数', value: '__custom__' },
]
const videoDuration = ref('121')
const videoCustomFrames = ref(121)
const showCustomFrames = computed(() => videoDuration.value === '__custom__')
const effectiveNumFrames = computed(() => {
  if (!showCustomFrames.value) return parseInt(videoDuration.value) || 121
  const n = videoCustomFrames.value || 121
  return Math.max(9, Math.min(441, n - (n % 8) + 1)) // 8n+1 规则
})

const FRAME_RATE_PRESETS: SelectOption[] = [
  { label: '24 fps', value: '24' },
  { label: '30 fps', value: '30' },
]
const videoFrameRate = ref('24')

const videoRefUrl = ref('')
const videoNegativePrompt = ref('')
const videoRefUploading = ref(false)
const videoRefFileInput = ref<HTMLInputElement | null>(null)
const videoRefMode = ref<'url' | 'upload'>('url')

const needsRefImage = computed(() => videoMode.value === 'i2v' || videoMode.value === 'multi' || videoMode.value === 'keyframes')

async function handleVideoRefUpload(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  videoRefUploading.value = true
  try {
    const form = new FormData(); form.append('file', file)
    const { data } = await client.post('/uploads/image', form, { headers: { 'Content-Type': 'multipart/form-data' } })
    videoRefUrl.value = (data as { url: string }).url
  } catch { toast.error('上传失败') } finally {
    videoRefUploading.value = false
    if (videoRefFileInput.value) videoRefFileInput.value.value = ''
  }
}

const computedDuration = computed(() => {
  const frames = effectiveNumFrames.value
  const fps = parseInt(videoFrameRate.value) || 24
  return (frames / fps).toFixed(1)
})

async function handleRefUpload(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  refImageUploading.value = true
  try {
    const form = new FormData()
    form.append('file', file)
    const { data } = await client.post('/uploads/image', form, {
      headers: { 'Content-Type': 'multipart/form-data' },
    })
    refImageUrl.value = (data as { url: string }).url
  } catch { toast.error('上传失败') } finally {
    refImageUploading.value = false
    if (refFileInput.value) refFileInput.value.value = ''
  }
}

// 多模态图片上传（聊天模式）
const uploadedImageUrl = ref<string | null>(null)
const uploadLoading = ref(false)
const fileInput = ref<HTMLInputElement | null>(null)

async function handleUpload(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  if (!file) return
  uploadLoading.value = true
  try {
    const form = new FormData()
    form.append('file', file)
    const { data } = await client.post('/uploads/image', form, {
      headers: { 'Content-Type': 'multipart/form-data' },
    })
    uploadedImageUrl.value = (data as { url: string }).url
  } catch { toast.error('上传失败') } finally {
    uploadLoading.value = false
    if (fileInput.value) fileInput.value.value = ''
  }
}

function clearUploadedImage() { uploadedImageUrl.value = null }

// ———————————————————————————
// 滚动
// ———————————————————————————
async function scrollToBottom() {
  await nextTick()
  if (scrollContainer.value) scrollContainer.value.scrollTop = scrollContainer.value.scrollHeight
}
watch(() => localMsgs.value.length, scrollToBottom)

// ———————————————————————————
// 聊天
// ———————————————————————————
async function sendChat() {
  const text = inputText.value.trim()
  if (!text || inputLoading.value) return
  const imageUrl = uploadedImageUrl.value
  inputText.value = ''
  inputLoading.value = true
  emit('streaming', true)

  const ctrl = new AbortController()
  abortCtrl.value = ctrl

  localMsgs.value = [...localMsgs.value, {
    id: Date.now(), conversation_id: props.conversationId, role: 'user',
    content: text, metadata: imageUrl ? { image_url: imageUrl } : null, created_at: new Date().toISOString(),
  }]
  clearUploadedImage()
  scrollToBottom()

  let assistantText = ''
  const tempId = -Date.now()
  localMsgs.value = [...localMsgs.value, {
    id: tempId, conversation_id: props.conversationId, role: 'assistant',
    content: '', metadata: null, created_at: new Date().toISOString(),
  }]
  scrollToBottom()

  const handlers: ChatHandlers = {
    onMeta() {},
    onChunk(d) {
      assistantText += d
      localMsgs.value = localMsgs.value.map((m) => m.id === tempId ? { ...m, content: assistantText } : m)
      scrollToBottom()
    },
    onFinal(info) {
      localMsgs.value = localMsgs.value.map((m) => m.id === tempId ? info.message : m)
      syncToParent()
      finishChat()
      scrollToBottom()
    },
    onImage(info: Record<string, unknown>) {
      if ((info as { status?: string }).status === 'generating') {
        // 占位：正在生成
        const p = info as { placeholder_id: string; content: string }
        localMsgs.value = [...localMsgs.value, {
          id: -Date.now(), conversation_id: props.conversationId, role: 'assistant',
          content: p.content, metadata: { status: 'generating' }, created_at: new Date().toISOString(),
        }]
      } else {
        // 真实图片消息替换占位或追加
        const real = info as { message: MessageView; image_url: string }
        if (!real.message) { localMsgs.value = [...localMsgs.value, {
          id: Date.now(), conversation_id: props.conversationId, role: 'assistant',
          content: '已生成图片', metadata: { image_url: real.image_url },
          created_at: new Date().toISOString(),
        }]}
        else { localMsgs.value = [...localMsgs.value, real.message] }
      }
      syncToParent()
      scrollToBottom()
    },
    onError(msg) {
      localMsgs.value = localMsgs.value.map((m) => m.id === tempId ? { ...m, content: `❌ ${msg}` } : m)
      syncToParent()
      finishChat()
    },
  }

  try { await streamChat(props.conversationId, text, handlers, ctrl.signal, imageUrl || undefined) }
  catch { if (!ctrl.signal.aborted) finishChat() }
}

function finishChat() { emit('streaming', false); inputLoading.value = false; abortCtrl.value = null }
function stopStream() { abortCtrl.value?.abort(); abortCtrl.value = null; finishChat() }

// ———————————————————————————
// 图片生成
// ———————————————————————————
async function sendImage() {
  const prompt = inputText.value.trim()
  if (!prompt || inputLoading.value) return
  inputText.value = ''
  inputLoading.value = true
  emit('streaming', true)

  localMsgs.value = [...localMsgs.value, {
    id: Date.now(), conversation_id: props.conversationId, role: 'user',
    content: prompt, metadata: null, created_at: new Date().toISOString(),
  }]
  scrollToBottom()

  const placeholderId = -Date.now()
  localMsgs.value = [...localMsgs.value, {
    id: placeholderId, conversation_id: props.conversationId, role: 'assistant',
    content: `🎨 正在生成图片（${effectiveSize.value}）...`, metadata: null, created_at: new Date().toISOString(),
  }]
  scrollToBottom()

  try {
    const extra: Record<string, unknown> | undefined = refImageUrl.value
      ? { image: [refImageUrl.value], response_format: 'url' }
      : undefined
    const result = await apiGenerateImage(props.conversationId, prompt, effectiveSize.value, extra)
    localMsgs.value = localMsgs.value.map((m) =>
      m.id === placeholderId
        ? { ...m, content: `已生成图片：${prompt}`, metadata: { image_url: result.image_url, size: effectiveSize.value } }
        : m,
    )
    refImageUrl.value = ''
    scrollToBottom()
  } catch (e: unknown) {
    localMsgs.value = localMsgs.value.map((m) =>
      m.id === placeholderId ? { ...m, content: `❌ ${e instanceof Error ? e.message : '生成失败'}` } : m,
    )
  } finally {
    syncToParent()
    emit('streaming', false)
    inputLoading.value = false
  }
}

// ———————————————————————————
// 视频生成：双轨轮询
//  Track A (保守): 每 120s 调状态 API，等上次完成再发下次
//  Track B (乐观): 每 120s 也调状态 API，错开 60s，互不阻塞
//  任一条拿到结果 → 两条都停
// ———————————————————————————
let videoPollA: ReturnType<typeof setTimeout> | null = null
let videoPollB: ReturnType<typeof setTimeout> | null = null

async function sendVideo() {
  const prompt = inputText.value.trim()
  if (!prompt || inputLoading.value) return
  const [w, h] = effectiveVideoSize.value.split('x').map(Number)
  const frames = effectiveNumFrames.value
  const fps = parseInt(videoFrameRate.value) || 24
  inputText.value = ''
  inputLoading.value = true
  emit('streaming', true)

  localMsgs.value = [...localMsgs.value, {
    id: Date.now(), conversation_id: props.conversationId, role: 'user',
    content: prompt, metadata: null, created_at: new Date().toISOString(),
  }]
  scrollToBottom()

  try {
    const extra: Record<string, unknown> = {}
    if ((videoMode.value === 'multi' || videoMode.value === 'keyframes') && videoRefUrl.value) {
      extra.image = [videoRefUrl.value]
    }
    if (videoMode.value === 'keyframes') extra.mode = 'keyframes'

    const result = await createVideoTask(props.conversationId, prompt, {
      image: videoMode.value === 'i2v' ? (videoRefUrl.value || undefined) : undefined,
      height: h, width: w, num_frames: frames, frame_rate: fps,
      negative_prompt: videoNegativePrompt.value || undefined,
      extra_body: Object.keys(extra).length > 0 ? extra : undefined,
    })
    const vid = Date.now()
    localMsgs.value = [...localMsgs.value, {
      id: vid, conversation_id: props.conversationId, role: 'assistant',
      content: `🎬 视频生成中... 预计 ${computedDuration.value}s`,
      metadata: { video_id: result.video_id, status: 'queued' },
      created_at: new Date().toISOString(),
    }]
    videoRefUrl.value = ''
    scrollToBottom()
    startDualPolling(result.video_id, vid)
  } catch (e: unknown) {
    toast.error(e instanceof Error ? e.message : '视频创建失败')
    emit('streaming', false)
    inputLoading.value = false
  }
}

async function tryCheckVideo(videoId: string, msgId: number): Promise<boolean> {
  try {
    const s = await pollVideoStatus(videoId, props.conversationId)
    if (s.status === 'completed') {
      localMsgs.value = localMsgs.value.map((m) => m.id === msgId ? { ...m, content: '视频已生成完成', metadata: { video_id: videoId, status: 'completed', video_url: s.video_url, seconds: s.seconds } } : m)
      syncToParent(); stopDualPolling(); emit('streaming', false); inputLoading.value = false
      return true
    } else if (s.status === 'failed') {
      localMsgs.value = localMsgs.value.map((m) => m.id === msgId ? { ...m, content: `❌ 视频生成失败：${s.error ?? '未知'}`, metadata: { video_id: videoId, status: 'failed' } } : m)
      syncToParent(); stopDualPolling(); emit('streaming', false); inputLoading.value = false
      return true
    } else {
      localMsgs.value = localMsgs.value.map((m) => m.id === msgId ? { ...m, content: `🎬 视频生成中 (${s.progress ?? 0}%)...`, metadata: { video_id: videoId, status: s.status } } : m)
    }
  } catch { /* 拦截/超时不中断，下轮继续 */ }
  return false
}

function startDualPolling(videoId: string, msgId: number) {
  function scheduleA() {
    videoPollA = setTimeout(async () => {
      const done = await tryCheckVideo(videoId, msgId)
      if (!done) scheduleA()
    }, 120_000)
  }
  function scheduleB() {
    videoPollB = setTimeout(async () => {
      const done = await tryCheckVideo(videoId, msgId)
      if (!done) scheduleB()
    }, 120_000)
  }
  scheduleA() // Track A: 120s 后首次
  videoPollB = setTimeout(() => scheduleB(), 60_000) // Track B: 60s 后首次（错开半周期）
}

function stopDualPolling() {
  if (videoPollA) { clearTimeout(videoPollA); videoPollA = null }
  if (videoPollB) { clearTimeout(videoPollB); videoPollB = null }
}

onBeforeUnmount(() => { stopDualPolling(); abortCtrl.value?.abort() })

// ———————————————————————————
// 提交
// ———————————————————————————
function onSubmit() {
  if (mode.value === 'image') sendImage()
  else if (mode.value === 'video') sendVideo()
  else sendChat()
}
function onKeydown(e: KeyboardEvent) { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); onSubmit() } }
</script>

<template>
  <div class="flex-1 flex flex-col min-h-0">
    <div ref="scrollContainer" class="flex-1 overflow-y-auto px-4 py-4">
      <div class="max-w-[760px] mx-auto flex flex-col gap-4">
        <MessageBubble v-for="msg in localMsgs" :key="msg.id" :message="msg" :ai-avatar-url="aiAvatarUrl" />
        <div v-if="localMsgs.length === 0 && !inputLoading" class="text-center text-muted-foreground py-16">
          <p class="text-lg mb-2">开始对话</p>
          <p class="text-sm">支持文本聊天、图片生成、视频生成，还可以上传图片让 AI 帮你分析</p>
        </div>
      </div>
    </div>

    <div class="border-t border-border px-4 py-3">
      <div class="max-w-[760px] mx-auto">
        <!-- 模式切换 -->
        <div class="flex items-center gap-1 mb-2">
          <button v-for="m in ([['chat','💬 聊天'],['image','🖼 图片生成'],['video','🎬 视频生成']] as const)" :key="m[0]"
            class="px-3 py-1 text-xs rounded-full border transition-colors cursor-pointer"
            :class="mode === m[0] ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent text-muted-foreground'"
            @click="mode = m[0]"
          >{{ m[1] }}</button>
        </div>

        <!-- 图片生成参数 -->
        <div v-if="mode === 'image'" class="flex flex-wrap items-center gap-2 mb-2">
          <span class="text-xs text-muted-foreground">尺寸</span>
          <div class="w-[155px]"><UiSelect v-model="imageSize" :options="SIZE_PRESETS" /></div>
          <template v-if="showCustomSize">
            <input v-model.number="customW" type="number" min="512" max="2048" class="w-16 text-xs border border-border rounded px-2 py-1.5 bg-background text-center" />
            <span class="text-xs text-muted-foreground">×</span>
            <input v-model.number="customH" type="number" min="512" max="2048" class="w-16 text-xs border border-border rounded px-2 py-1.5 bg-background text-center" />
          </template>
          <span class="text-xs text-muted-foreground ml-1">参考图</span>
          <span class="flex items-center gap-1 text-xs">
            <button
              class="px-2 py-1 rounded border text-xs cursor-pointer transition-colors"
              :class="refImageMode === 'url' ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent'"
              @click="refImageMode = 'url'"
            >URL</button>
            <button
              class="px-2 py-1 rounded border text-xs cursor-pointer transition-colors"
              :class="refImageMode === 'upload' ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent'"
              @click="refImageMode = 'upload'"
            >上传</button>
          </span>
          <template v-if="refImageMode === 'url'">
            <input v-model="refImageUrl" placeholder="粘贴图片 URL" class="flex-1 min-w-[140px] text-xs border border-border rounded px-2 py-1 bg-background" />
          </template>
          <template v-else>
            <input ref="refFileInput" type="file" accept="image/*" class="hidden" @change="handleRefUpload" />
            <button class="flex items-center gap-1 px-2 py-1 text-xs border border-border rounded hover:bg-accent cursor-pointer" :disabled="refImageUploading" @click="refFileInput?.click()">
              <span v-if="refImageUploading" class="inline-block size-3 border-2 border-current border-t-transparent rounded-full animate-spin" />
              <span v-else>选择文件</span>
            </button>
            <span v-if="refImageUrl" class="text-xs text-muted-foreground truncate max-w-[120px]">✓ 已上传</span>
          </template>
          <button v-if="refImageUrl" class="text-xs text-muted-foreground hover:text-destructive cursor-pointer" @click="refImageUrl = ''">清除</button>
        </div>

        <!-- 视频参数 -->
        <div v-if="mode === 'video'" class="flex flex-col gap-2 mb-2">
          <!-- 行1: 分辨率 + 时长 + 帧率 -->
          <div class="flex flex-wrap items-center gap-2">
            <span class="text-xs text-muted-foreground">分辨率</span>
            <div class="w-[160px]"><UiSelect v-model="videoSize" :options="VIDEO_SIZE_PRESETS" /></div>
            <template v-if="showVideoCustomSize">
              <input v-model.number="videoCustomW" type="number" min="256" max="2048" class="w-16 text-xs border border-border rounded px-2 py-1.5 bg-background text-center" />
              <span class="text-xs text-muted-foreground">×</span>
              <input v-model.number="videoCustomH" type="number" min="256" max="2048" class="w-16 text-xs border border-border rounded px-2 py-1.5 bg-background text-center" />
            </template>
            <span class="text-xs text-muted-foreground ml-1">时长</span>
            <div class="w-[165px]"><UiSelect v-model="videoDuration" :options="DURATION_PRESETS" /></div>
            <template v-if="showCustomFrames">
              <input v-model.number="videoCustomFrames" type="number" min="9" max="441" step="8" placeholder="121" class="w-16 text-xs border border-border rounded px-2 py-1.5 bg-background text-center" />
              <span class="text-xs text-muted-foreground">帧</span>
            </template>
            <span class="text-xs text-muted-foreground">帧率</span>
            <div class="w-[90px]"><UiSelect v-model="videoFrameRate" :options="FRAME_RATE_PRESETS" /></div>
            <span class="text-xs text-muted-foreground">≈{{ computedDuration }}s</span>
          </div>
          <!-- 行2: 模式 -->
          <div class="flex flex-wrap items-center gap-1">
            <span class="text-xs text-muted-foreground mr-1">模式</span>
            <button v-for="vm in VIDEO_MODE_OPTIONS" :key="vm.key"
              class="px-2 py-0.5 text-xs rounded border transition-colors cursor-pointer"
              :class="videoMode === vm.key ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent text-muted-foreground'"
              :title="vm.desc"
              @click="videoMode = vm.key"
            >{{ vm.label }}</button>
          </div>
          <!-- 行3: 参考图（图生/多图/关键帧模式） -->
          <div v-if="needsRefImage" class="flex flex-wrap items-center gap-2">
            <span class="text-xs text-muted-foreground">{{ videoMode === 'i2v' ? '参考图' : '参考图（多张）' }}</span>
            <span class="flex items-center gap-1 text-xs">
              <button class="px-2 py-1 rounded border text-xs cursor-pointer transition-colors"
                :class="videoRefMode === 'url' ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent'"
                @click="videoRefMode = 'url'">URL</button>
              <button class="px-2 py-1 rounded border text-xs cursor-pointer transition-colors"
                :class="videoRefMode === 'upload' ? 'bg-primary text-primary-foreground border-primary' : 'border-border hover:bg-accent'"
                @click="videoRefMode = 'upload'">上传</button>
            </span>
            <template v-if="videoRefMode === 'url'">
              <input v-model="videoRefUrl" :placeholder="videoMode === 'i2v' ? '粘贴图片 URL' : '粘贴图片 URL（逗号分隔多张）'" class="flex-1 min-w-[180px] text-xs border border-border rounded px-2 py-1 bg-background" />
            </template>
            <template v-else>
              <input ref="videoRefFileInput" type="file" accept="image/*" class="hidden" @change="handleVideoRefUpload" />
              <button class="flex items-center gap-1 px-2 py-1 text-xs border border-border rounded hover:bg-accent cursor-pointer" :disabled="videoRefUploading" @click="videoRefFileInput?.click()">
                <span v-if="videoRefUploading" class="inline-block size-3 border-2 border-current border-t-transparent rounded-full animate-spin" />
                <span v-else>选择文件</span>
              </button>
              <span v-if="videoRefUrl" class="text-xs text-muted-foreground truncate max-w-[120px]">✓ 已上传</span>
            </template>
            <button v-if="videoRefUrl" class="text-xs text-muted-foreground hover:text-destructive cursor-pointer" @click="videoRefUrl = ''">清除</button>
          </div>
          <!-- 行4: negative prompt -->
          <div class="flex items-center gap-2">
            <span class="text-xs text-muted-foreground shrink-0">排除</span>
            <input v-model="videoNegativePrompt" placeholder="不想出现的内容（可选）" class="flex-1 text-xs border border-border rounded px-2 py-1 bg-background" />
          </div>
        </div>

        <!-- 已上传聊天图片预览 -->
        <div v-if="uploadedImageUrl" class="mb-2 inline-flex items-start gap-2 relative">
          <img :src="uploadedImageUrl" class="max-h-20 rounded-lg border border-border" />
          <button class="absolute -top-1 -right-1 size-5 rounded-full bg-destructive text-destructive-foreground flex items-center justify-center cursor-pointer" @click="clearUploadedImage"><X class="size-3" /></button>
        </div>

        <!-- 输入行 -->
        <div class="flex items-end gap-2">
          <template v-if="mode === 'chat'">
            <input ref="fileInput" type="file" accept="image/*" class="hidden" @change="handleUpload" />
            <button class="p-2 rounded-lg border border-border hover:bg-accent shrink-0 cursor-pointer" :disabled="inputLoading || uploadLoading" title="上传图片" @click="fileInput?.click()">
              <span v-if="uploadLoading" class="inline-block size-4 border-2 border-current border-t-transparent rounded-full animate-spin" />
              <Paperclip v-else class="size-4" />
            </button>
          </template>
          <textarea v-model="inputText"
            :placeholder="mode === 'chat' ? '输入消息，Enter 发送...' : mode === 'image' ? '描述你想要的画面...' : '描述你想要的视频...'"
            rows="1"
            class="flex-1 resize-none rounded-lg border border-border bg-background px-3 py-2 text-sm focus:outline-none focus:ring-2 focus:ring-primary/30 min-h-[40px] max-h-[120px]"
            :disabled="inputLoading"
            @keydown="onKeydown"
          />
          <button v-if="!inputLoading"
            class="p-2 rounded-lg bg-primary text-primary-foreground hover:bg-primary/90 shrink-0 cursor-pointer disabled:opacity-50"
            :disabled="!inputText.trim()" @click="onSubmit"
          ><Send class="size-4" /></button>
          <button v-else
            class="p-2 rounded-lg bg-destructive text-destructive-foreground hover:bg-destructive/90 shrink-0 cursor-pointer"
            @click="stopStream"
          ><Square class="size-4" /></button>
        </div>
      </div>
    </div>
  </div>
</template>
